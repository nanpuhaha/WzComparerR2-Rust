//! The loaded WZ structure: files, images, and the property tree.
//!
//! A [`Structure`] is one input (a `.wz`, a `.img`, or an `.ms` bundle) plus
//! whatever companion files were needed to make sense of it. Images are parsed
//! lazily because a single `Base.wz` can hold tens of gigabytes of texture
//! data; only the directory tree is read up front.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::crypto::{KeyType, Keystream, StringEncoding};
use crate::error::{Error, Result};
use crate::header::Header;
use crate::image::{self, ImageContext};
use crate::ms::{MsEntry, MsHeader};
use crate::node::{NodeEntry, NodeId, Value};
use crate::reader::Slice;
use crate::tree::Tree;

/// What kind of container a loaded file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// A `.wz` archive.
    Wz,
    /// A standalone `.img`.
    Img,
    /// An `.ms` / `.mn` bundle.
    Ms,
}

/// One opened container file.
#[derive(Debug)]
pub struct WzFileHandle {
    pub path: PathBuf,
    pub kind: FileKind,
    /// `None` for `.img` and `.ms` files, which have no WZ header.
    pub header: Option<Header>,
    /// Window over the whole file.
    pub slice: Slice,
    /// Keystream for this file's names and payload chunks.
    pub key: KeyType,
    /// Client version, when detected.
    pub version: Option<u32>,
    /// `true` for the pseudo-files created by the KMST1125 folder layout.
    pub is_sub_dir: bool,
    /// Tree node at which this file's contents are attached.
    ///
    /// In a merged structure, several file handles may share the same owning node.
    pub root: NodeId,
    /// MS bookkeeping, when [`Self::kind`] is [`FileKind::Ms`].
    pub ms: Option<MsHeader>,
}

/// Bookkeeping for one lazily-parsed image.
#[derive(Debug, Clone)]
pub struct ImageMeta {
    pub name: String,
    /// Index into [`Structure::files`].
    pub file: usize,
    /// Absolute offset of the payload.
    pub offset: u64,
    pub size: u32,
    pub checksum: u32,
    /// MS bundle entry metadata, including its per-image decryption seed.
    pub ms_entry: Option<MsEntry>,
    /// Keystream for this image's payload chunks. Some images differ from the
    /// file-wide key.
    pub key: KeyType,
    /// Tree node standing for this image.
    pub root: NodeId,
    /// `true` once the property tree has been parsed.
    pub extracted: bool,
}

/// High-level session facade over a loaded archive.
pub type Session = Structure;

/// A loaded WZ structure.
#[derive(Debug)]
pub struct Structure {
    pub files: Vec<WzFileHandle>,
    pub images: Vec<ImageMeta>,
    pub tree: Tree,
    /// Top-level node; its text is the input file name.
    pub root: NodeId,
    /// File-wide keystream.
    pub key: KeyType,
    /// Client version of the primary file.
    pub version: Option<u32>,
    /// Human readable encryption label, as WZ-Dumper prints it.
    pub encryption: String,
    /// `true` when the input was a `List.wz`, whose contents are file names.
    pub use_list_wz: bool,
    /// Entries read from a sibling `List.wz`.
    pub list: Vec<String>,
    /// Total image count across all files.
    pub image_count: usize,
    /// Set when a checksum mismatch should be ignored.
    pub skip_checksums: bool,
    /// One-entry cache so repeated asset reads from the same MS image reuse
    /// its decrypted bytes without retaining every visited image in memory.
    pub(crate) ms_image_cache: Mutex<Option<(usize, Arc<[u8]>)>>,
    /// Base directory of the MapleStory dataset, used for cross-archive outlink resolution.
    pub base_dir: Option<PathBuf>,
}

pub use crate::container::ContainerKind;

impl Structure {
    /// Load whatever `path` points at, dispatching on extension.
    pub fn load(path: impl AsRef<Path>) -> Result<Structure> {
        crate::container::load_path(path)
    }

    /// Load an archive from bytes already in memory.
    pub fn from_bytes(bytes: Vec<u8>, name: impl Into<PathBuf>) -> Result<Structure> {
        crate::container::load_bytes(bytes, name)
    }

    /// Merge an `.ms` / `.mn` bundle into an already-loaded structure.
    pub fn merge_ms_file(&mut self, path: impl AsRef<Path>) -> Result<()> {
        crate::container::merge_ms_file(self, path.as_ref())
    }

    /// Merge an MS bundle whose bytes are already in memory.
    pub fn merge_ms_bytes(&mut self, bytes: Vec<u8>, name: impl Into<PathBuf>) -> Result<()> {
        crate::container::merge_ms_bytes(self, bytes, name)
    }

    pub fn empty() -> Structure {
        let mut tree = Tree::new();
        let root = tree.alloc("root");
        Structure {
            files: Vec::new(),
            images: Vec::new(),
            tree,
            root,
            key: KeyType::Bms,
            version: None,
            encryption: "None".to_string(),
            use_list_wz: false,
            list: Vec::new(),
            image_count: 0,
            skip_checksums: false,
            ms_image_cache: Mutex::new(None),
            base_dir: None,
        }
    }

    // ---- image access ---------------------------------------------------

    /// Byte window covering one image's payload.
    pub fn image_slice(&self, img: usize) -> Result<Slice> {
        let meta = self
            .images
            .get(img)
            .ok_or_else(|| Error::not_found(format!("image index {img} is out of range")))?;
        let file = &self.files[meta.file];
        if let Some(entry) = &meta.ms_entry {
            let header = file
                .ms
                .as_ref()
                .ok_or_else(|| Error::invalid("MS image is missing its bundle header"))?;
            let mut cache = self
                .ms_image_cache
                .lock()
                .map_err(|_| Error::invalid("MS image cache lock is poisoned"))?;
            if let Some((cached_image, bytes)) = cache.as_ref() {
                if *cached_image == img {
                    return Ok(Slice::from_shared_bytes(
                        Arc::clone(bytes),
                        file.path.clone(),
                    ));
                }
            }
            let mut source = file.slice.sub(0, file.slice.file_len())?;
            let bytes = Arc::<[u8]>::from(crate::ms::decrypt_image(header, entry, &mut source)?);
            *cache = Some((img, Arc::clone(&bytes)));
            Ok(Slice::from_shared_bytes(bytes, file.path.clone()))
        } else {
            file.slice.sub(meta.offset, meta.size as u64)
        }
    }

    /// `true` when the image is a Lua script rather than a property tree.
    pub fn is_lua_image(img: &ImageMeta) -> bool {
        img.name.to_lowercase().ends_with("lua")
    }

    /// Verify an image's checksum, if it has one.
    pub fn verify_checksum(&self, img: usize) -> Result<bool> {
        let meta = &self.images[img];
        if let Some(entry) = &meta.ms_entry {
            return Ok(crate::ms::image_checksum_ok(entry));
        }
        if meta.checksum == 0 || self.skip_checksums || meta.size == 0 {
            return Ok(true);
        }
        let mut s = self.image_slice(img)?;
        let sum = s.sum_bytes(meta.size as usize)?;
        Ok(sum == meta.checksum)
    }

    /// Parse an image's property tree if it has not been parsed yet.
    pub fn extract_image(&mut self, img: usize) -> Result<()> {
        if img >= self.images.len() {
            return Err(Error::not_found(format!(
                "image index {img} is out of range"
            )));
        }
        if self.images[img].extracted {
            return Ok(());
        }
        let root = self.images[img].root;
        let key = self.images[img].key;
        if Structure::is_lua_image(&self.images[img]) {
            let mut slice = self.image_slice(img)?;
            image::parse_lua_image(&mut self.tree, root, &mut slice)?;
            self.images[img].extracted = true;
            return Ok(());
        }

        let mut slice = self.image_slice(img)?;
        let mut ctx = ImageContext::new(key);
        if image::parse_image(&mut self.tree, root, &mut slice, &mut ctx).is_ok() {
            self.images[img].extracted = true;
            return Ok(());
        }

        if key != self.key {
            let mut slice = self.image_slice(img)?;
            let mut ctx = ImageContext::new(self.key);
            if image::parse_image(&mut self.tree, root, &mut slice, &mut ctx).is_ok() {
                self.images[img].key = self.key;
                self.images[img].extracted = true;
                return Ok(());
            }
        }

        for candidate in KeyType::DETECTION_ORDER {
            if candidate == key || candidate == self.key {
                continue;
            }
            let mut slice = self.image_slice(img)?;
            let mut ctx = ImageContext::new(candidate);
            if image::parse_image(&mut self.tree, root, &mut slice, &mut ctx).is_ok() {
                self.images[img].key = candidate;
                self.images[img].extracted = true;
                return Ok(());
            }
        }

        let mut slice = self.image_slice(img)?;
        let mut ctx = ImageContext::new(key);
        image::parse_image(&mut self.tree, root, &mut slice, &mut ctx)
    }

    /// Unload an image's parsed property tree and payloads from memory.
    ///
    /// Frees all descendant node values, child vectors, and canvas/sound data
    /// allocated during `extract_image`, resetting `extracted` to false. This
    /// guarantees zero memory leaks during exhaustive streaming audits across
    /// massive 50GB+ WZ archives containing tens of thousands of images.
    pub fn unload_image(&mut self, img: usize) {
        if img < self.images.len() && self.images[img].extracted {
            let root = self.images[img].root;
            self.tree.prune_subtree(root);
            self.images[img].extracted = false;
        }
    }

    /// Parse an image only if its name matches, else return it unparsed.
    pub fn ensure_extracted(&mut self, node: NodeId) -> Result<()> {
        if let Some(i) = self.tree.get(node).image {
            self.extract_image(i)?;
        }
        Ok(())
    }

    /// Find a node by a `\`-separated path, extracting images along the way.
    pub fn find_path(&mut self, from: NodeId, path: &str) -> Option<NodeId> {
        let mut cur = from;
        if let Some(i) = self.tree.get(cur).image {
            let _ = self.extract_image(i);
        }
        for part in path.split(['\\', '/']) {
            if part.is_empty() {
                continue;
            }
            cur = self.tree.child(cur, part)?;
            if let Some(i) = self.tree.get(cur).image {
                let _ = self.extract_image(i);
            }
        }
        Some(cur)
    }

    /// Find a direct child, falling back to case-insensitive and `.img` suffix matching.
    fn find_child_flexible(&self, parent: NodeId, name: &str) -> Option<NodeId> {
        if let Some(c) = self.tree.child(parent, name) {
            return Some(c);
        }
        if let Some(c) = self.tree.child_ignore_case(parent, name) {
            return Some(c);
        }
        if !name.ends_with(".img") {
            let with_img = format!("{name}.img");
            if let Some(c) = self.tree.child(parent, &with_img) {
                return Some(c);
            }
            return self.tree.child_ignore_case(parent, &with_img);
        } else if let Some(without_img) = name.strip_suffix(".img") {
            if let Some(c) = self.tree.child(parent, without_img) {
                return Some(c);
            }
            return self.tree.child_ignore_case(parent, without_img);
        }
        None
    }

    /// Follow a `/`-separated path inside an image or across containers, extracting as needed.
    pub fn find_path_extract(&mut self, from: NodeId, segments: &[&str]) -> Option<NodeId> {
        let mut cur = from;
        if let Some(i) = self.tree.get(cur).image {
            let _ = self.extract_image(i);
        }
        for part in segments {
            if part.is_empty() {
                continue;
            }
            cur = self.find_child_flexible(cur, part)?;
            if let Some(i) = self.tree.get(cur).image {
                let _ = self.extract_image(i);
            }
        }
        Some(cur)
    }

    /// `Wz_Uol.HandleUol`: resolve a `UOL` node to the node it points at.
    ///
    /// `..` walks up one level, and stepping off the top of an image re-enters
    /// the directory tree, optionally appending `.img`.
    pub fn resolve_uol(&mut self, node: NodeId) -> Option<NodeId> {
        let target = match &self.tree.get(node).value {
            Some(Value::Uol(t)) => t.clone(),
            _ => return None,
        };
        if target.is_empty() {
            return None;
        }
        let mut cur = self.tree.get(node).parent?;
        let mut out_of_image = false;

        for segment in target.split('/') {
            if segment == ".." {
                match self.tree.get(cur).parent {
                    Some(p) => cur = p,
                    None => {
                        // Left the image: jump back to the directory tree and
                        // remember that the next lookup may need `.img`.
                        {
                            let i = self.tree.get(cur).image?;
                            {
                                let p = self
                                    .tree
                                    .owning_image_node(cur)
                                    .and_then(|n| self.tree.get(n).parent)?;
                                cur = p;
                                out_of_image = true;
                            }
                            let _ = i;
                        }
                    }
                }
            } else {
                let found = self.find_path_extract(cur, &[segment]);
                let mut found = match found {
                    Some(f) => f,
                    None => {
                        if out_of_image {
                            let alt = format!("{segment}.img");
                            {
                                let f = self.find_path_extract(cur, &[alt.as_str()])?;
                                out_of_image = false;
                                f
                            }
                        } else {
                            return None;
                        }
                    }
                };
                // A UOL may chain: keep resolving while the target is another UOL.
                let mut guard = 0;
                while matches!(self.tree.get(found).value, Some(Value::Uol(_))) && guard < 16 {
                    guard += 1;
                    match self.resolve_uol(found) {
                        Some(next) => found = next,
                        None => break,
                    }
                }
                cur = found;
            }
        }
        Some(cur)
    }

    /// Resolve an outlink path across the archive root or companion packages.
    fn resolve_outlink(&mut self, segments: &[&str]) -> Option<NodeId> {
        if segments.is_empty() {
            return None;
        }
        // 1. Try finding from self.root directly
        if let Some(n) = self.find_path_extract(self.root, segments) {
            return Some(n);
        }
        // 2. If first segment matches root name (e.g. "Base.wz" or "Character"), skip it
        if segments.len() > 1 {
            let root_text = self.tree.get(self.root).text.clone();
            let root_stem = strip_wz_ext(&root_text);
            if segments[0].eq_ignore_ascii_case(&root_text)
                || segments[0].eq_ignore_ascii_case(&root_stem)
            {
                if let Some(n) = self.find_path_extract(self.root, &segments[1..]) {
                    return Some(n);
                }
            }
            // 3. If root has no child matching segments[0], but does match segments[1]
            if self.find_child_flexible(self.root, segments[0]).is_none() {
                if let Some(n) = self.find_path_extract(self.root, &segments[1..]) {
                    return Some(n);
                }
            }
        }

        // 4. On-demand resolution from disk if base_dir is available
        if let Some(base_dir) = self.base_dir.clone() {
            return self.resolve_outlink_from_disk(&base_dir, segments);
        }

        None
    }

    /// On-demand resolution of cross-archive outlinks from the file system.
    fn resolve_outlink_from_disk(&mut self, base_dir: &Path, segments: &[&str]) -> Option<NodeId> {
        let img_pos = segments.iter().position(|s| {
            let lower = s.to_ascii_lowercase();
            lower.ends_with(".img")
        })?;

        let path_segments = &segments[..img_pos];
        if path_segments.is_empty() {
            return None;
        }

        let mut target_dir = base_dir.to_path_buf();
        for seg in path_segments {
            target_dir.push(seg);
        }

        let target_file = if target_dir.is_dir() {
            let default_name = path_segments.last().copied().unwrap_or("");
            let candidate = target_dir.join(format!("{default_name}.wz"));
            if candidate.is_file() {
                Some(candidate)
            } else {
                std::fs::read_dir(&target_dir)
                    .ok()?
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .find(|p| {
                        p.extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("wz"))
                    })
            }
        } else {
            let with_ext = target_dir.with_extension("wz");
            if with_ext.is_file() {
                Some(with_ext)
            } else {
                None
            }
        };

        if let Some(wz_file_path) = target_file {
            let already_loaded = self.files.iter().any(|f| f.path == wz_file_path);
            if !already_loaded {
                if let Ok(sub_struct) = crate::container::load_path(&wz_file_path) {
                    let mut parent_node = self.root;
                    for seg in path_segments {
                        parent_node = match self.tree.child_ignore_case(parent_node, seg) {
                            Some(n) => n,
                            None => self.tree.add_child(parent_node, *seg),
                        };
                    }
                    crate::container::merge_structure_into(self, sub_struct, parent_node);
                }
            }
        }

        // Try searching again after on-demand load
        if let Some(n) = self.find_path_extract(self.root, segments) {
            return Some(n);
        }
        if segments.len() > 1 {
            let root_text = self.tree.get(self.root).text.clone();
            let root_stem = strip_wz_ext(&root_text);
            if segments[0].eq_ignore_ascii_case(&root_text)
                || segments[0].eq_ignore_ascii_case(&root_stem)
            {
                if let Some(n) = self.find_path_extract(self.root, &segments[1..]) {
                    return Some(n);
                }
            }
            if self.find_child_flexible(self.root, segments[0]).is_none() {
                if let Some(n) = self.find_path_extract(self.root, &segments[1..]) {
                    return Some(n);
                }
            }
        }

        None
    }

    /// Split a link path by forward or backward slashes into non-empty segments.
    #[inline]
    fn split_link_path(s: &str) -> Vec<&str> {
        s.split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect()
    }

    /// Resolve `_inlink`, `_outlink`, and `UOL` chains to the canvas that holds the pixels.
    ///
    /// Mirrors `WzExtractor.GetLinkedSourceNode`, looping until no link remains.
    pub fn resolve_linked_node(&mut self, node: NodeId) -> Option<NodeId> {
        let mut cur = node;
        for _ in 0..16 {
            let _ = self.ensure_extracted(cur);

            // 1. If cur itself is a UOL node, resolve it.
            if matches!(self.tree.get(cur).value, Some(Value::Uol(_))) {
                cur = self.resolve_uol(cur)?;
                continue;
            }

            // 2. If cur has a child named "UOL" / "uol" (either Value::Uol or a string path), resolve it.
            if let Some(uol_child) = self.tree.child_ignore_case(cur, "uol") {
                let _ = self.ensure_extracted(uol_child);
                if matches!(self.tree.get(uol_child).value, Some(Value::Uol(_))) {
                    cur = self.resolve_uol(uol_child)?;
                    continue;
                }
            }
            if let Some(v) = self.child_string_ignore_case(cur, "uol") {
                let segments = Self::split_link_path(&v);
                if v.starts_with('/') || v.starts_with('\\') {
                    if let Some(target) = self.resolve_outlink(&segments) {
                        cur = target;
                        continue;
                    }
                }
                if let Some(parent) = self.tree.get(cur).parent {
                    if let Some(target) = self.find_path_extract(parent, &segments) {
                        cur = target;
                        continue;
                    }
                }
                if let Some(img) = self.tree.image_of(cur) {
                    let img_node = self.images[img].root;
                    if let Some(target) = self.find_path_extract(img_node, &segments) {
                        cur = target;
                        continue;
                    }
                }
            }

            // 3. If cur has an `_inlink` child, resolve relative to current image.
            if let Some(v) = self.child_string(cur, "_inlink") {
                let img = self.tree.image_of(cur)?;
                let img_node = self.images[img].root;
                let segments = Self::split_link_path(&v);
                let img_name = self.images[img].name.clone();
                let img_stem = Structure::image_dir_name(&img_name);
                let eff_segments = if !segments.is_empty()
                    && (segments[0].eq_ignore_ascii_case(&img_name)
                        || segments[0].eq_ignore_ascii_case(&img_stem))
                {
                    &segments[1..]
                } else {
                    &segments[..]
                };
                cur = self.find_path_extract(img_node, eff_segments)?;
                continue;
            }

            // 4. If cur has an `_outlink` child, resolve across the archive.
            if let Some(v) = self.child_string(cur, "_outlink") {
                let segments = Self::split_link_path(&v);
                cur = self.resolve_outlink(&segments)?;
                continue;
            }

            // No further links to follow
            return Some(cur);
        }
        None
    }

    /// Read a string child of `node`.
    pub fn child_string(&mut self, node: NodeId, name: &str) -> Option<String> {
        let child = self.tree.child(node, name)?;
        let _ = self.ensure_extracted(child);
        match &self.tree.get(child).value {
            Some(Value::Text(s)) => Some(s.clone()),
            _ => None,
        }
    }

    /// Read a string child of `node`, ignoring case.
    pub fn child_string_ignore_case(&mut self, node: NodeId, name: &str) -> Option<String> {
        let child = self.tree.child_ignore_case(node, name)?;
        let _ = self.ensure_extracted(child);
        match &self.tree.get(child).value {
            Some(Value::Text(s)) => Some(s.clone()),
            _ => None,
        }
    }

    /// The node that stands for `img`.
    pub fn image_node(&self, img: usize) -> Option<NodeId> {
        self.images.get(img).map(|i| i.root)
    }

    /// Name of the image owning `node`.
    pub fn image_name_of(&self, node: NodeId) -> Option<&str> {
        let i = self.tree.image_of(node)?;
        self.images.get(i).map(|m| m.name.as_str())
    }

    /// Directory name an image's payload lives in, relative to the dump root.
    ///
    /// WZ-Dumper uses the `.img` name minus its extension, so `Item/100.img`
    /// becomes `Item/100`.
    pub fn image_dir_name(name: &str) -> String {
        match name.rfind('.') {
            Some(i) => name[..i].to_string(),
            None => name.to_string(),
        }
    }

    /// `Wz_Node.FullPathToFile`: the path used to name output files.
    ///
    /// Stops at the owning `.wz`, whose extension is dropped, so the result is
    /// relative to the dump folder.
    pub fn full_path_to_file(&self, node: NodeId) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut cur = Some(node);
        while let Some(n) = cur {
            let d = self.tree.get(n);
            if let Some(fi) = d.file {
                if !self.files.get(fi).map(|f| f.is_sub_dir).unwrap_or(false) {
                    parts.push(strip_wz_ext(&d.text));
                    break;
                }
            }
            parts.push(d.text.clone());
            cur = d.parent;
        }
        parts.reverse();
        parts.join("\\")
    }

    /// `Wz_Node.FullPath`, for diagnostics.
    pub fn full_path(&self, node: NodeId) -> String {
        self.tree.full_path(node)
    }

    /// Iterate every image in file order.
    pub fn images(&self) -> impl Iterator<Item = (usize, &ImageMeta)> {
        self.images.iter().enumerate()
    }

    /// Recursively count nodes under a node.
    pub fn node_count(&self, node: NodeId) -> usize {
        self.tree.count(node)
    }

    /// Return the image-relative slash path for a node.
    pub fn image_slash_path(&self, node: NodeId) -> String {
        let mut cur = Some(node);
        let mut segments = Vec::new();
        while let Some(n) = cur {
            let d = self.tree.get(n);
            segments.push(d.text.as_str());
            if d.text.ends_with(".img") || d.parent.is_none() {
                break;
            }
            cur = d.parent;
        }
        segments.reverse();
        segments.join("/")
    }

    /// Construct a [`NodeEntry`] for a node with an optional precalculated image path.
    fn make_node_entry(&self, node: NodeId, image_path: Option<String>) -> NodeEntry {
        let data = self.tree.get(node);
        let img_path = image_path.unwrap_or_else(|| self.image_slash_path(node));
        NodeEntry::new(
            self.full_path(node),
            img_path,
            data.text.trim().to_string(),
            data.value.as_ref(),
            data.is_property(),
            data.children.len(),
        )
    }

    /// Summarise a single node into a [`NodeEntry`].
    pub fn node_entry(&self, node: NodeId) -> NodeEntry {
        self.make_node_entry(node, None)
    }

    /// Extract an image if needed and flatten its subtree into pre-order [`NodeEntry`] records.
    ///
    /// The search uses an iterative stack to avoid exceeding recursion limits on deeply nested trees.
    pub fn flatten_image_nodes(&mut self, img: usize) -> Result<Vec<NodeEntry>> {
        self.extract_image(img)?;
        let root = match self.images.get(img) {
            Some(m) => m.root,
            None => return Err(Error::invalid(format!("image index {img} out of bounds"))),
        };

        let mut out = Vec::new();
        let root_name = self.tree.get(root).text.clone();
        let mut stack = vec![(root, root_name)];
        while let Some((node, img_path)) = stack.pop() {
            out.push(self.make_node_entry(node, Some(img_path.clone())));
            let data = self.tree.get(node);
            for c in data.children.iter().rev() {
                let child_data = self.tree.get(*c);
                let child_path = format!("{img_path}/{}", child_data.text);
                stack.push((*c, child_path));
            }
        }
        Ok(out)
    }

    /// Read a canvas payload and encode it directly as PNG bytes.
    ///
    /// Transparently resolves `_inlink`, `_outlink`, and `UOL` references before decoding.
    pub fn canvas_png(&mut self, img: usize, canvas_node: NodeId, page: u32) -> Result<Vec<u8>> {
        let decoded = self.canvas_page(img, canvas_node, page)?;
        crate::png::encode_png(&decoded)
    }

    /// Read a canvas payload and return width, height, and raw 8-bit RGBA pixels.
    ///
    /// Transparently resolves `_inlink`, `_outlink`, and `UOL` references before decoding.
    pub fn canvas_rgba8(
        &mut self,
        img: usize,
        canvas_node: NodeId,
        page: u32,
    ) -> Result<(u32, u32, Vec<u8>)> {
        let decoded = self.canvas_page(img, canvas_node, page)?;
        Ok(decoded.to_rgba8())
    }

    /// Read a canvas payload for an image, page `page`.
    pub(crate) fn canvas_page(
        &mut self,
        img: usize,
        canvas_node: NodeId,
        page: u32,
    ) -> Result<crate::png::Decoded> {
        let target_node = self
            .resolve_linked_node(canvas_node)
            .ok_or_else(|| Error::invalid("could not resolve canvas node link"))?;
        let target_img = self.tree.image_of(target_node).unwrap_or(img);
        let meta = &self.images[target_img];
        let info = match self.tree.get(target_node).value.as_ref() {
            Some(Value::Canvas(i)) => *i,
            _ => return Err(Error::invalid("node does not hold a canvas")),
        };
        let mut slice = self.image_slice(target_img)?;
        crate::png::extract_page(&mut slice, &info, meta.key, page)
    }

    /// Read a sound payload for a node and wrap it as a playable file.
    ///
    /// Returns the raw bytes plus the extension WZ-Dumper would use.
    pub fn sound_bytes(&self, img: usize, node: NodeId) -> Result<(Vec<u8>, &'static str)> {
        let info = match self.tree.get(node).value.as_ref() {
            Some(Value::Sound(i)) => i.clone(),
            _ => return Err(Error::invalid("node does not hold a sound")),
        };
        let name = self.tree.get(node).text.clone();
        let mut slice = self.image_slice(img)?;
        let payload = crate::sound::read_payload(&mut slice, &info)?;
        let ext = crate::sound::extension_for(&info, &name);
        let bytes = match info.sound_type() {
            crate::sound::SoundType::Pcm => match info.format {
                Some(f) => crate::sound::wrap_pcm_wav(&f, &payload),
                None => payload,
            },
            // MP3 and binary blobs are written verbatim. WZ-Dumper crashes on
            // the binary case; writing the bytes under the same extension is
            // what the data obviously wants.
            _ => payload,
        };
        Ok((bytes, ext))
    }

    /// Read a `RawData` / `Video` payload.
    pub fn blob_bytes(&self, img: usize, node: NodeId) -> Result<Vec<u8>> {
        let blob = match self.tree.get(node).value.as_ref() {
            Some(Value::Raw(b)) | Some(Value::Video(b)) => *b,
            _ => return Err(Error::invalid("node does not hold raw data")),
        };
        let mut slice = self.image_slice(img)?;
        slice.read_vec_at(blob.offset as u64, blob.data_len as usize)
    }

    /// `true` when the file-wide keystream was detected as unencrypted.
    pub fn is_unencrypted(&self) -> bool {
        self.key == KeyType::Bms
    }

    /// Format description of the canvas (e.g. "Argb8888", "Dxt3", "Bc7"), resolving links if necessary.
    pub fn canvas_format_name(&mut self, canvas_node: NodeId) -> String {
        let target = self.resolve_linked_node(canvas_node).unwrap_or(canvas_node);
        match self.tree.get(target).value {
            Some(Value::Canvas(ref info)) => format!("{:?}", info.format),
            _ => "Unknown".to_string(),
        }
    }

    /// Origin `(x, y)` coordinate vector of the canvas, resolving links if necessary.
    pub fn canvas_origin(&mut self, canvas_node: NodeId) -> Option<(i32, i32)> {
        let target = self.resolve_linked_node(canvas_node).unwrap_or(canvas_node);
        let find_origin = |tree: &crate::tree::Tree, node: NodeId| -> Option<(i32, i32)> {
            for &child in &tree.get(node).children {
                let cdata = tree.get(child);
                if cdata.text == "origin" {
                    if let Some(Value::Vector(v)) = cdata.value {
                        return Some((v.x, v.y));
                    }
                }
            }
            None
        };
        find_origin(&self.tree, canvas_node).or_else(|| find_origin(&self.tree, target))
    }

    fn extract_image_root(&mut self, img: usize) -> Result<NodeId> {
        self.extract_image(img)?;
        self.images
            .get(img)
            .map(|meta| meta.root)
            .ok_or_else(|| Error::NotFound(format!("image index {img} is out of range")))
    }

    /// Serialise one image to XML without touching the filesystem.
    pub fn image_xml(&mut self, img: usize, _main_dir: Option<&str>) -> Result<String> {
        let root = self.extract_image_root(img)?;
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
        let mut adapter = crate::dumper::XmlAdapter::new(&mut out);
        crate::dumper::format_node_walk(&self.tree, root, &mut adapter);
        Ok(out)
    }

    /// Serialise one image to JSON without touching the filesystem.
    pub fn image_json(&mut self, img: usize, _main_dir: Option<&str>) -> Result<String> {
        let root = self.extract_image_root(img)?;
        let mut out = crate::dumper::JsonWriter::new();
        out.begin_document();
        let mut adapter = crate::dumper::JsonAdapter::new(&mut out);
        crate::dumper::format_node_walk(&self.tree, root, &mut adapter);
        out.end_document();
        Ok(out.finish())
    }
}

pub(crate) fn file_name_of(p: &Path) -> String {
    p.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown.wz")
        .to_string()
}

/// Drop a trailing `.wz`, case-insensitively.
pub fn strip_wz_ext(name: &str) -> String {
    if name.len() >= 3 && name[name.len() - 3..].eq_ignore_ascii_case(".wz") {
        name[..name.len() - 3].to_string()
    } else {
        name.to_string()
    }
}

/// `Wz_Structure.IsKMST1125WzFormat`: a `.wz` with a sibling `.ini` and no
/// images of its own is really a folder index.
pub fn is_kmst1125(path: &Path) -> bool {
    crate::container::is_kmst1125(path)
}

/// Read the file-name list out of a `List.wz`.
pub fn read_list_wz(path: &Path) -> Result<Vec<String>> {
    let mut f = Slice::open(path)?;
    let len = f.file_len();
    f.seek(4);
    let check = f.read_u8()?;

    // The obfuscation key is whichever legacy IV XORs this byte to `'d'`.
    let mut keys = Keystream::new(KeyType::Bms);
    let gms_iv = KeyType::Gms.iv().map(|iv| iv[0]).unwrap_or(0);
    let kms_iv = KeyType::Kms.iv().map(|iv| iv[0]).unwrap_or(0);
    if (check ^ gms_iv) == b'd' {
        keys = Keystream::new(KeyType::Gms);
    } else if (check ^ kms_iv) == b'd' {
        keys = Keystream::new(KeyType::Kms);
    }

    let mut out = Vec::new();
    f.seek(0);
    while f.pos() < len {
        let n = match f.read_u32() {
            Ok(v) => v as usize,
            Err(_) => break,
        };
        let chars = n.saturating_mul(2);
        let mut buf = match f.read_vec(chars) {
            Ok(b) => b,
            Err(_) => break,
        };
        keys.apply(&mut buf, 0);
        let text: String = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .filter_map(|u| char::from_u32(u as u32))
            .collect();
        f.skip(2);
        let fixed = text.replace(".im/", ".img");
        if fixed != "dummy" && !fixed.is_empty() {
            out.push(fixed);
        }
    }
    Ok(out)
}

/// Read a raw string payload, decrypting it with `key`. Used by tooling.
pub fn decode_string_bytes(raw: &[u8], enc: StringEncoding, key: KeyType) -> String {
    let mut buf = raw.to_vec();
    let mut ks = Keystream::new(key);
    ks.apply(&mut buf, 0);
    match enc {
        StringEncoding::Ascii => crate::crypto::decode_ascii_string(&buf),
        StringEncoding::Utf16 => crate::crypto::decode_utf16_string(&buf),
        StringEncoding::Empty => String::new(),
    }
}

/// Placeholder for `MsHeader` re-export so downstream code can name it.
pub type MsHeaderInfo = MsHeader;
/// Placeholder for `MsEntry` re-export so downstream code can name it.
pub type MsEntryInfo = MsEntry;

/// Attempt to detect the base `Data` directory of a MapleStory installation
/// from any archive or sub-file path inside it.
pub fn detect_maple_data_dir(p: &Path) -> Option<PathBuf> {
    for ancestor in p.ancestors() {
        let name = ancestor.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.eq_ignore_ascii_case("data") {
            return Some(ancestor.to_path_buf());
        }
        if ancestor.join("Base.wz").is_file() || ancestor.join("base.wz").is_file() {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_wz_extension_case_insensitively() {
        assert_eq!(strip_wz_ext("Base.wz"), "Base");
        assert_eq!(strip_wz_ext("Base.WZ"), "Base");
        assert_eq!(strip_wz_ext("Foo.img"), "Foo.img");
        assert_eq!(strip_wz_ext("wz"), "wz");
    }

    #[test]
    fn image_dir_name_drops_the_extension() {
        assert_eq!(Structure::image_dir_name("Item/100.img"), "Item/100");
        assert_eq!(Structure::image_dir_name("100.img"), "100");
        assert_eq!(Structure::image_dir_name("noext"), "noext");
    }

    #[test]
    fn full_path_to_file_stops_at_the_wz() {
        let p = std::env::temp_dir().join(format!("wz-fp-{}.bin", std::process::id()));
        std::fs::write(&p, b"x").unwrap();
        let slice = Slice::open(&p).unwrap();

        let mut s = Structure::empty();
        s.root = s.tree.alloc("Base.wz");
        s.tree.get_mut(s.root).file = Some(0);
        let dir = s.tree.add_child(s.root, "Item");
        let img = s.tree.add_child(dir, "100.img");
        let leaf = s.tree.add_child(img, "icon");
        s.files.push(WzFileHandle {
            path: p.clone(),
            kind: FileKind::Wz,
            header: None,
            slice,
            key: KeyType::Bms,
            version: None,
            is_sub_dir: false,
            root: s.root,
            ms: None,
        });

        assert_eq!(s.full_path_to_file(leaf), "Base\\Item\\100.img\\icon");
        assert_eq!(s.full_path_to_file(img), "Base\\Item\\100.img");
    }

    #[test]
    fn lua_images_are_detected() {
        let mk = |n: &str| ImageMeta {
            name: n.into(),
            file: 0,
            offset: 0,
            size: 0,
            checksum: 0,
            ms_entry: None,
            key: KeyType::Bms,
            root: NodeId(0),
            extracted: false,
        };
        assert!(Structure::is_lua_image(&mk("script.lua")));
        assert!(Structure::is_lua_image(&mk("SCRIPT.LUA")));
        assert!(!Structure::is_lua_image(&mk("Item.img")));
    }
}
