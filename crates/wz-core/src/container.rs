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

/// One archive input selected from a file or directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedInput {
    /// The file opened as an independent input or merged into a directory structure.
    pub path: PathBuf,
    /// Shards and companion packs associated with this WZ input.
    ///
    /// These are candidates, not independent work items. WZ loading applies its
    /// existing KMST1125 eligibility rules before attaching them.
    pub companions: Vec<PathBuf>,
}

/// The archive work list shared by directory loading and front ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputPlan {
    pub inputs: Vec<PlannedInput>,
}

/// Select archive inputs using the same rules as [`load_directory`].
///
/// A file input yields itself. A directory input recursively discovers supported
/// archives to the directory loader's existing maximum depth, excludes numbered
/// shards and `Packs/`, and associates discovered shards and companion packs with
/// each WZ input for preview purposes.
pub fn plan_inputs(path: impl AsRef<Path>) -> Result<InputPlan> {
    let path = path.as_ref();
    if !path.exists() {
        return Err(Error::not_found(format!(
            "{} does not exist",
            path.display()
        )));
    }

    let paths = if path.is_dir() {
        discover_directory_archives(path)?
    } else if path.is_file() {
        vec![path.to_path_buf()]
    } else {
        return Err(Error::not_found(format!(
            "{} is not a file or directory",
            path.display()
        )));
    };

    let inputs = paths.into_iter().map(plan_input).collect();
    Ok(InputPlan { inputs })
}

fn plan_input(path: PathBuf) -> PlannedInput {
    let is_wz = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wz"));
    let is_list = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("list.wz"));
    let companions = if is_wz && !is_list {
        let ctx = FolderLayoutContext::from_path(&path);
        let mut companions = discover_shards(&ctx);
        companions.extend(discover_companion_packs(&ctx));
        companions
    } else {
        Vec::new()
    };
    PlannedInput { path, companions }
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
                ms_entry: None,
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

/// Context describing a folder-based archive layout (e.g., KMST1125).
#[derive(Debug, Clone, Copy)]
pub(crate) struct FolderLayoutContext<'a> {
    pub dir: &'a Path,
    pub stem: &'a str,
    pub base_name: &'a str,
}

impl<'a> FolderLayoutContext<'a> {
    pub fn from_path(path: &'a Path) -> Self {
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        let base_name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(base_name);
        Self {
            dir,
            stem,
            base_name,
        }
    }
}

/// Discover numeric shards (`{stem}_{i:03}.wz`) in `dir`.
///
/// If a sibling `.ini` defines `LastWzIndex`, it is authoritative. Otherwise, probes sequentially.
pub(crate) fn discover_shards(ctx: &FolderLayoutContext<'_>) -> Vec<PathBuf> {
    let ini_candidates = [
        ctx.dir.join(format!("{}.ini", ctx.stem)),
        ctx.dir.join(format!("{}.ini", ctx.base_name)),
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
            if !ctx.dir.join(format!("{}_{i:03}.wz", ctx.stem)).is_file() {
                break;
            }
            m = Some(i);
        }
        m
    };

    let mut shards = Vec::new();
    if let Some(last) = max_index {
        for i in 0..=last {
            let shard_path = ctx.dir.join(format!("{}_{i:03}.wz", ctx.stem));
            if shard_path.is_file() {
                shards.push(shard_path);
            }
        }
    }
    shards
}

/// Discover companion `.ms` and `.mn` bundles in a sibling or parent `Packs/` folder.
pub(crate) fn discover_companion_packs(ctx: &FolderLayoutContext<'_>) -> Vec<PathBuf> {
    let packs = ctx.dir.parent().unwrap_or(ctx.dir).join("Packs");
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
                .starts_with(ctx.stem)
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
        root: s.root,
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
                checksum: e.checksum as u32,
                ms_entry: Some(e.clone()),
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
        root: if is_standalone { root } else { s.root },
        ms: Some(ms.header),
    });
    s.image_count = s.images.len();
    Ok(())
}

/// Check if a `.wz` file is a numeric shard (e.g. `_000.wz`, `_042.wz`).
pub fn is_shard(p: &Path) -> bool {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let Some(prefix) = stem.rsplit_once('_').map(|(a, _)| a) else {
        return false;
    };
    !prefix.is_empty()
        && stem
            .rsplit('_')
            .next()
            .map(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false)
}

/// Returns the platform default MapleStory `Data` directory if configured.
///
/// - macOS: `~/Library/Application Support/MapleStory/Bottles/maplestory/drive_c/Nexon/Maple/Data`
/// - Windows: `C:\Nexon\Maple\Data` (or `C:/Nexon/Maple/Data`)
///
/// Can be overridden via the `MAPLE_DATA_PATH` environment variable.
pub fn default_maple_path() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("MAPLE_DATA_PATH") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var("HOME").ok().map(|home| {
            PathBuf::from(home).join(
                "Library/Application Support/MapleStory/Bottles/maplestory/drive_c/Nexon/Maple/Data",
            )
        })
    }
    #[cfg(target_os = "windows")]
    {
        Some(PathBuf::from(r"C:\Nexon\Maple\Data"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::env::var("HOME")
            .ok()
            .map(|home| PathBuf::from(home).join(".wine/drive_c/Nexon/Maple/Data"))
            .filter(|p| p.exists())
    }
}

/// Returns the platform default MapleStory `Data` directory if it exists on disk.
pub fn existing_default_maple_path() -> Option<PathBuf> {
    default_maple_path().filter(|p| p.exists())
}

fn is_supported_archive_ext(ext: &str) -> bool {
    matches!(ext, "wz" | "ms" | "mn" | "img")
}

fn collect_directory_archives_recursive(
    dir: &Path,
    current_depth: usize,
    max_depth: usize,
    out: &mut Vec<PathBuf>,
) {
    if current_depth > max_depth {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let p = entry.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            // Skip "Packs" folder because companion packs are automatically discovered & attached
            if name.eq_ignore_ascii_case("packs") {
                continue;
            }
            collect_directory_archives_recursive(&p, current_depth + 1, max_depth, out);
        } else if p.is_file() {
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if is_supported_archive_ext(&ext) && !is_shard(&p) {
                out.push(p);
            }
        }
    }
}

/// Discover candidate container archives in a directory hierarchy.
pub(crate) fn discover_directory_archives(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    collect_directory_archives_recursive(dir, 0, 5, &mut files);
    if files.is_empty() {
        return Ok(files);
    }
    // Sort files so that:
    // 1. Base.wz is first (to establish the top-level directory skeleton)
    // 2. All others alphabetically by path
    files.sort_by(|a, b| {
        let a_is_base = a
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("base"))
            .unwrap_or(false);
        let b_is_base = b
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("base"))
            .unwrap_or(false);
        match (a_is_base, b_is_base) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.cmp(b),
        }
    });
    Ok(files)
}

/// Recursively import a subtree from `source_tree` into `target_tree`, updating node file and image indices.
fn import_subtree(
    target_tree: &mut Tree,
    target_images: &mut [ImageMeta],
    source_tree: &Tree,
    target_parent: NodeId,
    source_node: NodeId,
    file_offset: usize,
    image_offset: usize,
) {
    let source_data = source_tree.get(source_node);
    let source_text = source_data.text.clone();
    let is_source_image = source_data.image.is_some();

    if is_source_image {
        let new_node = target_tree.add_child(target_parent, &source_text);
        let target_node_data = target_tree.get_mut(new_node);
        target_node_data.file = source_data.file.map(|f| f + file_offset);
        if let Some(img_idx) = source_data.image {
            let remapped_img = img_idx + image_offset;
            target_node_data.image = Some(remapped_img);
            target_images[remapped_img].root = new_node;
        }
        target_node_data.value = source_data.value.clone();

        for &child in &source_data.children {
            import_subtree(
                target_tree,
                target_images,
                source_tree,
                new_node,
                child,
                file_offset,
                image_offset,
            );
        }
        return;
    }

    let existing_dir = target_tree
        .get(target_parent)
        .children
        .iter()
        .copied()
        .find(|&c| {
            let d = target_tree.get(c);
            d.image.is_none() && d.text.eq_ignore_ascii_case(&source_text)
        });

    let target_dir_node = match existing_dir {
        Some(existing) => existing,
        None => {
            let new_node = target_tree.add_child(target_parent, &source_text);
            let target_node_data = target_tree.get_mut(new_node);
            target_node_data.file = source_data.file.map(|f| f + file_offset);
            target_node_data.value = source_data.value.clone();
            new_node
        }
    };

    for &child in &source_data.children {
        import_subtree(
            target_tree,
            target_images,
            source_tree,
            target_dir_node,
            child,
            file_offset,
            image_offset,
        );
    }
}

/// Recursively merge an already-loaded `source` structure into `target` under `target_parent`.
pub(crate) fn merge_structure_into(
    target: &mut Structure,
    mut source: Structure,
    target_parent: NodeId,
) {
    if target.version.is_none() && source.version.is_some() {
        target.version = source.version;
        target.encryption = source.encryption;
        target.key = source.key;
    }

    let file_offset = target.files.len();
    let image_offset = target.images.len();

    for mut handle in source.files.drain(..) {
        // The imported structure's arena is discarded below. Its file roots
        // must therefore point at the node that now owns its contents.
        handle.root = target_parent;
        target.files.push(handle);
    }

    for mut meta in source.images.drain(..) {
        meta.file += file_offset;
        target.images.push(meta);
    }

    let source_children = source.tree.get(source.root).children.clone();
    for child in source_children {
        import_subtree(
            &mut target.tree,
            &mut target.images,
            &source.tree,
            target_parent,
            child,
            file_offset,
            image_offset,
        );
    }

    target.image_count = target.images.len();
}

/// Load an entire directory of WZ archives (such as MapleStory's `Data` directory).
///
/// Recursively discovers all container archives (`.wz`, `.img`, `.ms`, `.mn`),
/// automatically merges KMST1125 numeric shards and companion packages, and
/// consolidates all package families under a unified hierarchical tree.
pub fn load_directory(dir: impl AsRef<Path>) -> Result<Structure> {
    raise_fd_limit();
    let dir = dir.as_ref();
    if !dir.is_dir() {
        return Err(Error::not_found(format!(
            "{} is not a directory",
            dir.display()
        )));
    }

    let plan = plan_inputs(dir)?;
    if plan.inputs.is_empty() {
        return Err(Error::not_found(format!(
            "no WZ archives found in {}",
            dir.display()
        )));
    }

    let mut root_struct = Structure::empty();
    let root_name = file_name_of(dir);
    root_struct.root = root_struct.tree.alloc(root_name);

    for planned in &plan.inputs {
        let file_path = &planned.path;
        let sub_struct = load_path(file_path)?;

        let stem = file_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let target_parent = if stem.eq_ignore_ascii_case("base") {
            root_struct.root
        } else {
            let rel_dir = file_path
                .parent()
                .and_then(|p| p.strip_prefix(dir).ok())
                .unwrap_or_else(|| Path::new(""));

            let mut cur_node = root_struct.root;
            for component in rel_dir.components() {
                let comp_str = component.as_os_str().to_str().unwrap_or("");
                if comp_str.is_empty() || comp_str == "." {
                    continue;
                }
                cur_node = match root_struct.tree.child_ignore_case(cur_node, comp_str) {
                    Some(n) => n,
                    None => root_struct.tree.add_child(cur_node, comp_str),
                };
            }

            let is_img = file_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("img"));

            if !is_img {
                let last_comp = rel_dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if !stem.eq_ignore_ascii_case(last_comp) {
                    cur_node = match root_struct.tree.child_ignore_case(cur_node, stem) {
                        Some(n) => n,
                        None => root_struct.tree.add_child(cur_node, stem),
                    };
                }
            }
            cur_node
        };

        merge_structure_into(&mut root_struct, sub_struct, target_parent);
    }

    Ok(root_struct)
}

/// Ensure the process has enough file descriptors to open multi-archive and sharded WZ structures.
///
/// On macOS the default soft limit is 256, which is easily exhausted when loading
/// large or sharded directory structures (such as real MapleStory installations with 800+ files).
/// This function attempts to bump the soft limit to at least 10,240 (or the hard limit).
#[cfg(unix)]
pub fn raise_fd_limit() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: `getrlimit` and `setrlimit` are standard POSIX libc system calls.
        // `&mut rlim` points to a valid, stack-allocated, zero-initialized `libc::rlimit` struct.
        // Calling getrlimit/setrlimit does not dereference invalid memory or cause data races,
        // and bumping `rlim_cur` up to min(10240, rlim_max) strictly respects operating system limits.
        #[allow(unsafe_code)]
        unsafe {
            let mut rlim = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            if libc::getrlimit(libc::RLIMIT_NOFILE, &mut rlim) == 0 {
                let target = 10240.min(rlim.rlim_max);
                if rlim.rlim_cur < target {
                    rlim.rlim_cur = target;
                    let _ = libc::setrlimit(libc::RLIMIT_NOFILE, &rlim);
                }
            }
        }
    });
}

#[cfg(not(unix))]
pub fn raise_fd_limit() {}

/// Load an archive or container from `path`.
pub fn load_path(path: impl AsRef<Path>) -> Result<Structure> {
    raise_fd_limit();
    let path = path.as_ref();
    if !path.exists() {
        return Err(Error::not_found(format!(
            "{} does not exist",
            path.display()
        )));
    }
    let mut s = if path.is_dir() {
        let mut loaded = load_directory(path)?;
        loaded.base_dir = Some(path.to_path_buf());
        return Ok(loaded);
    } else {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        match ext.as_str() {
            "img" => load_img(path)?,
            "ms" | "mn" => load_ms(path)?,
            _ => load_wz(path)?,
        }
    };
    if s.base_dir.is_none() {
        s.base_dir = crate::structure::detect_maple_data_dir(path);
    }
    Ok(s)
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
            let mut file = slice;
            let file_name = file_name_of(&name).to_lowercase();
            let ms = MsFile::open_bytes(&mut file, &file_name)?;
            merge_ms_bundle(&mut s, file, &name, ms)?;
            Ok(s)
        }
        ContainerKind::Wz | ContainerKind::ListWz => wz_from_slice(slice, &name),
    }
}

/// Discover and attach KMST1125 numeric shards and companion packages.
pub(crate) fn attach_shards_and_packs(
    s: &mut Structure,
    ctx: &FolderLayoutContext<'_>,
) -> Result<()> {
    let shards = discover_shards(ctx);
    for shard in shards {
        merge_wz_shard(s, &shard)?;
    }
    let packs = discover_companion_packs(ctx);
    for pack in packs {
        // Silently skip companion packs that cannot be decrypted or have incompatible headers
        let _ = merge_ms_file(s, &pack);
    }
    Ok(())
}

/// Load a `.wz` archive, transparently discovering and merging KMST1125 shards
/// and companion packages if present, with a single inspection pass.
pub fn load_wz(path: impl AsRef<Path>) -> Result<Structure> {
    let path = path.as_ref();
    let name = file_name_of(path);
    if name.eq_ignore_ascii_case("list.wz") {
        return load_list_wz(path);
    }

    let file = Slice::open(path)?;
    let mut s = wz_from_slice(file, path)?;

    let ctx = FolderLayoutContext::from_path(path);
    let ini_candidates = [
        ctx.dir.join(format!("{}.ini", ctx.stem)),
        ctx.dir.join(format!("{}.ini", ctx.base_name)),
    ];
    let has_ini = ini_candidates.iter().any(|p| p.is_file());

    // In KMST1125 folder layout, the base archive has an .ini sibling and
    // no images directly under its root (only subdirectories).
    if has_ini && s.images.is_empty() {
        attach_shards_and_packs(&mut s, &ctx)?;
    }

    Ok(s)
}

/// Load a KMST1125 folder layout explicitly.
pub fn load_wz_folder(path: impl AsRef<Path>) -> Result<Structure> {
    let path = path.as_ref();
    let mut s = load_wz(path)?;
    if s.files.len() == 1 {
        let ctx = FolderLayoutContext::from_path(path);
        attach_shards_and_packs(&mut s, &ctx)?;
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
            ms_entry: None,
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
        ms_image_cache: std::sync::Mutex::new(None),
        base_dir: None,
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
    let mut file = Slice::open(path)?;
    let file_name = file_name_of(path).to_lowercase();
    let ms = MsFile::open_bytes(&mut file, &file_name)?;
    merge_ms_bundle(s, file, path, ms)
}

/// Attach an `.ms` file from bytes to an existing structure.
pub fn merge_ms_bytes(s: &mut Structure, bytes: Vec<u8>, name: impl Into<PathBuf>) -> Result<()> {
    let path = name.into();
    let file_name = file_name_of(&path).to_lowercase();
    let mut file = Slice::from_bytes(bytes, &path);
    let ms = MsFile::open_bytes(&mut file, &file_name)?;
    merge_ms_bundle(s, file, &path, ms)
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
        ms_image_cache: std::sync::Mutex::new(None),
        base_dir: crate::structure::detect_maple_data_dir(path),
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
