use super::adapter::FormatAdapter;
use crate::node::Value;

/// An adapter serialising nodes as JSON through [`JsonWriter`].
#[derive(Debug)]
pub struct JsonAdapter<'a> {
    out: &'a mut JsonWriter,
}

impl<'a> JsonAdapter<'a> {
    pub fn new(out: &'a mut JsonWriter) -> Self {
        Self { out }
    }
}

impl<'a> FormatAdapter for JsonAdapter<'a> {
    fn begin_property(&mut self, name: &str) {
        self.out.begin_object_key(name);
    }

    fn write_value(&mut self, name: &str, value: &Value) {
        match value {
            Value::Canvas(info) => {
                self.out.begin_object_key(name);
                self.out.member("width");
                self.out.int(info.width as i64);
                self.out.member("height");
                self.out.int(info.height as i64);
                // Note: The object remains open for child canvas properties/nodes
                // and is closed in end_node.
            }
            Value::Uol(target) => {
                self.out.member(name);
                self.out.string(target);
            }
            Value::Vector(v) => {
                self.out.begin_object_key(name);
                self.out.member("x");
                self.out.int(v.x as i64);
                self.out.member("y");
                self.out.int(v.y as i64);
                self.out.end_object();
            }
            Value::Sound(_) => {
                self.out.begin_object_key(name);
                self.out.end_object();
            }
            Value::Convex(points) => {
                self.out.array_key(name);
                for p in points {
                    self.out.begin_item_object();
                    self.out.member("x");
                    self.out.int(p.x as i64);
                    self.out.member("y");
                    self.out.int(p.y as i64);
                    self.out.end_object();
                }
                self.out.end_array();
            }
            Value::Raw(_) | Value::Video(_) => {
                self.out.begin_object_key(name);
                self.out.end_object();
            }
            other => {
                self.out.member(name);
                match other {
                    Value::Float(f) => self.out.string(&crate::node::format_fixed(*f as f64, 8)),
                    Value::Double(d) => self.out.string(&crate::node::format_fixed(*d, 16)),
                    Value::Short(v) => self.out.int(*v as i64),
                    Value::Int(v) => self.out.int(*v as i64),
                    Value::Long(v) => self.out.int(*v),
                    // Everything else keeps the CLR's `ToString()` form.
                    other => self.out.string(&other.to_dump_string()),
                }
            }
        }
    }

    fn write_null(&mut self, name: &str) {
        self.out.member(name);
        self.out.null();
    }

    fn end_node(&mut self, is_property: bool, value: Option<&Value>) {
        if is_property || matches!(value, Some(Value::Canvas(_))) {
            self.out.end_object();
        }
    }
}

/// JSON stream builder.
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

/// Quote a JSON string value.
pub fn json_string(s: &str) -> String {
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
