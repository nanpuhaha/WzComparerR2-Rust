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

use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

use wz_core::{NodeId, Structure};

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

/// Options for in-memory serialization and compatibility.
#[wasm_bindgen]
#[derive(Default, Clone)]
pub struct Options {
    /// Verify image checksums before serialising.
    ///
    /// Catches corruption at the cost of a second pass over the image.
    pub verify_checksums: bool,
    /// Unused in memory serialization; preserved for API backwards compatibility.
    pub version_in_folder: bool,
}

fn check_checksum(
    wz: &Structure,
    image_index: usize,
    options: Option<&Options>,
) -> Result<(), JsValue> {
    if let Some(opts) = options {
        if opts.verify_checksums && !wz.verify_checksum(image_index).map_err(to_js_err)? {
            return Err(to_js_err(wz_core::Error::invalid(format!(
                "checksum mismatch in image {image_index}"
            ))));
        }
    }
    Ok(())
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
        Ok(WzArchive {
            inner: std::sync::Mutex::new(wz),
        })
    }

    /// Detected client version, or `undefined`.
    #[wasm_bindgen(getter)]
    pub fn version(&self) -> Option<u32> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .version
    }

    /// Keystream name: `"None"`, `"BMS"`, `"KMS"` or `"GMS"`.
    #[wasm_bindgen(getter)]
    pub fn encryption(&self) -> String {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .encryption
            .clone()
    }

    /// Number of images in the archive.
    #[wasm_bindgen(getter, js_name = "imageCount")]
    pub fn image_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .image_count
    }

    /// Header label, e.g. `"PKG1 (v95)"`.
    #[wasm_bindgen(getter, js_name = "headerLabel")]
    pub fn header_label(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .files
            .first()
            .and_then(|f| f.header.as_ref())
            .map(|h| h.label())
    }

    /// Image names, in archive order.
    #[wasm_bindgen(js_name = "imageNames")]
    pub fn image_names(&self) -> Array {
        let wz = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Array::from_iter(wz.images().map(|(_, m)| JsValue::from_str(&m.name)))
    }

    /// Flatten one image's node tree into `{path, type, value, isCanvas}` records.
    ///
    /// Paths are `/`-separated and relative to the image root. Children are in
    /// declaration order, matching the XML output.
    #[wasm_bindgen(js_name = "flattenImage")]
    pub fn flatten_image(&self, image_index: usize) -> Result<Array, JsValue> {
        let mut wz = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entries = wz.flatten_image_nodes(image_index).map_err(to_js_err)?;
        let out = Array::new();
        for entry in entries {
            let mut fields: Vec<(&str, JsValue)> = vec![
                ("path", JsValue::from_str(&entry.image_path)),
                ("type", JsValue::from_str(entry.value_type)),
            ];
            if let Some(ref v) = entry.value {
                fields.push(("value", JsValue::from_str(v)));
            }
            fields.push(("isCanvas", JsValue::from_bool(entry.is_canvas())));
            out.push(&obj(&fields));
        }
        Ok(out)
    }

    /// Serialise one image to XML, matching the native dumper exactly.
    #[wasm_bindgen(js_name = "imageXml")]
    pub fn image_xml(
        &self,
        image_index: usize,
        options: Option<Options>,
    ) -> Result<String, JsValue> {
        self.format_image(image_index, options, Structure::image_xml)
    }

    /// Serialise one image to JSON, matching the native dumper exactly.
    #[wasm_bindgen(js_name = "imageJson")]
    pub fn image_json(
        &self,
        image_index: usize,
        options: Option<Options>,
    ) -> Result<String, JsValue> {
        self.format_image(image_index, options, Structure::image_json)
    }

    /// Decode one canvas and return PNG bytes.
    ///
    /// `node_path` is relative to the image root: `"icon"` or `"nested/deep"`.
    /// `page` selects a frame of an animated canvas.
    #[wasm_bindgen(js_name = "canvasPng")]
    pub fn canvas_png(
        &self,
        image_index: usize,
        node_path: &str,
        page: u32,
    ) -> Result<Uint8Array, JsValue> {
        let mut wz = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let node = locate(&mut wz, image_index, node_path)?;
        let png = wz.canvas_png(image_index, node, page).map_err(to_js_err)?;
        Ok(Uint8Array::from(png.as_slice()))
    }

    /// Extract one sound: `[payload, extension]`.
    ///
    /// The extension is the one the native dumper would name the file with, e.g.
    /// `"mp3"`.
    #[wasm_bindgen(js_name = "soundBytes")]
    pub fn sound_bytes(&self, image_index: usize, node_path: &str) -> Result<Array, JsValue> {
        let mut wz = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let node = locate(&mut wz, image_index, node_path)?;
        let (bytes, ext) = wz.sound_bytes(image_index, node).map_err(to_js_err)?;
        let out = Array::new();
        out.push(&Uint8Array::from(bytes.as_slice()));
        out.push(&JsValue::from_str(ext));
        Ok(out)
    }

    fn format_image(
        &self,
        image_index: usize,
        options: Option<Options>,
        format_fn: fn(&mut Structure, usize, Option<&str>) -> wz_core::Result<String>,
    ) -> Result<String, JsValue> {
        let mut wz = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        check_checksum(&wz, image_index, options.as_ref())?;
        format_fn(&mut wz, image_index, None).map_err(to_js_err)
    }
}

/// Resolve a `/`-separated path inside one image, loading it if needed.
fn locate(wz: &mut Structure, image_index: usize, node_path: &str) -> Result<NodeId, JsValue> {
    wz.extract_image(image_index).map_err(to_js_err)?;
    let root = wz.images[image_index].root;
    wz.find_path(root, node_path)
        .ok_or_else(|| JsValue::from(js_sys::Error::new(&format!("no node at '{node_path}'"))))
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
