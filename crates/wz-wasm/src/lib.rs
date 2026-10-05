//! WebAssembly and Node.js bindings for [`wz_core`].
//!
//! A browser has no filesystem, so nothing here writes to disk. Every call
//! takes bytes or returns bytes:
//!
//! - [`WzArchive::from_bytes`] parses an uploaded `File`.
//! - [`WzArchive::image_xml`] / [`WzArchive::image_json`] serialise one image to
//!   a string, byte-for-byte identical to what the native dumper writes.
//! - [`WzArchive::canvas_png`] and [`WzArchive::sound_bytes`] return a single
//!   asset's payload.
//! - [`WzArchive::flatten_image`] walks the node tree into plain records, for
//!   building a viewer.
//!
//! Everything is synchronous and blocks the calling thread, so a large archive
//! should be parsed inside a worker.

use std::path::PathBuf;

use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

use wz_core::dumper::{DumpOptions, Dumper, Format, LinkType};
use wz_core::tree::Tree;
use wz_core::{NodeId, Structure, Value};

fn to_js_err(e: wz_core::Error) -> JsValue {
    JsValue::from(js_sys::Error::new(&e.to_string()))
}

/// Build a plain JS object from key/value pairs.
fn obj(pairs: &[(&str, JsValue)]) -> Object {
    let o = Object::new();
    for (k, v) in pairs {
        let _ = Reflect::set(&o, &JsValue::from_str(k), v);
    }
    o
}

/// Options shared by the serialising and listing calls.
#[wasm_bindgen]
#[derive(Default, Clone)]
pub struct Options {
    /// Verify image checksums before serialising.
    ///
    /// Catches corruption at the cost of a second pass over the image.
    pub verify_checksums: bool,
    /// Prefix emitted asset paths with a `v###` folder, as the native dumper
    /// does when the client version is known.
    pub version_in_folder: bool,
}

impl Options {
    /// Asset extraction is always off: a browser caller asks for the bytes it
    /// wants explicitly, so the serialiser must not try to write files.
    fn to_core(&self, format: Format) -> DumpOptions {
        DumpOptions {
            output_root: PathBuf::new(),
            format,
            // Links are a filesystem concept; callers receive bytes, not links.
            link_type: LinkType::Copy,
            extract_assets: false,
            version_in_folder: self.version_in_folder,
            overwrite: false,
            verify_checksums: self.verify_checksums,
        }
    }
}

/// A parsed WZ archive.
///
/// The input bytes are copied into linear memory on construction, so the
/// caller's `ArrayBuffer` can be released immediately.
#[wasm_bindgen]
pub struct WzArchive {
    inner: std::sync::Mutex<Structure>,
}

#[wasm_bindgen]
impl WzArchive {
    /// Parse an archive from bytes.
    ///
    /// The container type (`PKG1`, randomised `PKG2`, standalone `.img`, MS
    /// bundle) is sniffed from the content, since an upload has no file name to
    /// dispatch on.
    #[wasm_bindgen(js_name = "fromBytes")]
    pub fn from_bytes(data: &[u8], name: &str) -> Result<WzArchive, JsValue> {
        let wz = Structure::from_bytes(data.to_vec(), name).map_err(to_js_err)?;
        Ok(WzArchive { inner: std::sync::Mutex::new(wz) })
    }

    /// Detected client version, or `undefined`.
    #[wasm_bindgen(getter)]
    pub fn version(&self) -> Option<u32> {
        self.inner.lock().unwrap().version
    }

    /// Keystream name: `"None"`, `"BMS"`, `"KMS"` or `"GMS"`.
    #[wasm_bindgen(getter)]
    pub fn encryption(&self) -> String {
        self.inner.lock().unwrap().encryption.clone()
    }

    /// Number of images in the archive.
    #[wasm_bindgen(getter, js_name = "imageCount")]
    pub fn image_count(&self) -> usize {
        self.inner.lock().unwrap().image_count
    }

    /// Header label, e.g. `"PKG1 (v95)"`.
    #[wasm_bindgen(getter, js_name = "headerLabel")]
    pub fn header_label(&self) -> Option<String> {
        self.inner.lock().unwrap().files.first().and_then(|f| f.header.as_ref()).map(|h| h.label())
    }

    /// Image names, in archive order.
    #[wasm_bindgen(js_name = "imageNames")]
    pub fn image_names(&self) -> Array {
        let wz = self.inner.lock().unwrap();
        Array::from_iter(wz.images().map(|(_, m)| JsValue::from_str(&m.name)))
    }

    /// Flatten one image's node tree into `{path, type, value, children}` records.
    ///
    /// Paths are `/`-separated and relative to the image root. Children are in
    /// declaration order, matching the XML output.
    #[wasm_bindgen(js_name = "flattenImage")]
    pub fn flatten_image(&self, image_index: usize) -> Result<Array, JsValue> {
        let mut wz = self.inner.lock().unwrap();
        wz.extract_image(image_index).map_err(to_js_err)?;
        let root = wz.images[image_index].root;
        // The lock is held while walking: `Tree` is not `Clone`, and a snapshot
        // would cost more than the walk itself.
        Ok(flatten(&wz.tree, root, ""))
    }

    /// Serialise one image to XML, matching the native dumper exactly.
    #[wasm_bindgen(js_name = "imageXml")]
    pub fn image_xml(&self, image_index: usize, options: Option<Options>) -> Result<String, JsValue> {
        self.render(image_index, Format::Xml, options)
    }

    /// Serialise one image to JSON, matching the native dumper exactly.
    #[wasm_bindgen(js_name = "imageJson")]
    pub fn image_json(&self, image_index: usize, options: Option<Options>) -> Result<String, JsValue> {
        self.render(image_index, Format::Json, options)
    }

    /// Decode one canvas and return PNG bytes.
    ///
    /// `node_path` is relative to the image root: `"icon"` or `"nested/deep"`.
    /// `page` selects a frame of an animated canvas.
    #[wasm_bindgen(js_name = "canvasPng")]
    pub fn canvas_png(&self, image_index: usize, node_path: &str, page: u32) -> Result<Uint8Array, JsValue> {
        let mut wz = self.inner.lock().unwrap();
        let node = locate(&mut wz, image_index, node_path)?;
        let decoded = wz.canvas_page(image_index, node, page).map_err(to_js_err)?;
        let png = wz_core::png::encode_png(&decoded).map_err(to_js_err)?;
        Ok(Uint8Array::from(png.as_slice()))
    }

    /// Extract one sound: `[payload, extension]`.
    ///
    /// The extension is the one the native dumper would name the file with, e.g.
    /// `"mp3"`.
    #[wasm_bindgen(js_name = "soundBytes")]
    pub fn sound_bytes(&self, image_index: usize, node_path: &str) -> Result<Array, JsValue> {
        let mut wz = self.inner.lock().unwrap();
        let node = locate(&mut wz, image_index, node_path)?;
        let (bytes, ext) = wz.sound_bytes(image_index, node).map_err(to_js_err)?;
        let out = Array::new();
        out.push(&Uint8Array::from(bytes.as_slice()));
        out.push(&JsValue::from_str(ext));
        Ok(out)
    }
}

impl WzArchive {
    fn render(&self, image_index: usize, format: Format, options: Option<Options>) -> Result<String, JsValue> {
        let opts = options.unwrap_or_default();
        // No progress reporting: the caller is blocked for the duration, and a
        // JS callback could not be delivered mid-call anyway.
        let mut wz = self.inner.lock().unwrap();
        let mut d = Dumper::new(&mut wz, opts.to_core(format));
        d.render_image(image_index, "Dump").map_err(to_js_err)
    }
}

/// Resolve a `/`-separated path inside one image, loading it if needed.
fn locate(wz: &mut Structure, image_index: usize, node_path: &str) -> Result<NodeId, JsValue> {
    wz.extract_image(image_index).map_err(to_js_err)?;
    let root = wz.images[image_index].root;
    wz.find_path(root, node_path)
        .ok_or_else(|| JsValue::from(js_sys::Error::new(&format!("no node at '{node_path}'"))))
}

/// Walk a subtree into flat `{path, type, value}` records.
///
/// A stack keeps this iterative: a deeply nested WZ image can otherwise blow the
/// JS stack during recursion.
fn flatten(tree: &Tree, root: NodeId, base: &str) -> Array {
    let out = Array::new();
    let mut stack = vec![(root, base.to_string())];
    while let Some((node, parent)) = stack.pop() {
        let name = tree.get(node).text.clone();
        let path = if parent.is_empty() { name } else { format!("{parent}/{name}") };
        let value = tree.get(node).value.as_ref();
        let mut fields: Vec<(&str, JsValue)> =
            vec![("path", JsValue::from_str(&path)), ("type", JsValue::from_str(kind_of(value)))];
        if let Some(v) = value {
            fields.push(("value", JsValue::from_str(&describe(v))));
        }
        fields.push(("isCanvas", JsValue::from_bool(matches!(value, Some(Value::Canvas(_))))));
        out.push(&obj(&fields));

        // Reversed, because the stack pops in reverse order.
        let children: Vec<_> = tree.get(node).children.clone();
        stack.extend(children.into_iter().rev().map(|c| (c, path.clone())));
    }
    out
}

/// XML element name for a value, used as the record's `type`.
///
/// Reusing [`Value::xml_tag`] keeps the listing consistent with the serialisers
/// rather than duplicating the name table.
fn kind_of(v: Option<&Value>) -> &'static str {
    v.map_or("property", Value::xml_tag)
}

/// One-line rendering of a value, for display in a viewer.
fn describe(v: &Value) -> String {
    match v {
        Value::Text(s) | Value::Uol(s) => s.clone(),
        Value::Short(n) => n.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Long(n) => n.to_string(),
        Value::Float(n) => format_float(f64::from(*n)),
        Value::Double(n) => format_float(*n),
        Value::Bool(b) => {
            if *b {
                "True"
            } else {
                "False"
            }
            .to_string()
        }
        Value::Vector(v) => format!("({}, {})", v.x, v.y),
        Value::Convex(points) => format!("{} point(s)", points.len()),
        Value::Canvas(p) => format!("{}x{}, {} page(s)", p.width, p.height, p.pages),
        Value::Sound(s) => match &s.format {
            Some(f) => format!("{} byte(s), {} Hz, {} channel(s)", s.data_len, f.samples_per_sec, f.channels),
            None => format!("{} byte(s), {} ms", s.data_len, s.ms),
        },
        Value::Raw(b) | Value::Video(b) => format!("{} byte(s)", b.data_len),
    }
}

/// `0.0########`, the same shape the native dumper writes.
fn format_float(v: f64) -> String {
    if v == v.trunc() {
        format!("{v:.1}")
    } else {
        format!("{v:.8}")
    }
}

/// Version of the underlying `wz-core`.
#[wasm_bindgen(js_name = "version")]
pub fn version() -> String {
    wz_core::VERSION.to_string()
}

/// Route Rust panics through the JS console so they surface in devtools.
#[wasm_bindgen(start)]
pub fn start() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}