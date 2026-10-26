//! Container format detection, KMST1125 shard discovery, companion package attachment,
//! and directory tree merging.
//!
//! Provides a deep, unified container ingestion seam that eliminates redundant file
//! reopening and deduplicates tree node and image metadata allocation across single-file
//! and shard-based archives.

use std::path::{Path, PathBuf};

use crate::archive::{self, ImageBinding};
use crate::crypto::KeyType;
use crate::error::{Error, Result};
use crate::header;
use crate::ms::MsFile;
use crate::node::NodeId;
use crate::reader::Slice;
use crate::structure::{file_name_of, FileKind, ImageMeta, Structure, WzFileHandle};
use crate::tree::Tree;

/// What kind of container a byte blob or file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerKind {
    /// Standard WZ archive (PKG1, PKG2, or randomised header).
    Wz,
    /// Legacy `List.wz` file list container.
    ListWz,
    /// Standalone `.img` property image.
    Img,
    /// MapleStory `.ms` or `.mn` bundle.
    Ms,
}

/// Sniff the container type from its leading bytes.
pub fn detect_kind(bytes: &[u8]) -> ContainerKind {
    if bytes.len() < 4 {
        return ContainerKind::Img;
    }
    if &bytes[0..4] == header::PKG1 || &bytes[0..4] == header::PKG2 {
        return ContainerKind::Wz;
    }
    let mut probe = Slice::from_bytes(bytes.to_vec(), "sniff");
    if let Ok(hdr) = header::parse(&mut probe) {
        return if hdr.is_pkg1() {
            ContainerKind::ListWz
        } else {
            ContainerKind::Wz
        };
    }
    match bytes[0] {
        0x73 => return ContainerKind::Img,
        b if b >= 0x80 => return ContainerKind::Img,
        _ => {}
    }
    ContainerKind::Ms
}

/// Unify tree node and image metadata allocation into a single shared routine.
///
/// Binds the tree node to the allocated `ImageMeta` index, pushes metadata to `images`,
/// and returns the index.
pub(crate) fn register_image(
    tree: &mut Tree,
    images: &mut Vec<ImageMeta>,
    meta: ImageMeta,
) -> usize {
    let img_index = images.len();
    tree.get_mut(meta.root).image = Some(img_index);
    images.push(meta);
    img_index
}

/// Register a batch of image bindings discovered from an archive directory listing.
pub(crate) fn register_bindings(
    tree: &mut Tree,
    images: &mut Vec<ImageMeta>,
    file_index: usize,
    key: KeyType,
    bindings: Vec<ImageBinding>,
) {
    images.reserve(bindings.len());
    for b in bindings {
        let size = b.entry.data_len.max(0) as u32;
        let checksum = b.entry.checksum.max(0) as u32;
        register_image(
            tree,
            images,
            ImageMeta {
                name: b.entry.name,
                file: file_index,
                offset: b.entry.offset,
                size,
                checksum,
                key,
                root: b.node,
                extracted: false,
            },
        );
    }
}

/// Parse `LastWzIndex` from `.ini` content, supporting both `=` and `|` key-value delimiters.
pub(crate) fn parse_last_wz_index(ini_text: &str) -> Option<u32> {
    for row in ini_text.lines() {
        let trimmed = row.trim();
        if trimmed.starts_with('#') || trimmed.starts_with(';') || trimmed.starts_with('[') {
            continue;
        }
        let (k, v) = if let Some((k, v)) = trimmed.split_once('=') {
            (k.trim(), v.trim())
        } else if let Some((k, v)) = trimmed.split_once('|') {
            (k.trim(), v.trim())
        } else {
            continue;
        };
        if k.eq_ignore_ascii_case("LastWzIndex") {
            if let Ok(idx) = v.parse::<u32>() {
                return Some(idx);
            }
        }
    }
    None
}

/// Discover numeric shards (`{stem}_{i:03}.wz`) in `dir`.
///
/// If a sibling `.ini` defines `LastWzIndex`, it is authoritative. Otherwise, probes sequentially.
pub(crate) fn discover_shards(dir: &Path, stem: &str, base_name: &str) -> Vec<PathBuf> {
    let ini_candidates = [
        dir.join(format!("{stem}.ini")),
        dir.join(format!("{base_name}.ini")),
    ];
    let mut last_index: Option<u32> = None;
    for ini in &ini_candidates {
        if let Ok(text) = std::fs::read_to_string(ini) {
            if let Some(idx) = parse_last_wz_index(&text) {
                last_index = Some(idx);
                break;
            }
        }
    }

    let max_index = if let Some(i) = last_index {
        Some(i)
    } else {
        let mut m = None;
        for i in 0u32.. {
            if !dir.join(format!("{stem}_{i:03}.wz")).is_file() {
                break;
            }
            m = Some(i);
        }
        m
    };

    let mut shards = Vec::new();
    if let Some(last) = max_index {
        for i in 0..=last {
            let shard_path = dir.join(format!("{stem}_{i:03}.wz"));
            if shard_path.is_file() {
                shards.push(shard_path);
            }
        }
    }
    shards
}

/// Discover companion `.ms` and `.mn` bundles in a sibling or parent `Packs/` folder.
pub(crate) fn discover_companion_packs(dir: &Path, stem: &str) -> Vec<PathBuf> {
    let packs = dir.parent().unwrap_or(dir).join("Packs");
    if !packs.is_dir() {
        return Vec::new();
    }
    let rd = match std::fs::read_dir(&packs) {
        Ok(rd) => rd,
        Err(_) => return Vec::new(),
    };
    let mut names: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let ext = p
                .extension()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_lowercase();
            ext == "ms" || ext == "mn"
        })
        .filter(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .starts_with(stem)
        })
        .collect();
    names.sort();
    names
}

/// Recursively merge nodes from a shard or companion file into an existing directory tree,
/// preventing duplicate directory nodes.
pub(crate) fn merge_tree_nodes(tree: &mut Tree, target_parent: NodeId, source_node: NodeId) {
    let source_data = tree.get(source_node);
    let source_text = source_data.text.clone();
    let is_source_image = source_data.image.is_some();

    if is_source_image {
        tree.attach(target_parent, source_node);
        return;
    }

    let target_children = tree.get(target_parent).children.clone();
    let existing_dir = target_children.into_iter().find(|&c| {
        let d = tree.get(c);
        d.image.is_none() && d.text.eq_ignore_ascii_case(&source_text)
    });

    if let Some(existing) = existing_dir {
        let source_children = tree.get(source_node).children.clone();
        for sc in source_children {
            merge_tree_nodes(tree, existing, sc);
        }
    } else {
        tree.attach(target_parent, source_node);
    }
}

/// Merge one `_NNN.wz` shard into an existing structure.
pub(crate) fn merge_wz_shard(s: &mut Structure, path: &Path) -> Result<()> {
    let mut file = Slice::open(path)?;
    let hdr = header::parse(&mut file)?;

    let file_index = s.files.len();
    let temp_root = s.tree.alloc(file_name_of(path));
    s.tree.get_mut(temp_root).file = Some(file_index);

    let mut bindings = Vec::new();
    let (key, version) = archive::read_tree(
        &mut s.tree,
        temp_root,
        &mut file,
        &hdr,
        s.key,
        &mut bindings,
    )
    .map_err(|e| Error::invalid(format!("{}: {e}", path.display())))?;

    register_bindings(&mut s.tree, &mut s.images, file_index, key, bindings);

    let children = s.tree.get(temp_root).children.clone();
    for child in children {
        merge_tree_nodes(&mut s.tree, s.root, child);
    }

    s.files.push(WzFileHandle {
        path: path.to_path_buf(),
        kind: FileKind::Wz,
        header: Some(hdr),
        slice: file,
        key,
        version,
        is_sub_dir: true,
        root: temp_root,
        ms: None,
    });
    s.image_count = s.images.len();
    Ok(())
}

/// Attach an already-parsed MS bundle.
pub(crate) fn merge_ms_bundle(
    s: &mut Structure,
    file: Slice,
    path: &Path,
    ms: MsFile,
) -> Result<()> {
    let file_index = s.files.len();
    let is_standalone = s.files.is_empty();

    let root = s.tree.alloc(file_name_of(path));
    s.tree.get_mut(root).file = Some(file_index);

    for e in &ms.entries {
        let mut node = root;
        for segment in e.name.split('/').filter(|s| !s.is_empty()) {
            node = match s.tree.child(node, segment) {
                Some(n) => n,
                None => s.tree.add_child(node, segment),
            };
        }
        register_image(
            &mut s.tree,
            &mut s.images,
            ImageMeta {
                name: e.name.clone(),
                file: file_index,
                offset: e.start_pos,
                size: e.size,
                checksum: e.calculated_checksum as u32,
                key: KeyType::Bms,
                root: node,
                extracted: false,
            },
        );
    }

    if is_standalone {
        s.root = root;
    } else {
        // Move all children directly under s.root, recursively merging directory subtrees.
        let children = s.tree.get(root).children.clone();
        for child in children {
            merge_tree_nodes(&mut s.tree, s.root, child);
        }
    }

    s.files.push(WzFileHandle {
        path: path.to_path_buf(),
        kind: FileKind::Ms,
        header: None,
        slice: file,
        key: KeyType::Bms,
        version: None,
        is_sub_dir: !is_standalone,
        root,
        ms: Some(ms.header),
    });
    s.image_count = s.images.len();
    Ok(())
}

/// Load an archive or container from `path`.
pub fn load_path(path: impl AsRef<Path>) -> Result<Structure> {
    let path = path.as_ref();
    if !path.exists() {
        return Err(Error::not_found(format!(
            "{} does not exist",
            path.display()
        )));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "img" => load_img(path),
        "ms" | "mn" => load_ms(path),
        _ => load_wz(path),
    }
}

/// Load an archive from bytes already in memory.
pub fn load_bytes(bytes: Vec<u8>, name: impl Into<PathBuf>) -> Result<Structure> {
    let name = name.into();
    let kind = detect_kind(&bytes);
    let slice = Slice::from_bytes(bytes, name.clone());
    match kind {
        ContainerKind::Img => load_img_from_slice(slice),
        ContainerKind::Ms => {
            let mut s = Structure::empty();
            merge_ms_bytes(&mut s, &name)?;
            Ok(s)
        }
        ContainerKind::Wz | ContainerKind::ListWz => wz_from_slice(slice, &name),
    }
}

/// Load a `.wz` archive, transparently discovering and merging KMST1125 shards
/// and companion packages if present, with a single inspection pass.
pub fn load_wz(path: impl AsRef<Path>) -> Result<Structure> {
    let path = path.as_ref();
    let name = file_name_of(path);
    if name.eq_ignore_ascii_case("list.wz") {
        return load_list_wz(path);
    }

    let mut file = Slice::open(path)?;
    let hdr = header::parse(&mut file)?;

    let mut tree = Tree::new();
    let root = tree.alloc(name.clone());
    let mut bindings = Vec::new();
    let (key, version_num) = archive::read_tree(
        &mut tree,
        root,
        &mut file,
        &hdr,
        KeyType::Bms,
        &mut bindings,
    )
    .map_err(|e| Error::invalid(format!("{}: {e}", path.display())))?;

    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let base_name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(base_name);

    let ini_candidates = [
        path.with_extension("ini"),
        dir.join(format!("{base_name}.ini")),
    ];
    let has_ini = ini_candidates.iter().any(|p| p.is_file());

    // In KMST1125 folder layout, the base archive has an .ini sibling and
    // no images directly under its root (only subdirectories).
    let is_kmst1125_archive = has_ini && bindings.is_empty();

    let mut images = Vec::new();
    let file_index = 0;
    register_bindings(&mut tree, &mut images, file_index, key, bindings);

    let image_count = images.len();
    tree.get_mut(root).file = Some(file_index);

    let handle = WzFileHandle {
        path: path.to_path_buf(),
        kind: FileKind::Wz,
        header: Some(hdr),
        slice: file,
        key,
        version: version_num,
        is_sub_dir: false,
        root,
        ms: None,
    };

    let encryption = if key == KeyType::Bms {
        "None".to_string()
    } else {
        key.name().to_string()
    };

    let mut s = Structure {
        files: vec![handle],
        images,
        tree,
        root,
        key,
        version: version_num,
        encryption,
        use_list_wz: false,
        list: Vec::new(),
        image_count,
        skip_checksums: false,
    };

    if is_kmst1125_archive {
        let shards = discover_shards(dir, stem, base_name);
        for shard in shards {
            merge_wz_shard(&mut s, &shard)?;
        }
        let packs = discover_companion_packs(dir, stem);
        for pack in packs {
            let ms = MsFile::open(&pack)?;
            let file = Slice::open(&pack)?;
            merge_ms_bundle(&mut s, file, &pack, ms)?;
        }
    }

    Ok(s)
}

/// Load a KMST1125 folder layout explicitly.
pub fn load_wz_folder(path: impl AsRef<Path>) -> Result<Structure> {
    let path = path.as_ref();
    let mut s = load_wz(path)?;
    if s.files.len() == 1 {
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        let base_name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(base_name);
        let shards = discover_shards(dir, stem, base_name);
        for shard in shards {
            merge_wz_shard(&mut s, &shard)?;
        }
        let packs = discover_companion_packs(dir, stem);
        for pack in packs {
            let ms = MsFile::open(&pack)?;
            let file = Slice::open(&pack)?;
            merge_ms_bundle(&mut s, file, &pack, ms)?;
        }
    }
    Ok(s)
}

/// Load a standalone `.img` from disk.
pub fn load_img(path: impl AsRef<Path>) -> Result<Structure> {
    let path = path.as_ref();
    load_img_from_slice(Slice::open(path)?)
}

/// Parse a standalone `.img` from an already-open window.
pub fn load_img_from_slice(file: Slice) -> Result<Structure> {
    let name = file
        .path()
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("image.img")
        .to_string();
    let len = file.file_len();
    let path = file.path().to_path_buf();

    let mut tree = Tree::new();
    let root = tree.alloc(name.clone());
    let img_node = tree.add_child(root, name.clone());
    tree.get_mut(root).file = Some(0);

    let mut images = Vec::new();
    register_image(
        &mut tree,
        &mut images,
        ImageMeta {
            name,
            file: 0,
            offset: 0,
            size: len as u32,
            checksum: 0,
            key: KeyType::Bms,
            root: img_node,
            extracted: false,
        },
    );

    let handle = WzFileHandle {
        path,
        kind: FileKind::Img,
        header: None,
        slice: file,
        key: KeyType::Bms,
        version: None,
        is_sub_dir: false,
        root,
        ms: None,
    };
    Ok(Structure {
        files: vec![handle],
        images,
        tree,
        root,
        key: KeyType::Bms,
        version: None,
        encryption: "None".to_string(),
        use_list_wz: false,
        list: Vec::new(),
        image_count: 1,
        skip_checksums: true,
    })
}

/// Load an `.ms` / `.mn` bundle as a standalone structure.
pub fn load_ms(path: impl AsRef<Path>) -> Result<Structure> {
    let path = path.as_ref();
    let mut s = Structure::empty();
    merge_ms_file(&mut s, path)?;
    Ok(s)
}

/// Attach an `.ms` file on disk to an existing structure.
pub fn merge_ms_file(s: &mut Structure, path: &Path) -> Result<()> {
    let ms = MsFile::open(path)?;
    let file = Slice::open(path)?;
    merge_ms_bundle(s, file, path, ms)
}

/// Attach an `.ms` file from bytes to an existing structure.
pub fn merge_ms_bytes(s: &mut Structure, path: &Path) -> Result<()> {
    let file_name = file_name_of(path);
    let bytes = std::fs::read(path).map_err(|e| Error::Io {
        path: Some(path.to_path_buf()),
        source: e,
    })?;
    let mut file = Slice::from_bytes(bytes, path);
    let ms = MsFile::open_bytes(&mut file, &file_name)?;
    merge_ms_bundle(s, file, path, ms)
}

/// Parse a `.wz` from an already-open window.
pub fn wz_from_slice(mut file: Slice, path: &Path) -> Result<Structure> {
    let name = file_name_of(path);
    let hdr = crate::header::parse(&mut file)?;
    let mut tree = Tree::new();
    let root = tree.alloc(name.clone());
    let mut bindings = Vec::new();
    let (key, version_num) = archive::read_tree(
        &mut tree,
        root,
        &mut file,
        &hdr,
        KeyType::Bms,
        &mut bindings,
    )
    .map_err(|e| Error::invalid(format!("{}: {e}", path.display())))?;

    let file_index = 0;
    let mut images = Vec::new();
    register_bindings(&mut tree, &mut images, file_index, key, bindings);

    let image_count = images.len();
    tree.get_mut(root).file = Some(file_index);
    let handle = WzFileHandle {
        path: path.to_path_buf(),
        kind: FileKind::Wz,
        header: Some(hdr),
        slice: file,
        key,
        version: version_num,
        is_sub_dir: false,
        root,
        ms: None,
    };

    let encryption = if key == KeyType::Bms {
        "None".to_string()
    } else {
        key.name().to_string()
    };
    Ok(Structure {
        files: vec![handle],
        images,
        tree,
        root,
        key,
        version: version_num,
        encryption,
        use_list_wz: false,
        list: Vec::new(),
        image_count,
        skip_checksums: false,
    })
}

/// Load `List.wz`, whose only content is a list of sibling file names.
pub fn load_list_wz(path: &Path) -> Result<Structure> {
    let mut s = Structure::empty();
    let name = file_name_of(path);
    s.root = s.tree.alloc(name.clone());
    s.tree.get_mut(s.root).file = Some(0);

    let list = crate::structure::read_list_wz(path)?;
    s.list = list.clone();
    s.use_list_wz = true;

    let node = s.tree.alloc(name.clone());
    for entry in list {
        s.tree.add_child(node, entry);
    }
    s.files.push(WzFileHandle {
        path: path.to_path_buf(),
        kind: FileKind::Wz,
        header: None,
        slice: Slice::open(path)?,
        key: KeyType::Bms,
        version: None,
        is_sub_dir: false,
        root: node,
        ms: None,
    });
    Ok(s)
}

/// Check whether `path` is a KMST1125 folder layout root.
pub fn is_kmst1125(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !ext.eq_ignore_ascii_case("wz") {
        return false;
    }
    let ini_candidates = [
        path.with_extension("ini"),
        path.parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!(
                "{}.ini",
                path.parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
            )),
    ];
    if !ini_candidates.iter().any(|p| p.is_file()) {
        return false;
    }
    let mut f = match Slice::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let hdr = match header::parse(&mut f) {
        Ok(h) => h,
        Err(_) => return false,
    };
    match crate::pkg1::preread(&mut f, &hdr) {
        Ok(pre) => !pre.nodes.iter().any(|n| n.is_image()),
        Err(_) => false,
    }
}
