//! The in-memory property tree.
//!
//! WZ nodes form a mutable tree with parent links (needed to resolve `UOL`
//! paths and to compute the output directory layout), so nodes live in a flat
//! arena inside [`crate::structure::Structure`] rather than in nested boxes.

use crate::png::PngInfo;
use crate::sound::SoundInfo;

/// Handle to a node inside a [`crate::structure::Structure`] arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

/// A 2D integer point, used by `Shape2D#Vector2D` and `Shape2D#Convex2D`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vec2 {
    pub x: i32,
    pub y: i32,
}

/// An opaque payload stored inline in a `.img`: `RawData` or `Canvas#Video`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlobInfo {
    /// Offset of the payload, relative to the start of the `.img`.
    pub offset: u32,
    pub data_len: u32,
}

/// Everything a WZ node can hold.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `Extended` type `0x02` — 16 bit signed.
    Short(i16),
    /// `Extended` type `0x03` / `0x13` — 32 bit signed / unsigned.
    Int(i32),
    /// `Extended` type `0x14` — 64 bit signed.
    Long(i64),
    /// `Extended` type `0x04` — 32 bit float.
    Float(f32),
    /// `Extended` type `0x05` — 64 bit float.
    Double(f64),
    /// `Extended` type `0x0B` — boolean.
    Bool(bool),
    /// `Extended` type `0x08` — length-prefixed string.
    Text(String),
    /// `Shape2D#Vector2D`
    Vector(Vec2),
    /// `Shape2D#Convex2D`
    Convex(Vec<Vec2>),
    /// `Canvas`
    Canvas(PngInfo),
    /// `Sound_DX8`
    Sound(SoundInfo),
    /// `UOL` — a reference to another node, by path.
    Uol(String),
    /// `RawData`
    Raw(BlobInfo),
    /// `Canvas#Video`
    Video(BlobInfo),
}

impl Value {
    /// XML element name, following `WzExtractor.TypeToName`.
    ///
    /// The legacy CLR type names are normalised: `Int32` becomes `int`,
    /// `Int16` becomes `short`, `Single` becomes `float`.
    pub fn xml_tag(&self) -> &'static str {
        match self {
            Value::Short(_) => "short",
            Value::Int(_) => "int",
            Value::Long(_) => "long",
            Value::Float(_) => "float",
            Value::Double(_) => "double",
            Value::Bool(_) => "boolean",
            Value::Text(_) => "string",
            Value::Vector(_) => "vector",
            Value::Convex(_) => "convex",
            Value::Canvas(_) => "canvas",
            Value::Sound(_) => "sound",
            Value::Uol(_) => "uol",
            Value::Raw(_) => "raw",
            Value::Video(_) => "video",
        }
    }

    /// Rendering of the value as a string, matching C# `ToString()` for the
    /// CLR types the original extractor saw.
    pub fn to_dump_string(&self) -> String {
        match self {
            Value::Short(v) => v.to_string(),
            Value::Int(v) => v.to_string(),
            Value::Long(v) => v.to_string(),
            // `float` uses "0.0########" in the original, i.e. at least one
            // fractional digit and at most eight.
            Value::Float(v) => format_fixed(*v as f64, 8),
            // `double` uses "0.0################", i.e. up to sixteen.
            Value::Double(v) => format_fixed(*v, 16),
            // C# capitalises booleans; downstream tooling depends on it.
            Value::Bool(v) => if *v { "True" } else { "False" }.to_string(),
            Value::Text(v) => v.clone(),
            Value::Uol(v) => v.clone(),
            Value::Vector(v) => format!("{}, {}", v.x, v.y),
            // A summary rather than `{:?}`: the derived output leaks Rust type
            // names and byte arrays into whatever consumes this, and callers
            // that want the raw fields can match on the `Value` itself.
            Value::Convex(v) => format!("{} point(s)", v.len()),
            Value::Canvas(v) => format!("{}x{}, {}", v.width, v.height, v.format),
            Value::Sound(v) => match &v.format {
                Some(f) => format!(
                    "{}, {} Hz, {} channel(s)",
                    v.data_len, f.samples_per_sec, f.channels
                ),
                None => format!("{}, {} ms", v.data_len, v.ms),
            },
            Value::Raw(v) | Value::Video(v) => format!("{} byte(s)", v.data_len),
        }
    }

    /// The raw integer, if this value is integral. Used by `TypeToName`-style
    /// narrowing in downstream tooling.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Short(v) => Some(*v as i64),
            Value::Int(v) => Some(*v as i64),
            Value::Long(v) => Some(*v),
            Value::Bool(v) => Some(i64::from(*v)),
            _ => None,
        }
    }
}

/// Format like C#'s custom numeric specifier `"0.0<hashes>"`.
///
/// One fractional digit is always present; trailing zeros beyond that are
/// trimmed. Rounding is half-away-from-zero, as CLR formatting does.
pub fn format_fixed(v: f64, max_frac: usize) -> String {
    if !v.is_finite() {
        // CLR renders these as the platform symbols.
        return if v.is_nan() {
            "NaN".into()
        } else if v > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    let scale = 10f64.powi(max_frac as i32);
    let rounded = (v * scale).round() / scale;

    // `{:.N$}` prints in positional notation for the magnitudes we care about;
    // fall back to a manual split for very large values so we never emit
    // scientific notation the way CLR would not.
    let s = format!("{rounded:.max_frac$}");
    let (int_part, frac_part) = match s.split_once('.') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (s.clone(), String::new()),
    };
    let trimmed = frac_part.trim_end_matches('0');
    let frac = if trimmed.is_empty() { "0" } else { trimmed };
    format!("{int_part}.{frac}")
}

/// One node of the property tree.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeData {
    /// Node name as stored in the WZ (untrimmed).
    pub text: String,
    /// Leaf payload, or `None` for directories / properties.
    pub value: Option<Value>,
    /// Children, in file order.
    pub children: Vec<NodeId>,
    /// Parent link, `None` only for arena roots.
    pub parent: Option<NodeId>,
    /// Set on the node that stands for a `.img` inside the directory tree.
    ///
    /// WzComparerR2 models this with a `Wz_ImageNode` subclass; a side field is
    /// the same idea without the downcasting.
    pub image: Option<usize>,
    /// Set on the node that stands for an opened container file.
    ///
    /// `FullPathToFile` stops at these nodes and drops the `.wz` suffix.
    pub file: Option<usize>,
}

impl NodeData {
    pub fn new<S: Into<String>>(text: S) -> Self {
        NodeData {
            text: text.into(),
            value: None,
            children: Vec::new(),
            parent: None,
            image: None,
            file: None,
        }
    }

    /// `true` when this node is a sub-property: no value, but has children.
    ///
    /// Mirrors `Wz_Node.IsProperty`, which the dumpers use to choose between
    /// `<imgdir>` and a leaf element.
    pub fn is_property(&self) -> bool {
        self.value.is_none() && !self.children.is_empty()
    }

    /// `true` when this node is a leaf with no children.
    pub fn is_leaf(&self) -> bool {
        self.children.is_empty()
    }
}

/// The semantic category of a WZ node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueKind {
    Short,
    Int,
    Long,
    Float,
    Double,
    Bool,
    String,
    Vector,
    Convex,
    Canvas,
    Sound,
    Uol,
    Raw,
    Video,
    Property,
}

impl ValueKind {
    /// Return the standard XML tag name for this kind.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::Int => "int",
            Self::Long => "long",
            Self::Float => "float",
            Self::Double => "double",
            Self::Bool => "boolean",
            Self::String => "string",
            Self::Vector => "vector",
            Self::Convex => "convex",
            Self::Canvas => "canvas",
            Self::Sound => "sound",
            Self::Uol => "uol",
            Self::Raw => "raw",
            Self::Video => "video",
            Self::Property => "property",
        }
    }
}

impl Value {
    /// Classify this value into a [`ValueKind`].
    pub fn kind(&self) -> ValueKind {
        match self {
            Value::Short(_) => ValueKind::Short,
            Value::Int(_) => ValueKind::Int,
            Value::Long(_) => ValueKind::Long,
            Value::Float(_) => ValueKind::Float,
            Value::Double(_) => ValueKind::Double,
            Value::Bool(_) => ValueKind::Bool,
            Value::Text(_) => ValueKind::String,
            Value::Vector(_) => ValueKind::Vector,
            Value::Convex(_) => ValueKind::Convex,
            Value::Canvas(_) => ValueKind::Canvas,
            Value::Sound(_) => ValueKind::Sound,
            Value::Uol(_) => ValueKind::Uol,
            Value::Raw(_) => ValueKind::Raw,
            Value::Video(_) => ValueKind::Video,
        }
    }
}

/// A standard summary of a node, suitable for front-ends (CLI, Python, Wasm, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeEntry {
    /// Full path from the archive root (`\`-separated).
    pub path: String,
    /// Slash-separated path relative to the image root, e.g. `"Flat.img/nested/deep"`.
    pub image_path: String,
    /// Trimmed node name.
    pub name: String,
    /// Semantic kind of node.
    pub kind: ValueKind,
    /// XML tag name for values ("int", "canvas", etc.) or "property".
    pub value_type: &'static str,
    /// Whether this node has children and no value of its own.
    pub is_property: bool,
    /// One-line dump representation of scalar value, if any.
    pub value: Option<String>,
    /// Number of direct child nodes.
    pub number_of_children: usize,
}

impl NodeEntry {
    /// Build a standard summary from raw node components.
    pub fn new(
        path: String,
        image_path: String,
        name: String,
        value: Option<&Value>,
        is_property: bool,
        number_of_children: usize,
    ) -> Self {
        let kind = if is_property {
            ValueKind::Property
        } else {
            value.map(|v| v.kind()).unwrap_or(ValueKind::Property)
        };
        Self {
            path,
            image_path,
            name,
            kind,
            value_type: kind.as_str(),
            is_property,
            value: value.map(|v| v.to_dump_string()),
            number_of_children,
        }
    }

    /// `true` if this node holds a Canvas image payload.
    pub fn is_canvas(&self) -> bool {
        self.kind == ValueKind::Canvas
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_format_matches_dotnet_specifier() {
        assert_eq!(format_fixed(1.0, 8), "1.0");
        assert_eq!(format_fixed(1.5, 8), "1.5");
        assert_eq!(format_fixed(-2.25, 8), "-2.25");
        assert_eq!(format_fixed(0.0, 8), "0.0");
        assert_eq!(format_fixed(1.0 / 3.0, 8), "0.33333333");
        assert_eq!(format_fixed(1e-12, 8), "0.0");
        // Half-away-from-zero rounding, like CLR.
        assert_eq!(format_fixed(0.000000005, 8), "0.00000001");
    }

    #[test]
    fn fixed_format_keeps_one_fraction_digit() {
        assert_eq!(format_fixed(100.0, 16), "100.0");
    }

    #[test]
    fn xml_tags_follow_typenametoconvention() {
        assert_eq!(Value::Int(1).xml_tag(), "int");
        assert_eq!(Value::Short(1).xml_tag(), "short");
        assert_eq!(Value::Long(1).xml_tag(), "long");
        assert_eq!(Value::Float(1.0).xml_tag(), "float");
        assert_eq!(Value::Double(1.0).xml_tag(), "double");
        assert_eq!(Value::Bool(true).xml_tag(), "boolean");
        assert_eq!(Value::Text("x".into()).xml_tag(), "string");
    }

    #[test]
    fn bool_rendering_is_capitalised() {
        assert_eq!(Value::Bool(true).to_dump_string(), "True");
        assert_eq!(Value::Bool(false).to_dump_string(), "False");
    }

    #[test]
    fn property_needs_children_and_no_value() {
        let mut n = NodeData::new("a");
        assert!(!n.is_property());
        n.children.push(NodeId(0));
        assert!(n.is_property());
        n.value = Some(Value::Int(1));
        assert!(!n.is_property());
    }
}
