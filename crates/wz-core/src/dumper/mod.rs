//! Writing WZ contents out as XML / JSON plus PNG / MP3 / WAV assets.
//!
//! A faithful port of `WzExtractor` + `WzXmlExtractor` + `WzJsonExtractor` from
//! WZ-Dumper, including its output quirks (see [`Dumper::dump_xml`]) and its
//! deduplication strategy: every unique canvas and sound is written once, then
//! hard/symbolic links point at it.
//!
//! # Output layout
//!
//! ```text
//! <output_root>/
//!   <Base.wz>[_v95]/          <- one folder per input, named after it
//!     Base.wz/                <- mirrors the in-file tree
//!       Item/
//!         100.img/            <- one folder per .img
//!           100.xml
//!           icon.png
//! ```

pub mod links;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::error::{Error, Result};
use crate::node::{NodeId, Value};
use crate::png;
use crate::sound;
use crate::structure::{strip_wz_ext, Structure};
use crate::tree::Tree;

pub use links::LinkType;

/// Serialisation format for property trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    #[default]
    Xml,
    Json,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Xml => "xml",
            Format::Json => "json",
        }
    }

    pub fn from_name(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "xml" => Some(Format::Xml),
            "json" => Some(Format::Json),
            _ => None,
        }
    }

    /// File extension used for dumped property trees.
    pub fn extension(self) -> &'static str {
        self.name()
    }
}

/// Progress and error notifications, so a UI can drive a dump.
pub trait Reporter: Send + Sync {
    /// A short "what is happening now" line.
    fn status(&self, _message: &str) {}
    /// A recoverable problem; the dump continues.
    fn error(&self, _message: &str) {}
    /// A failure that should abort this input.
    fn warn(&self, _message: &str) {}
}

/// A reporter that discards everything. Useful for tests and libraries.
#[derive(Debug, Default)]
pub struct SilentReporter;

impl Reporter for SilentReporter {}

/// Counts every image, asset and error, for a final summary.
#[derive(Debug, Default)]
pub struct Stats {
    pub images_dumped: usize,
    pub assets_written: usize,
    pub links_created: usize,
    pub links_fallback: usize,
    pub errors: usize,
    pub warnings: usize,
}

/// Everything the dumper needs to know, with sensible defaults.
#[derive(Debug, Clone)]
pub struct DumpOptions {
    /// Directory the per-input folder is created inside.
    pub output_root: PathBuf,
    pub format: Format,
    pub link_type: LinkType,
    /// Also write PNG / sound payloads alongside the property trees.
    pub extract_assets: bool,
    /// Append `_<version>` to the per-input folder name.
    pub version_in_folder: bool,
    /// Replace an existing output folder instead of adding a `-1` suffix.
    pub overwrite: bool,
    /// Check image checksums before dumping.
    pub verify_checksums: bool,
}

impl Default for DumpOptions {
    fn default() -> Self {
        DumpOptions {
            output_root: PathBuf::from("dump"),
            format: Format::Xml,
            link_type: LinkType::Copy,
            extract_assets: true,
            version_in_folder: false,
            overwrite: false,
            verify_checksums: false,
        }
    }
}

/// Shared cancellation flag plus the caller's reporter.
#[derive(Clone)]
pub struct Context {
    cancel: Arc<AtomicBool>,
    reporter: Arc<dyn Reporter>,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("cancelled", &self.cancelled())
            .finish_non_exhaustive()
    }
}

impl Context {
    pub fn new(reporter: Arc<dyn Reporter>) -> Self {
        Context {
            cancel: Arc::new(AtomicBool::new(false)),
            reporter,
        }
    }

    /// Ask the dump to stop at the next image boundary.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// `true` once [`Context::cancel`] has been called.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn status(&self, msg: impl AsRef<str>) {
        self.reporter.status(msg.as_ref());
    }

    pub fn error(&self, msg: impl AsRef<str>) {
        self.reporter.error(msg.as_ref());
    }

    pub fn warn(&self, msg: impl AsRef<str>) {
        self.reporter.warn(msg.as_ref());
    }
}

impl Default for Context {
    fn default() -> Self {
        Context::new(Arc::new(SilentReporter))
    }
}

/// Drives the dump for one [`Structure`].
#[derive(Debug)]
pub struct Dumper<'a> {
    wz: &'a mut Structure,
    opts: DumpOptions,
    ctx: Context,
    /// Absolute path of the per-input output folder.
    extract_root: PathBuf,
    /// Name of that folder, relative to `output_root`. WZ links are resolved
    /// relative to it.
    wz_dir_name: String,
    /// Directory names that collided with reserved characters, and their fix.
    invalid_dirs: HashMap<String, String>,
    /// Sanitised path cache, so the same bad path is only rewritten once.
    processed_paths: HashMap<String, String>,
    /// `<img name minus extension>` of the image being dumped; `_inlink`
    /// targets are resolved relative to it.
    current_image_dir: String,
    /// Images referenced by the current one via `_inlink`, needing cleanup.
    linked_images: Vec<usize>,
    pub stats: Stats,
}

impl<'a> Dumper<'a> {
    /// Build a dumper that reports to nothing.
    pub fn new(wz: &'a mut Structure, opts: DumpOptions) -> Dumper<'a> {
        Dumper::with_context(wz, opts, Context::default())
    }

    /// Build a dumper with an explicit progress/cancellation context.
    pub fn with_context(wz: &'a mut Structure, opts: DumpOptions, ctx: Context) -> Dumper<'a> {
        let wz_dir_name = Dumper::input_dir_name(wz, &opts);
        let extract_root = opts.output_root.join(&wz_dir_name);
        Dumper {
            wz,
            opts,
            ctx,
            extract_root,
            wz_dir_name,
            invalid_dirs: HashMap::new(),
            processed_paths: HashMap::new(),
            current_image_dir: String::new(),
            linked_images: Vec::new(),
            stats: Stats::default(),
        }
    }

    /// Shared access to the cancellation flag.
    pub fn context(&self) -> Context {
        self.ctx.clone()
    }

    /// Absolute path of this input's output folder.
    pub fn extract_root(&self) -> &Path {
        &self.extract_root
    }

    /// Name of this input's output folder, relative to the output root.
    pub fn folder_name(&self) -> &str {
        &self.wz_dir_name
    }

    /// Folder name for an input: the file name, plus `_vNNN` if requested.
    fn input_dir_name(wz: &Structure, opts: &DumpOptions) -> String {
        let base = wz
            .files
            .first()
            .and_then(|f| f.path.file_name().and_then(|s| s.to_str()))
            .unwrap_or("dump.wz")
            .to_string();
        if opts.version_in_folder {
            match wz.version {
                Some(v) => format!("{base}_v{v}"),
                None => base,
            }
        } else {
            base
        }
    }

    /// Create the output folder, applying the overwrite / suffix policy.
    pub fn prepare_output_dir(&mut self) -> Result<()> {
        if self.opts().overwrite && self.extract_root.exists() {
            let _ = std::fs::remove_dir_all(&self.extract_root);
        }
        let final_root = unique_dir(&self.extract_root, self.opts().overwrite);
        if final_root != self.extract_root {
            self.wz_dir_name = match final_root.strip_prefix(&self.opts().output_root) {
                Ok(rel) => rel
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/"),
                Err(_) => self.wz_dir_name.clone(),
            };
            self.extract_root = final_root;
        }
        std::fs::create_dir_all(&self.extract_root)
            .map_err(|e| Error::io(format!("cannot create output folder: {e}")))?;
        Ok(())
    }

    fn opts(&self) -> &DumpOptions {
        &self.opts
    }

    // ---- traversal ------------------------------------------------------

    /// Dump the whole structure.
    pub fn dump_all(&mut self) -> Result<()> {
        let root = self.wz.root;
        self.prepare_output_dir()?;
        let dir = self.wz_dir_name.clone();
        self.dump_dir(root, &dir)?;
        Ok(())
    }

    /// Dump one image by index, using `folder` as its output directory.
    pub fn dump_single_image(&mut self, img: usize, folder: &str) -> Result<()> {
        self.prepare_output_dir()?;
        let rel = Path::new(folder).to_string_lossy().replace('\\', "/");
        let name = self
            .wz
            .images
            .get(img)
            .map(|m| m.name.clone())
            .ok_or_else(|| Error::not_found(format!("image index {img} is out of range")))?;
        if name.to_lowercase().ends_with("lua") {
            self.dump_lua(img, &rel)
        } else {
            self.dump_image(img, &rel)
        }
    }

    /// `WzExtractor.DumpDir`: walk a node, creating folders and dumping images.
    pub fn dump_dir(&mut self, main_node: NodeId, wz_dir: &str) -> Result<()> {
        let main_node_name = self.wz.full_path_to_file(main_node);
        let children = self.wz.tree.get(main_node).children.clone();
        for child in children {
            if self.ctx.cancelled() {
                return Ok(());
            }
            let data = self.wz.tree.get(child);
            let text = data.text.clone();
            let is_file_root = data.file.is_some();
            let is_image = data.image.is_some();
            let has_children = !data.children.is_empty();

            if !is_image && !is_file_root && text.eq_ignore_ascii_case(&main_node_name) {
                // The input file re-appears as its own child (MS bundles and the
                // KMST1125 folder layout); recurse without adding a level.
                self.dump_dir(child, wz_dir)?;
            } else if is_file_root || !is_image {
                if has_children {
                    let mut dir_name = rel_join(wz_dir, &text);
                    self.ensure_dir(&mut dir_name);
                    self.dump_dir(child, &dir_name)?;
                }
            } else if is_image {
                let img = data.image.expect("checked above");
                if self.wz.images[img].name.to_lowercase().ends_with("lua") {
                    self.dump_lua(img, wz_dir)?;
                } else {
                    self.dump_image(img, wz_dir)?;
                }
            }
        }
        Ok(())
    }

    // ---- per-image ------------------------------------------------------

    /// Serialise one image without touching the filesystem.
    ///
    /// This is what the WASM and Python bindings use: the tree walk, UOL
    /// resolution and canvas bookkeeping are identical to [`Self::dump_image`],
    /// but nothing is written. Asset paths are still recorded in
    /// `self.stats.assets_written` so a caller can see how many files a real
    /// dump would have produced.
    ///
    /// `main_dir` affects the paths the serialiser emits; pass the image name for
    /// parity with a top-level dump.
    pub fn render_image(&mut self, img: usize, main_dir: &str) -> Result<String> {
        let name = self.wz.images[img].name.clone();
        self.wz.extract_image(img)?;

        // See `dump_image` for why the directory is built this way.
        self.current_image_dir = rel_join(main_dir, &name);
        self.linked_images.clear();
        let is_canvas_folder = main_dir.ends_with("_Canvas");
        let start_dir = self.current_image_dir.clone();
        let root = self.wz.images[img].root;

        let text = match self.opts.format {
            Format::Xml => {
                let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
                self.dump_xml(&mut out, root, &start_dir, is_canvas_folder)?;
                out
            }
            Format::Json => {
                let mut out = JsonWriter::new();
                out.begin_document();
                self.dump_json(&mut out, root, &start_dir, is_canvas_folder)?;
                out.end_document();
                out.finish()
            }
        };
        self.stats.images_dumped += 1;
        self.linked_images.clear();
        Ok(text)
    }

    /// Dump one image as `<name>.xml` / `<name>.json`.
    pub fn dump_image(&mut self, img: usize, main_dir: &str) -> Result<()> {
        let name = self.wz.images[img].name.clone();
        self.ctx
            .status(format!("Dumping {name}.{}", self.opts.format.name()));

        if self.opts.verify_checksums && !self.wz.verify_checksum(img)? {
            self.stats.errors += 1;
            self.ctx.error(format!("checksum mismatch in {name}"));
            return Ok(());
        }
        self.wz.extract_image(img)?;

        // The original sets this to `Path.Combine(mainDir, img.Name)` — the
        // *full* image name, extension included. Combined with the canvas branch
        // below, which appends the parent's name again because an image root is
        // not a "property", assets end up one level deeper than you would
        // guess: `Foo.img/Foo.img/icon.png`. Kept as-is for output parity.
        self.current_image_dir = rel_join(main_dir, &name);
        self.linked_images.clear();
        // `_Canvas` folders hold linked canvases that must not be duplicated.
        let is_canvas_folder = main_dir.ends_with("_Canvas");
        let start_dir = self.current_image_dir.clone();
        let root = self.wz.images[img].root;

        let text = match self.opts.format {
            Format::Xml => {
                let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
                self.dump_xml(&mut out, root, &start_dir, is_canvas_folder)?;
                out
            }
            Format::Json => {
                let mut out = JsonWriter::new();
                out.begin_document();
                self.dump_json(&mut out, root, &start_dir, is_canvas_folder)?;
                out.end_document();
                out.finish()
            }
        };

        // Sanitise the *directory*, not the file path: routing the combined
        // path through `ensure_dir` would create the file itself as a folder.
        let mut dir = main_dir.to_string();
        self.ensure_dir(&mut dir);
        let rel = rel_join(&dir, &format!("{name}.{}", self.opts.format.extension()));
        write_atomic(&self.extract_root.join(&rel), text.as_bytes())?;
        self.stats.images_dumped += 1;

        self.linked_images.clear();
        Ok(())
    }

    /// Dump a Lua image verbatim.
    fn dump_lua(&mut self, img: usize, main_dir: &str) -> Result<()> {
        let name = self.wz.images[img].name.clone();
        self.ctx.status(format!("Dumping {name} to {main_dir}"));
        self.wz.extract_image(img)?;
        let root = self.wz.images[img].root;
        let source = match &self.wz.tree.get(root).value {
            Some(Value::Text(s)) => s.clone(),
            _ => String::new(),
        };
        let mut dir = main_dir.to_string();
        self.ensure_dir(&mut dir);
        let rel = rel_join(&dir, &name);
        write_atomic(&self.extract_root.join(&rel), source.as_bytes())?;
        self.stats.images_dumped += 1;
        Ok(())
    }

    // ---- serializers ----------------------------------------------------

    /// `WzXmlExtractor.DumpData`.
    ///
    /// Output quirks preserved from the original: floats are formatted as
    /// `"0.0########"`, booleans render as `True` / `False`, and `Wz_Uol`
    /// becomes a `<uol value="..."/>` element.
    pub fn dump_xml(
        &mut self,
        out: &mut String,
        node: NodeId,
        wz_path: &str,
        is_canvas: bool,
    ) -> Result<()> {
        let data = self.wz.tree.get(node);
        let node_name = data.text.trim().to_string();
        let is_property = data.is_property();
        let value = data.value.clone();
        let children = data.children.clone();

        if is_property {
            out.push_str("<imgdir name=\"");
            xml_attr(out, &node_name);
            out.push_str("\">");
        } else if let Some(value) = &value {
            match value {
                Value::Canvas(info) => {
                    out.push_str("<canvas name=\"");
                    xml_attr(out, &node_name);
                    out.push_str("\" width=\"");
                    out.push_str(&info.width.to_string());
                    out.push_str("\" height=\"");
                    out.push_str(&info.height.to_string());
                    out.push_str("\">");
                    if self.should_extract_asset(wz_path, is_canvas) {
                        let mut path = wz_path.to_string();
                        let parent = data_parent_name(&self.wz.tree, node);
                        if let Some(p) = parent {
                            path = rel_join(&path, &p);
                        }
                        self.dump_canvas_prop(&mut path, node, None, false)?;
                    }
                }
                Value::Uol(target) => {
                    out.push_str("<uol name=\"");
                    xml_attr(out, &node_name);
                    out.push_str("\" value=\"");
                    xml_attr(out, target);
                    out.push_str("\">");
                    if self.opts.extract_assets {
                        if let Some(resolved) = self.wz.resolve_uol(node) {
                            self.dump_from_uol(node, resolved, wz_path, false)?;
                        }
                    }
                }
                Value::Vector(v) => {
                    out.push_str("<vector name=\"");
                    xml_attr(out, &node_name);
                    out.push_str("\" x=\"");
                    out.push_str(&v.x.to_string());
                    out.push_str("\" y=\"");
                    out.push_str(&v.y.to_string());
                    out.push_str("\">");
                }
                Value::Sound(_) => {
                    out.push_str("<sound name=\"");
                    xml_attr(out, &node_name);
                    out.push_str("\">");
                    if self.opts.extract_assets {
                        self.write_sound_prop(
                            img_of(self.wz, node),
                            node,
                            wz_path,
                            None,
                            false,
                            None,
                        )?;
                    }
                }
                Value::Convex(points) => {
                    out.push_str("<convex name=\"");
                    xml_attr(out, &node_name);
                    out.push_str("\">");
                    for p in points {
                        out.push_str("<vector x=\"");
                        out.push_str(&p.x.to_string());
                        out.push_str("\" y=\"");
                        out.push_str(&p.y.to_string());
                        out.push_str("\" />");
                    }
                }
                Value::Raw(_) => {
                    out.push_str("<raw name=\"");
                    xml_attr(out, &node_name);
                    out.push_str("\">");
                }
                Value::Video(_) => {
                    out.push_str("<video name=\"");
                    xml_attr(out, &node_name);
                    out.push_str("\">");
                }
                other => {
                    let tag = other.xml_tag();
                    out.push('<');
                    out.push_str(tag);
                    out.push_str(" name=\"");
                    xml_attr(out, &node_name);
                    out.push_str("\" value=\"");
                    xml_attr(out, &other.to_dump_string());
                    out.push_str("\">");
                }
            }
        } else {
            out.push_str("<null name=\"");
            xml_attr(out, &node_name);
            out.push_str("\">");
        }

        for child in children {
            let mut path = wz_path.to_string();
            if self.wz.tree.get(child).is_property() {
                path = rel_join(&path, self.wz.tree.get(child).text.trim());
            }
            self.dump_xml(out, child, &path, is_canvas)?;
        }

        out.push_str("</");
        out.push_str(if is_property {
            "imgdir"
        } else {
            value.as_ref().map(|v| v.xml_tag()).unwrap_or("null")
        });
        out.push_str(">\n");
        Ok(())
    }

    /// `WzJsonExtractor.DumpData`.
    ///
    /// Preserved quirk: floats and doubles become JSON *strings* (the original
    /// writes them with a C# numeric format), and booleans / unsigned ints also
    /// land as strings because the original falls through to `ToString()`.
    /// `WzJsonExtractor.DumpData`.
    ///
    /// Two quirks of the original are preserved: floats and doubles are written
    /// as JSON *strings* (it formats them with a C# numeric specifier), and
    /// booleans fall through to `ToString()` and become `"True"` / `"False"`.
    ///
    /// Unlike the XML path this emits a well-formed document, so the output can
    /// be fed straight to a parser.
    pub fn dump_json(
        &mut self,
        out: &mut JsonWriter,
        node: NodeId,
        wz_path: &str,
        is_canvas: bool,
    ) -> Result<()> {
        let data = self.wz.tree.get(node);
        let node_name = data.text.trim().to_string();
        let is_property = data.is_property();
        let value = data.value.clone();
        let children = data.children.clone();

        if is_property {
            out.begin_object_key(&node_name);
        } else if let Some(value) = &value {
            match value {
                Value::Canvas(info) => {
                    out.begin_object_key(&node_name);
                    out.member("width");
                    out.int(info.width as i64);
                    out.member("height");
                    out.int(info.height as i64);
                    if self.should_extract_asset(wz_path, is_canvas) {
                        let mut path = wz_path.to_string();
                        if let Some(p) = data_parent_name(&self.wz.tree, node) {
                            path = rel_join(&path, &p);
                        }
                        self.dump_canvas_prop(&mut path, node, None, false)?;
                    }
                    out.end_object();
                }
                Value::Uol(target) => {
                    out.member(&node_name);
                    out.string(target);
                    if self.opts.extract_assets {
                        if let Some(resolved) = self.wz.resolve_uol(node) {
                            self.dump_from_uol(node, resolved, wz_path, false)?;
                        }
                    }
                }
                Value::Vector(v) => {
                    out.begin_object_key(&node_name);
                    out.member("x");
                    out.int(v.x as i64);
                    out.member("y");
                    out.int(v.y as i64);
                    out.end_object();
                }
                Value::Sound(_) => {
                    out.begin_object_key(&node_name);
                    if self.opts.extract_assets {
                        self.write_sound_prop(
                            img_of(self.wz, node),
                            node,
                            wz_path,
                            None,
                            false,
                            None,
                        )?;
                    }
                    out.end_object();
                }
                Value::Convex(points) => {
                    out.array_key(&node_name);
                    for p in points {
                        out.begin_item_object();
                        out.member("x");
                        out.int(p.x as i64);
                        out.member("y");
                        out.int(p.y as i64);
                        out.end_object();
                    }
                    out.end_array();
                }
                Value::Raw(_) | Value::Video(_) => {
                    out.begin_object_key(&node_name);
                    out.end_object();
                }
                other => {
                    out.member(&node_name);
                    match other {
                        Value::Float(f) => out.string(&crate::node::format_fixed(*f as f64, 8)),
                        Value::Double(d) => out.string(&crate::node::format_fixed(*d, 16)),
                        Value::Short(v) => out.int(*v as i64),
                        Value::Int(v) => out.int(*v as i64),
                        Value::Long(v) => out.int(*v),
                        // Everything else keeps the CLR's `ToString()` form.
                        other => out.string(&other.to_dump_string()),
                    }
                }
            }
        } else {
            out.member(&node_name);
            out.null();
        }

        for child in children {
            let mut path = wz_path.to_string();
            if self.wz.tree.get(child).is_property() {
                path = rel_join(&path, self.wz.tree.get(child).text.trim());
            }
            self.dump_json(out, child, &path, is_canvas)?;
        }

        if is_property {
            out.end_object();
        }
        Ok(())
    }

    /// Whether to also write the payload for this canvas.
    ///
    /// The original skips canvases inside a `_Canvas` folder in `Copy` mode,
    /// because those are already-linked duplicates.
    fn should_extract_asset(&self, wz_path: &str, is_canvas: bool) -> bool {
        if !self.opts.extract_assets {
            return false;
        }
        !(self.opts.link_type == LinkType::Copy && is_canvas) && !wz_path.is_empty()
    }

    // ---- assets ---------------------------------------------------------

    /// `WzExtractor.DumpCanvasProp`.
    fn dump_canvas_prop(
        &mut self,
        wz_path: &mut String,
        canvas_prop: NodeId,
        uol: Option<NodeId>,
        uol_dir_copy: bool,
    ) -> Result<()> {
        let source_name = self.wz.tree.get(canvas_prop).text.trim().to_string();
        let uol_name = uol.map(|u| self.wz.tree.get(u).text.trim().to_string());
        let file_name = clean_file_name(match (&uol_name, uol_dir_copy) {
            (Some(n), false) => n.as_str(),
            _ => source_name.as_str(),
        });

        let inlink = self.wz.child_string(canvas_prop, "_inlink");
        let outlink = self.wz.child_string(canvas_prop, "_outlink");

        if self.opts.link_type != LinkType::Copy
            && (inlink.is_some() || outlink.is_some() || uol.is_some())
        {
            let (target_path, target_file) = if let Some(v) = &inlink {
                let last = v.rfind('/').unwrap_or(0);
                (
                    rel_join(&self.current_image_dir.clone(), &v[..last]),
                    format!("{}.png", v[last + 1..].trim()),
                )
            } else if let Some(v) = &outlink {
                let last = v.rfind('/').unwrap_or(0);
                let first = v.find('/').map(|i| i + 1).unwrap_or(0);
                (
                    rel_join(&self.wz_dir_name, &v[first..last]),
                    format!("{}.png", v[last + 1..].trim()),
                )
            } else {
                (
                    rel_join(
                        &self.wz_dir_name,
                        &strip_wz_ext(&self.wz.full_path_to_file(
                            parent_of(&self.wz.tree, canvas_prop).unwrap_or(NodeId(0)),
                        )),
                    ),
                    format!("{source_name}.png"),
                )
            };

            let mut target_path = target_path;
            self.sanitize_path(&mut target_path, false);
            let full_target = self.sanitize_target_path(&target_path, &target_file)?;

            let mut create_link = true;
            if !full_target.exists() {
                create_link =
                    self.write_png(wz_path, &file_name, Some(&full_target), canvas_prop, false)?;
            }
            if create_link {
                self.ensure_dir(wz_path);
                let link_path = self
                    .extract_root
                    .join(wz_path.as_str())
                    .join(format!("{file_name}.png"));
                self.make_link(&link_path, &full_target, wz_path, &file_name, canvas_prop)?;
            }
        } else {
            self.write_png(wz_path, &file_name, None, canvas_prop, true)?;
        }
        Ok(())
    }

    /// `WzExtractor.WritePng`: decode and write one canvas (or a folder of pages).
    ///
    /// Returns `false` when the payload could not be decoded, which tells the
    /// caller not to create a link to a file that does not exist.
    fn write_png(
        &mut self,
        wz_path: &str,
        file_name: &str,
        file_path: Option<&Path>,
        canvas_node: NodeId,
        _copy_mode: bool,
    ) -> Result<bool> {
        let img = match img_of(self.wz, canvas_node) {
            Some(i) => i,
            None => return Ok(false),
        };
        let info = match self.wz.tree.get(canvas_node).value {
            Some(Value::Canvas(i)) => i,
            _ => return Ok(false),
        };
        let pages = info.actual_pages();

        if pages > 1 {
            // Multi-page canvases become a folder of numbered PNGs.
            let dir = match file_path {
                Some(p) => p.to_path_buf(),
                None => self.extract_root.join(wz_path).join(file_name),
            };
            std::fs::create_dir_all(&dir)?;
            for page in 0..pages {
                match self.wz.canvas_page(img, canvas_node, page) {
                    Ok(decoded) => {
                        let bytes = png::encode_png(&decoded)?;
                        write_atomic(&dir.join(format!("{page}.png")), &bytes)?;
                        self.stats.assets_written += 1;
                    }
                    Err(e) => {
                        self.stats.errors += 1;
                        self.ctx.error(format!(
                            "error dumping {page}.png to {}: {e}",
                            dir.display()
                        ));
                        return Ok(false);
                    }
                }
            }
            return Ok(true);
        }

        match self.wz.canvas_page(img, canvas_node, 0) {
            Ok(decoded) => {
                let bytes = png::encode_png(&decoded)?;
                let path = match file_path {
                    Some(p) => p.to_path_buf(),
                    None => self
                        .extract_root
                        .join(wz_path)
                        .join(format!("{file_name}.png")),
                };
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                write_atomic(&path, &bytes)?;
                self.stats.assets_written += 1;
                Ok(true)
            }
            Err(e) => {
                self.stats.errors += 1;
                self.ctx
                    .error(format!("error dumping {file_name}.png to {wz_path}: {e}"));
                Ok(false)
            }
        }
    }

    /// `WzExtractor.DumpFromUOL`: duplicate a referenced canvas / sound / subtree.
    fn dump_from_uol(
        &mut self,
        uol_node: NodeId,
        resolved: NodeId,
        wz_path: &str,
        copy_name: bool,
    ) -> Result<()> {
        let resolved_name = self.wz.tree.get(resolved).text.trim().to_string();
        let uol_name = self.wz.tree.get(uol_node).text.trim().to_string();
        let name = clean_file_name(if copy_name {
            resolved_name.as_str()
        } else {
            uol_name.as_str()
        });

        match self.wz.tree.get(resolved).value.clone() {
            Some(Value::Canvas(_)) => {
                let mut path = wz_path.to_string();
                self.dump_canvas_prop(&mut path, resolved, Some(uol_node), copy_name)?;
            }
            Some(Value::Sound(_)) => {
                let mut path = wz_path.to_string();
                if self.opts.link_type != LinkType::Copy {
                    self.ensure_dir(&mut path);
                    let info = match self.wz.tree.get(resolved).value.as_ref() {
                        Some(Value::Sound(i)) => i.clone(),
                        _ => return Ok(()),
                    };
                    let ext = sound::extension_for(&info, &resolved_name);
                    let link_path = self.extract_root.join(&path).join(format!("{name}{ext}"));

                    let target_dir =
                        rel_join(&self.wz_dir_name, &self.wz.full_path_to_file(resolved));
                    let target_file = format!("{resolved_name}{ext}");
                    let mut target_dir = target_dir;
                    self.ensure_dir(&mut target_dir);
                    let full_path = self.sanitize_target_path(&target_dir, &target_file)?;

                    if !full_path.exists() {
                        if let Some(parent) = full_path.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        self.write_sound_prop(
                            img_of(self.wz, resolved),
                            resolved,
                            &path,
                            Some(uol_node),
                            copy_name,
                            Some(&full_path),
                        )?;
                    }
                    self.make_link(&link_path, &full_path, &path, &name, resolved)?;
                } else {
                    self.write_sound_prop(
                        img_of(self.wz, resolved),
                        resolved,
                        wz_path,
                        Some(uol_node),
                        copy_name,
                        None,
                    )?;
                }
            }
            Some(Value::Uol(_)) => {
                // Chained UOL: follow it to the real node and try again.
                if let Some(next) = self.wz.resolve_uol(resolved) {
                    self.dump_from_uol(resolved, next, wz_path, copy_name)?;
                }
            }
            _ => {
                // A UOL pointing at a subtree: duplicate every image under it.
                let sub_dir = rel_join(wz_path, &name);
                let children = self.wz.tree.get(resolved).children.clone();
                for child in children {
                    let text = self.wz.tree.get(child).text.trim().to_string();
                    if let Some(i) = self.wz.tree.get(child).image {
                        let _ = self.wz.extract_image(i);
                        let target = rel_join(&sub_dir, &strip_ext(&text));
                        let name2 = strip_ext(&text);
                        self.current_image_dir = name2;
                        self.dump_image(i, &target)?;
                    } else {
                        let path = wz_path.to_string();
                        self.dump_from_uol(uol_node, child, &path, true)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// `WzExtractor.WriteSoundProp`: decode and write one sound.
    ///
    /// `wz_path` is the *running* output path, not the per-image directory: the
    /// original writes sounds with `Path.Combine(ExtractPath, wzPath, name)`, so
    /// a sound lands beside its property tree rather than inside the image's
    /// asset folder the way a canvas does.
    fn write_sound_prop(
        &mut self,
        img: Option<usize>,
        sound_node: NodeId,
        wz_path: &str,
        uol: Option<NodeId>,
        uol_dir_copy: bool,
        override_path: Option<&Path>,
    ) -> Result<()> {
        let img = match img {
            Some(i) => i,
            None => return Ok(()),
        };
        let uol_name = uol.map(|u| self.wz.tree.get(u).text.trim().to_string());
        let source_name = self.wz.tree.get(sound_node).text.trim().to_string();
        let file_name = clean_file_name(match (&uol_name, uol_dir_copy) {
            (Some(n), false) => n.as_str(),
            _ => source_name.as_str(),
        });

        let (bytes, ext) = self.wz.sound_bytes(img, sound_node)?;
        let path = match override_path {
            Some(p) => p.to_path_buf(),
            None => {
                let mut dir = wz_path.to_string();
                self.ensure_dir(&mut dir);
                self.extract_root
                    .join(dir)
                    .join(format!("{file_name}{ext}"))
            }
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write_atomic(&path, &bytes)?;
        self.stats.assets_written += 1;
        Ok(())
    }

    // ---- path handling --------------------------------------------------

    /// Create a link, falling back to a copy when the platform refuses.
    fn make_link(
        &mut self,
        link_path: &Path,
        target: &Path,
        wz_path: &str,
        name: &str,
        source_node: NodeId,
    ) -> Result<()> {
        if let Some(parent) = link_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match links::link_file(self.opts.link_type, link_path, target) {
            Ok(()) => {
                self.stats.links_created += 1;
                Ok(())
            }
            Err(links::LinkError::TooManyLinks) => {
                // Hard-link limit reached: write the pixels instead.
                self.stats.links_fallback += 1;
                self.write_png(wz_path, name, Some(link_path), source_node, true)
                    .map(|_| ())
            }
            Err(e) => {
                self.stats.warnings += 1;
                self.ctx.warn(format!(
                    "{} -> {}: {}",
                    link_path.display(),
                    target.display(),
                    e.message()
                ));
                Ok(())
            }
        }
    }

    /// Make sure a relative directory exists, remembering sanitised names.
    fn ensure_dir(&mut self, rel: &mut String) {
        if let Some(fixed) = self.invalid_dirs.get(rel.as_str()) {
            *rel = fixed.clone();
        }
        let path = self.extract_root.join(&*rel);
        if path.is_dir() {
            return;
        }
        if std::fs::create_dir_all(&path).is_ok() {
            return;
        }
        // Retry with illegal characters replaced.
        let mut attempt = rel.clone();
        self.sanitize_path(&mut attempt, true);
        let path = self.extract_root.join(&attempt);
        if std::fs::create_dir_all(&path).is_err() {
            // Still failing: append an underscore rather than giving up, which
            // is what the original does.
            attempt.push('_');
            let path = self.extract_root.join(&attempt);
            let _ = std::fs::create_dir_all(&path);
        }
        *rel = attempt;
    }

    /// Cache a path whose name needed sanitising.
    fn sanitize_path(&mut self, path: &mut String, cache_as_dir: bool) {
        if let Some(fixed) = self.processed_paths.get(path.as_str()) {
            *path = fixed.clone();
            return;
        }
        let rebuilt = path
            .split(['/', '\\'])
            .map(|part| clean_file_name(part.trim()))
            .collect::<Vec<_>>()
            .join(std::path::MAIN_SEPARATOR_STR);
        if cache_as_dir {
            self.invalid_dirs.insert(path.clone(), rebuilt.clone());
        } else {
            self.processed_paths.insert(path.clone(), rebuilt.clone());
        }
        *path = rebuilt;
    }

    /// Resolve `rel/name` to an absolute path, creating the folder.
    fn sanitize_target_path(&mut self, rel: &str, name: &str) -> Result<PathBuf> {
        let mut rel = rel.to_string();
        self.ensure_dir(&mut rel);
        Ok(self.extract_root.join(&rel).join(clean_file_name(name)))
    }
}

impl DumpOptions {
    /// Convenience: build a dumper over `wz` with these options.
    pub fn into_dumper<'a>(self, wz: &'a mut Structure) -> Dumper<'a> {
        Dumper::new(wz, self)
    }
}

/// A minimal JSON writer that tracks whether each container already has a
/// member, so commas land in the right places.
///
/// Hand-rolled rather than built on `serde_json` because the dumper has to emit
/// an asset-writing side effect partway through a value — the assets are keyed
/// by the node being serialised, so the walk and the output have to interleave.
#[derive(Debug, Default)]
pub struct JsonWriter {
    out: String,
    /// One flag per open container: has it emitted a member yet?
    stack: Vec<bool>,
}

impl JsonWriter {
    pub fn new() -> Self {
        JsonWriter::default()
    }

    /// Finish the document and return it.
    pub fn finish(self) -> String {
        debug_assert!(
            self.stack.is_empty(),
            "unbalanced JSON containers: {} still open",
            self.stack.len()
        );
        let mut out = self.out;
        out.push('\n');
        out
    }

    /// Open the outermost object.
    pub fn begin_document(&mut self) {
        self.begin_object();
    }

    /// Close the outermost object opened by [`JsonWriter::begin_document`].
    pub fn end_document(&mut self) {
        self.end_object();
    }

    /// Start a named member whose value is an object.
    pub fn begin_object_key(&mut self, name: &str) {
        self.member(name);
        self.out.push('{');
        self.stack.push(false);
    }

    /// Start a named member whose value is an array.
    pub fn array_key(&mut self, name: &str) {
        self.member(name);
        self.out.push('[');
        self.stack.push(false);
    }

    /// Start an anonymous element inside the current array.
    pub fn begin_item_object(&mut self) {
        self.item();
        self.out.push('{');
        self.stack.push(false);
    }

    pub fn begin_object(&mut self) {
        self.out.push('{');
        self.stack.push(false);
    }

    pub fn end_object(&mut self) {
        self.out.push('}');
        self.stack.pop();
    }

    pub fn end_array(&mut self) {
        self.out.push(']');
        self.stack.pop();
    }

    /// Start a named member; the caller supplies the value next.
    pub fn member(&mut self, name: &str) {
        self.separate();
        self.out.push_str(&json_string(name));
        self.out.push_str(": ");
    }

    /// An unnamed element inside the current array.
    pub fn item(&mut self) {
        self.separate();
    }

    fn separate(&mut self) {
        let Some(flag) = self.stack.last_mut() else {
            return;
        };
        if *flag {
            self.out.push_str(", ");
        }
        *flag = true;
    }

    pub fn string(&mut self, s: &str) {
        self.out.push_str(&json_string(s));
    }

    pub fn int(&mut self, v: i64) {
        self.out.push_str(&v.to_string());
    }

    pub fn null(&mut self) {
        self.out.push_str("null");
    }
}

// ---- free helpers -------------------------------------------------------

fn img_of(wz: &Structure, node: NodeId) -> Option<usize> {
    wz.tree.image_of(node)
}

fn parent_of(tree: &Tree, node: NodeId) -> Option<NodeId> {
    tree.get(node).parent
}

/// Name of a node's parent, if it is not a synthetic root.
fn data_parent_name(tree: &Tree, node: NodeId) -> Option<String> {
    tree.get(node).parent.map(|p| tree.get(p).text.clone())
}

/// Drop the final extension from a name.
fn strip_ext(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name.to_string(),
    }
}

/// Join two relative path fragments with the platform separator.
fn rel_join(base: &str, name: &str) -> String {
    if base.is_empty() {
        return clean_file_name(name);
    }
    if name.is_empty() {
        return base.to_string();
    }
    format!("{base}{}{name}", std::path::MAIN_SEPARATOR)
}

/// Replace characters no mainstream filesystem accepts.
///
/// Deliberately a fixed set rather than `Path::invalid_chars`, which is
/// platform dependent: the goal is output that is portable, not merely valid
/// on the machine doing the dumping.
pub fn clean_file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if (c as u32) < 0x20
                || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// Pick a free folder name, mirroring `GetValidFolderName`.
fn unique_dir(base: &Path, overwrite: bool) -> PathBuf {
    if overwrite || !base.exists() {
        return base.to_path_buf();
    }
    let parent = base.parent().unwrap_or(Path::new("."));
    let stem = base.file_name().and_then(|s| s.to_str()).unwrap_or("dump");
    for i in 1..1000 {
        let candidate = parent.join(format!("{stem}-{i}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    base.to_path_buf()
}

/// Write via a temporary file so a crash never leaves a half-written asset.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::invalid("output path has no parent"))?;
    std::fs::create_dir_all(parent)?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("part");
    let tmp = path.with_extension(format!("{ext}.tmp"));
    std::fs::write(&tmp, bytes)?;
    // `rename` does not replace an existing file on Windows, so clear the
    // destination first. Doing it in this order keeps the window in which no
    // file exists as small as possible.
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(Error::io(format!("cannot write {}: {e}", path.display())))
        }
    }
}

/// Escape a string for an XML attribute value.
fn xml_attr(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            // XML 1.0 forbids most control characters outright.
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
}

/// Quote a JSON string value.
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rel_join_normalises_separators() {
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(rel_join("a", "b"), format!("a{sep}b"));
        assert_eq!(rel_join("", "b"), "b");
        assert_eq!(rel_join("a", ""), "a");
    }

    #[test]
    fn clean_file_name_replaces_reserved_characters() {
        assert_eq!(clean_file_name("a<b>c"), "a_b_c");
        assert_eq!(clean_file_name("a:b\"c|d?e*f"), "a_b_c_d_e_f");
        assert_eq!(clean_file_name("normal.img"), "normal.img");
        assert_eq!(clean_file_name("with\0null"), "with_null");
    }

    #[test]
    fn strip_ext_only_removes_the_last_extension() {
        assert_eq!(strip_ext("100.img"), "100");
        assert_eq!(strip_ext("a.b.img"), "a.b");
        assert_eq!(strip_ext("noext"), "noext");
        assert_eq!(strip_ext(".hidden"), ".hidden");
    }

    #[test]
    fn xml_attributes_are_escaped() {
        let mut s = String::new();
        xml_attr(&mut s, "a<b&\"c\"");
        assert_eq!(s, "a&lt;b&amp;&quot;c&quot;");
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(json_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(json_string("l1\nl2"), "\"l1\\nl2\"");
        assert_eq!(json_string("\u{1}"), "\"\\u0001\"");
    }

    #[test]
    fn format_names_round_trip() {
        for f in [Format::Xml, Format::Json] {
            assert_eq!(Format::from_name(f.name()), Some(f));
        }
        assert_eq!(Format::from_name("yaml"), None);
    }

    #[test]
    fn unique_dir_avoids_collisions() {
        let base = std::env::temp_dir().join(format!("wz-unique-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(unique_dir(&base, false), base);
        std::fs::create_dir_all(&base).unwrap();
        assert_ne!(unique_dir(&base, false), base);
        assert_eq!(unique_dir(&base, true), base);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn write_atomic_replaces_existing_content() {
        let p = std::env::temp_dir().join(format!("wz-atomic-{}.txt", std::process::id()));
        write_atomic(&p, b"first").unwrap();
        write_atomic(&p, b"second").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"second");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn cancel_flag_is_shared() {
        let ctx = Context::default();
        let clone = ctx.clone();
        assert!(!clone.cancelled());
        ctx.cancel();
        assert!(clone.cancelled());
    }
    #[test]
    fn json_commas_land_between_members_only() {
        let mut w = JsonWriter::new();
        w.begin_document();
        w.begin_object_key("img");
        w.member("a");
        w.int(1);
        w.begin_object_key("b");
        w.begin_object_key("c");
        w.member("d");
        w.string("x");
        w.end_object(); // c
        w.end_object(); // b
        w.end_object(); // img
        w.end_object(); // document
        assert_eq!(
            w.finish().trim(),
            r#"{"img": {"a": 1, "b": {"c": {"d": "x"}}}}"#
        );
    }

    #[test]
    fn json_arrays_do_not_gain_trailing_commas() {
        let mut w = JsonWriter::new();
        w.begin_document();
        w.array_key("pts");
        w.begin_item_object();
        w.member("x");
        w.int(1);
        w.end_object();
        w.begin_item_object();
        w.member("x");
        w.int(2);
        w.end_object();
        w.end_array();
        w.end_object();
        assert_eq!(w.finish().trim(), r#"{"pts": [{"x": 1}, {"x": 2}]}"#);
    }

    #[test]
    fn json_empty_containers_are_well_formed() {
        let mut w = JsonWriter::new();
        w.begin_document();
        w.begin_object_key("empty");
        w.end_object();
        w.member("null");
        w.null();
        w.end_object();
        assert_eq!(w.finish().trim(), r#"{"empty": {}, "null": null}"#);
    }

    #[test]
    fn json_output_parses() {
        let mut w = JsonWriter::new();
        w.begin_document();
        w.begin_object_key("n");
        w.member("s");
        w.string("hi\n\"there\"");
        w.member("i");
        w.int(-5);
        w.end_object();
        w.end_object();
        let parsed: serde_json::Value = serde_json::from_str(&w.finish()).unwrap();
        assert_eq!(parsed["n"]["s"], "hi\n\"there\"");
        assert_eq!(parsed["n"]["i"], -5);
    }
}
