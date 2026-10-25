//! Python bindings for [`wz_core`].
//!
//! Built with [PyO3](https://pyo3.rs) and packaged with
//! [maturin](https://www.maturin.rs). Everything the CLI does is reachable from
//! Python, plus a few conveniences the CLI does not offer:
//!
//! ```python
//! import wz_core
//!
//! wz = wz_core.WzFile.open("Base.wz")
//! print(wz.version, wz.encryption, wz.image_count)
//!
//! wz.dump("out", format="json", extract_assets=True)
//!
//! # Or read one image without dumping anything.
//! img = wz.image(0)
//! print(img.name, len(img))
//! for node in img.walk():
//!     print(node.path, node.value_type)
//! ```

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use pyo3::exceptions::{PyIOError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

use wz_core::dumper::{Context, DumpOptions, Dumper, Format, LinkType, Reporter, Stats};
use wz_core::node::{NodeEntry, NodeId};
use wz_core::Structure;

/// Convert a core error into a Python exception with the message preserved.
fn to_py_err(e: wz_core::Error) -> PyErr {
    match e {
        wz_core::Error::NotFound(m) => PyValueError::new_err(m),
        wz_core::Error::Io {
            path: Some(p),
            source,
        } => PyIOError::new_err(format!("{}: {source}", p.display())),
        wz_core::Error::Io { source, .. } => PyIOError::new_err(source.to_string()),
        other => PyRuntimeError::new_err(other.to_string()),
    }
}

/// Options accepted by [`WzFile.dump`].
///
/// Kept as a plain `dict` on the Python side so new options can be added
/// without breaking callers.
fn parse_options(opts: Option<&Bound<'_, PyDict>>) -> PyResult<DumpOptions> {
    let mut out = DumpOptions {
        output_root: PathBuf::from("dump"),
        ..Default::default()
    };
    let Some(opts) = opts else {
        return Ok(out);
    };

    if let Some(v) = opts.get_item("output_root")? {
        out.output_root = PathBuf::from(v.extract::<String>()?);
    }
    if let Some(v) = opts.get_item("format")? {
        let name = v.extract::<String>()?;
        out.format = Format::from_name(&name)
            .ok_or_else(|| PyValueError::new_err(format!("unknown format '{name}'")))?;
    }
    if let Some(v) = opts.get_item("link_type")? {
        let name = v.extract::<String>()?;
        out.link_type = LinkType::from_name(&name)
            .ok_or_else(|| PyValueError::new_err(format!("unknown link type '{name}'")))?;
    }
    for key in [
        "extract_assets",
        "version_in_folder",
        "overwrite",
        "verify_checksums",
    ] {
        if let Some(v) = opts.get_item(key)? {
            match key {
                "extract_assets" => out.extract_assets = v.is_truthy()?,
                "version_in_folder" => out.version_in_folder = v.is_truthy()?,
                "overwrite" => out.overwrite = v.is_truthy()?,
                "verify_checksums" => out.verify_checksums = v.is_truthy()?,
                _ => unreachable!(),
            }
        }
    }
    Ok(out)
}

/// Forwards dumper progress into Python's logging.
struct PyReporter {
    log: Option<Py<PyAny>>,
    /// Errors and warnings, so the caller can inspect them after the dump.
    errors: Mutex<Vec<String>>,
    warnings: Mutex<Vec<String>>,
}

impl Reporter for PyReporter {
    fn status(&self, message: &str) {
        self.emit("info", message);
    }

    fn error(&self, message: &str) {
        self.errors.lock().unwrap().push(message.to_string());
        self.emit("error", message);
    }

    fn warn(&self, message: &str) {
        self.warnings.lock().unwrap().push(message.to_string());
        self.emit("warning", message);
    }
}

impl PyReporter {
    fn emit(&self, level: &str, message: &str) {
        let Some(log) = &self.log else { return };
        // A logging failure must not abort the dump, and progress must not
        // require the caller to hold a reference to the interpreter.
        Python::with_gil(|py| {
            let bound = log.bind(py);
            if bound.is_callable() {
                let _ = bound.call1((level, message));
            } else {
                let _ = bound.call_method1("log", (level, message));
            }
        });
    }
}

/// Statistics from the most recent dump.
#[pyclass(module = "wz_core", get_all)]
#[derive(Clone, Default)]
struct DumpStats {
    images_dumped: usize,
    assets_written: usize,
    links_created: usize,
    links_fallback: usize,
    errors: usize,
    warnings: usize,
}

impl From<Stats> for DumpStats {
    fn from(s: Stats) -> Self {
        DumpStats {
            images_dumped: s.images_dumped,
            assets_written: s.assets_written,
            links_created: s.links_created,
            links_fallback: s.links_fallback,
            errors: s.errors,
            warnings: s.warnings,
        }
    }
}

/// One node of the property tree.
#[pyclass(module = "wz_core", get_all)]
#[derive(Clone)]
struct Node {
    /// `\`-separated path from the image root.
    path: String,
    /// Node name, trimmed.
    name: String,
    /// One of `string`, `int`, `float`, `canvas`, `vector`, … or `property`.
    value_type: String,
    /// `True` when this node has children and no value of its own.
    is_property: bool,
    /// Rendered scalar value, when the node is a leaf.
    value: Option<String>,
    number_of_children: usize,
}

impl From<NodeEntry> for Node {
    fn from(entry: NodeEntry) -> Self {
        Self {
            path: entry.path,
            name: entry.name,
            value_type: entry.value_type.to_string(),
            is_property: entry.is_property,
            value: entry.value,
            number_of_children: entry.number_of_children,
        }
    }
}

#[pymethods]
impl Node {
    /// Alias for `value_type`, matching the snippet in README.md.
    #[getter]
    fn r#type(&self) -> &str {
        &self.value_type
    }
}

/// A loaded `.img`.
///
/// Shares the archive's structure through an `Arc`, so a `WzImage` keeps the
/// file handles open for as long as it is alive. The `Arc` is also what makes
/// the decode methods usable from `allow_threads`: a `Py<WzFile>` handle would
/// not be `Send`.
#[pyclass(module = "wz_core")]
struct WzImage {
    inner: Arc<Mutex<Structure>>,
    index: usize,
    name: String,
    /// Compressed payload length in bytes.
    size: usize,
}

#[pymethods]
impl WzImage {
    /// Index of this image inside the archive.
    #[getter]
    fn index(&self) -> usize {
        self.index
    }

    /// Path of this image inside the archive, e.g. `"Item/100.img"`.
    #[getter]
    fn name(&self) -> String {
        self.name.clone()
    }

    /// Compressed payload length in bytes.
    #[getter]
    fn size(&self) -> usize {
        self.size
    }

    /// Path of the archive this image came from.
    #[getter]
    fn archive(&self) -> String {
        self.inner.lock().unwrap().files[0]
            .path
            .display()
            .to_string()
    }

    /// Walk this image's property tree.
    ///
    /// The image is parsed on first call, which is where the decoding cost is
    /// actually paid.
    fn nodes(&self, py: Python<'_>) -> PyResult<Vec<Node>> {
        let inner = self.inner.clone();
        let index = self.index;
        py.allow_threads(move || {
            let mut wz = inner.lock().unwrap();
            let entries = wz.flatten_image_nodes(index).map_err(to_py_err)?;
            Ok(entries.into_iter().map(Node::from).collect())
        })
    }

    /// Resolve one node by `/`-separated path, e.g. `"nested/deep"`.
    fn find(&self, py: Python<'_>, node_path: &str) -> PyResult<Option<Node>> {
        let inner = self.inner.clone();
        let index = self.index;
        let node_path = node_path.to_string();
        py.allow_threads(move || {
            let mut wz = inner.lock().unwrap();
            wz.extract_image(index).map_err(to_py_err)?;
            let root = wz.images[index].root;
            Ok(wz
                .find_path(root, &node_path)
                .map(|n| Node::from(wz.node_entry(n))))
        })
    }

    /// Decode a canvas and return encoded PNG bytes.
    ///
    /// Nothing is written to disk; this is the cheapest way to get an image out
    /// of an archive. The decode runs with the GIL released, so other Python
    /// threads keep running.
    #[pyo3(signature = (node_path, page = 0))]
    fn canvas_png(&self, py: Python<'_>, node_path: &str, page: u32) -> PyResult<Py<PyBytes>> {
        let inner = self.inner.clone();
        let index = self.index;
        let node_path = node_path.to_string();
        let bytes = py.allow_threads(move || -> PyResult<Vec<u8>> {
            let mut wz = inner.lock().unwrap();
            let node = locate(&mut wz, index, &node_path)?;
            wz.canvas_png(index, node, page).map_err(to_py_err)
        })?;
        Ok(PyBytes::new(py, &bytes).unbind())
    }

    /// Extract a sound, returning `(payload, extension)`.
    ///
    /// `extension` is the one the native dumper would name the file with, e.g.
    /// `"mp3"`.
    fn sound_bytes(&self, py: Python<'_>, node_path: &str) -> PyResult<(Py<PyBytes>, String)> {
        let inner = self.inner.clone();
        let index = self.index;
        let node_path = node_path.to_string();
        let (bytes, ext) = py.allow_threads(move || -> PyResult<(Vec<u8>, String)> {
            let mut wz = inner.lock().unwrap();
            let node = locate(&mut wz, index, &node_path)?;
            wz.sound_bytes(index, node)
                .map(|(b, e)| (b, e.to_string()))
                .map_err(to_py_err)
        })?;
        Ok((PyBytes::new(py, &bytes).unbind(), ext))
    }

    /// Serialise this image to XML without touching the filesystem.
    fn xml(&self, py: Python<'_>) -> PyResult<String> {
        let inner = self.inner.clone();
        let index = self.index;
        py.allow_threads(move || {
            let mut wz = inner.lock().unwrap();
            wz.image_xml(index).map_err(to_py_err)
        })
    }

    /// Serialise this image to JSON without touching the filesystem.
    fn json(&self, py: Python<'_>) -> PyResult<String> {
        let inner = self.inner.clone();
        let index = self.index;
        py.allow_threads(move || {
            let mut wz = inner.lock().unwrap();
            wz.image_json(index).map_err(to_py_err)
        })
    }

    /// Alias for [`Self::xml`].
    fn image_xml(&self, py: Python<'_>) -> PyResult<String> {
        self.xml(py)
    }

    /// Alias for [`Self::json`].
    fn image_json(&self, py: Python<'_>) -> PyResult<String> {
        self.json(py)
    }

    fn __len__(&self) -> usize {
        self.size
    }

    fn __repr__(&self) -> String {
        format!(
            "WzImage(index={}, name={:?}, size={})",
            self.index, self.name, self.size
        )
    }
}

/// Resolve a `/`-separated path inside one image, loading it if needed.
fn locate(wz: &mut Structure, image_index: usize, node_path: &str) -> PyResult<NodeId> {
    wz.extract_image(image_index).map_err(to_py_err)?;
    let root = wz.images[image_index].root;
    wz.find_path(root, node_path)
        .ok_or_else(|| PyValueError::new_err(format!("no node at {node_path:?}")))
}

/// One opened WZ archive.
///
/// The underlying file handles stay open for the lifetime of this object, so
/// create one per archive and keep it around rather than reopening per image.
#[pyclass(module = "wz_core", subclass)]
struct WzFile {
    inner: Arc<Mutex<Structure>>,
}

#[pymethods]
impl WzFile {
    /// Open an archive, dispatching on extension (`.wz`, `.img`, `.ms`, `.mn`).
    #[staticmethod]
    fn open(path: PathBuf) -> PyResult<Self> {
        let wz = Structure::load(&path).map_err(to_py_err)?;
        Ok(WzFile {
            inner: Arc::new(Mutex::new(wz)),
        })
    }

    /// Archive header label, e.g. `PKG1 (v95)`.
    #[getter]
    fn header(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap()
            .files
            .first()
            .and_then(|f| f.header.as_ref())
            .map(|h| h.label())
    }

    /// Detected client version, or `None` when it cannot be determined.
    #[getter]
    fn version(&self) -> Option<u32> {
        self.inner.lock().unwrap().version
    }

    /// Keystream name: `BMS`, `KMS`, `GMS`, or `None`.
    #[getter]
    fn encryption(&self) -> String {
        self.inner.lock().unwrap().encryption.clone()
    }

    #[getter]
    fn image_count(&self) -> usize {
        self.inner.lock().unwrap().image_count
    }

    #[getter]
    fn use_list_wz(&self) -> bool {
        self.inner.lock().unwrap().use_list_wz
    }

    /// Names read from a `List.wz`.
    #[getter]
    fn list(&self) -> Vec<String> {
        self.inner.lock().unwrap().list.clone()
    }

    /// Every image, as `(index, name)` pairs.
    fn image_names(&self) -> Vec<(usize, String)> {
        self.inner
            .lock()
            .unwrap()
            .images()
            .map(|(i, m)| (i, m.name.clone()))
            .collect()
    }

    fn __len__(&self) -> usize {
        self.image_count()
    }

    fn __repr__(&self) -> String {
        let wz = self.inner.lock().unwrap();
        format!(
            "WzFile(version={:?}, encryption={:?}, images={})",
            wz.version, wz.encryption, wz.image_count
        )
    }

    /// Look up one image by index.
    fn image(&self, _py: Python<'_>, index: usize) -> PyResult<WzImage> {
        let wz = self.inner.lock().unwrap();
        let meta = wz
            .images
            .get(index)
            .ok_or_else(|| PyValueError::new_err(format!("image index {index} is out of range")))?;
        Ok(WzImage {
            inner: self.inner.clone(),
            index,
            name: meta.name.clone(),
            size: meta.size as usize,
        })
    }

    /// Find an image by its path in the archive, e.g. `"Item/100.img"`.
    fn find_image(&self, py: Python<'_>, path: &str) -> PyResult<WzImage> {
        let index = {
            let wz = self.inner.lock().unwrap();
            wz.images
                .iter()
                .position(|m| m.name.eq_ignore_ascii_case(path))
                .ok_or_else(|| PyValueError::new_err(format!("no image named {path:?}")))?
        };
        self.image(py, index)
    }

    /// Walk one image's property tree.
    ///
    /// The image is parsed on demand, so this is the point where decoding cost
    /// is actually paid.
    fn walk(&self, index: usize) -> PyResult<Vec<Node>> {
        let mut wz = self.inner.lock().unwrap();
        let entries = wz.flatten_image_nodes(index).map_err(to_py_err)?;
        Ok(entries.into_iter().map(Node::from).collect())
    }

    /// Serialise one image to XML by index without touching the filesystem.
    fn image_xml(&self, py: Python<'_>, index: usize) -> PyResult<String> {
        let inner = self.inner.clone();
        py.allow_threads(move || {
            let mut wz = inner.lock().unwrap();
            wz.image_xml(index).map_err(to_py_err)
        })
    }

    /// Serialise one image to JSON by index without touching the filesystem.
    fn image_json(&self, py: Python<'_>, index: usize) -> PyResult<String> {
        let inner = self.inner.clone();
        py.allow_threads(move || {
            let mut wz = inner.lock().unwrap();
            wz.image_json(index).map_err(to_py_err)
        })
    }

    /// Dump the whole archive.
    ///
    /// Keyword arguments mirror [`DumpOptions`]: `output_root`, `format`,
    /// `link_type`, `extract_assets`, `version_in_folder`, `overwrite`,
    /// `verify_checksums`.
    ///
    /// Returns a `DumpStats`.
    #[pyo3(signature = (options = None, logger = None))]
    fn dump(
        &self,
        options: Option<&Bound<'_, PyDict>>,
        logger: Option<Py<PyAny>>,
    ) -> PyResult<DumpStats> {
        let opts = parse_options(options)?;
        let reporter = Arc::new(PyReporter {
            log: logger,
            errors: Mutex::new(Vec::new()),
            warnings: Mutex::new(Vec::new()),
        });
        let ctx = Context::new(reporter.clone());

        let mut wz = self.inner.lock().unwrap();
        let mut dumper = Dumper::with_context(&mut wz, opts, ctx);
        dumper.dump_all().map_err(to_py_err)?;
        Ok(DumpStats::from(dumper.stats))
    }

    /// Dump a single image into `folder`.
    #[pyo3(signature = (index, folder, options = None))]
    fn dump_image(
        &self,
        index: usize,
        folder: PathBuf,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<DumpStats> {
        let mut opts = parse_options(options)?;
        // Single images write into the folder the caller named.
        opts.output_root = folder.parent().map(PathBuf::from).unwrap_or_default();
        let folder_name = folder
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".into());

        let mut wz = self.inner.lock().unwrap();
        let mut dumper = Dumper::new(&mut wz, opts);
        dumper
            .dump_single_image(index, &folder_name)
            .map_err(to_py_err)?;
        Ok(DumpStats::from(dumper.stats))
    }
}

/// Decode a canvas and return it as encoded PNG bytes.
///
/// This is the cheapest way to get an image out of Python without writing
/// anything to disk.
#[pyfunction]
#[pyo3(signature = (archive, image_index, node_path, page = 0))]
fn canvas_png(
    py: Python<'_>,
    archive: PathBuf,
    image_index: usize,
    node_path: &str,
    page: u32,
) -> PyResult<Py<PyBytes>> {
    // Detach so a multi-second decode does not block every other thread in the
    // interpreter, then re-acquire to build the result object.
    let bytes = py.allow_threads(move || -> PyResult<Vec<u8>> {
        let mut wz = Structure::load(&archive).map_err(to_py_err)?;
        wz.extract_image(image_index).map_err(to_py_err)?;
        let root = wz.images[image_index].root;
        let node = wz
            .find_path(root, node_path)
            .ok_or_else(|| PyValueError::new_err(format!("no node at {node_path:?}")))?;
        wz.canvas_png(image_index, node, page).map_err(to_py_err)
    })?;
    Ok(PyBytes::new(py, &bytes).unbind())
}

/// Extract a sound and return `(payload, extension)`.
#[pyfunction]
#[pyo3(signature = (archive, image_index, node_path))]
fn sound_bytes(
    py: Python<'_>,
    archive: PathBuf,
    image_index: usize,
    node_path: &str,
) -> PyResult<(Py<PyBytes>, String)> {
    let (bytes, ext) = py.allow_threads(move || -> PyResult<(Vec<u8>, String)> {
        let mut wz = Structure::load(&archive).map_err(to_py_err)?;
        wz.extract_image(image_index).map_err(to_py_err)?;
        let root = wz.images[image_index].root;
        let node = wz
            .find_path(root, node_path)
            .ok_or_else(|| PyValueError::new_err(format!("no node at {node_path:?}")))?;
        let (bytes, ext) = wz.sound_bytes(image_index, node).map_err(to_py_err)?;
        Ok((bytes, ext.to_string()))
    })?;
    Ok((PyBytes::new(py, &bytes).unbind(), ext))
}

/// Serialise one image to XML without touching the filesystem.
#[pyfunction]
#[pyo3(signature = (archive, image_index))]
fn image_xml(py: Python<'_>, archive: PathBuf, image_index: usize) -> PyResult<String> {
    py.allow_threads(move || -> PyResult<String> {
        let mut wz = Structure::load(&archive).map_err(to_py_err)?;
        wz.image_xml(image_index).map_err(to_py_err)
    })
}

/// Serialise one image to JSON without touching the filesystem.
#[pyfunction]
#[pyo3(signature = (archive, image_index))]
fn image_json(py: Python<'_>, archive: PathBuf, image_index: usize) -> PyResult<String> {
    py.allow_threads(move || -> PyResult<String> {
        let mut wz = Structure::load(&archive).map_err(to_py_err)?;
        wz.image_json(image_index).map_err(to_py_err)
    })
}

/// Version of the underlying `wz-core`.
#[pyfunction]
fn version() -> &'static str {
    wz_core::VERSION
}

/// Register the module with Python.
///
/// The Rust function is deliberately *not* called `wz_core`: that name belongs
/// to the dependency, and shadowing it would break every `wz_core::` path.
#[pymodule]
#[pyo3(name = "wz_core")]
fn init_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", wz_core::VERSION)?;
    m.add_class::<WzFile>()?;
    m.add_class::<WzImage>()?;
    m.add_class::<Node>()?;
    m.add_class::<DumpStats>()?;
    m.add_function(wrap_pyfunction!(canvas_png, m)?)?;
    m.add_function(wrap_pyfunction!(sound_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(image_xml, m)?)?;
    m.add_function(wrap_pyfunction!(image_json, m)?)?;
    m.add_function(wrap_pyfunction!(version, m)?)?;
    m.add("FORMAT_XML", "xml")?;
    m.add("FORMAT_JSON", "json")?;
    m.add("LINK_COPY", "copy")?;
    m.add("LINK_HARD", "hard")?;
    m.add("LINK_SYMBOLIC", "symbolic")?;
    Ok(())
}
