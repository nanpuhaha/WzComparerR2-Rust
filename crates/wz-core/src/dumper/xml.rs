use super::adapter::{FormatAdapter, ScalarValue};
use crate::node::Vec2;

/// An adapter serialising nodes as WZ XML elements.
#[derive(Debug)]
pub struct XmlAdapter<'a> {
    out: &'a mut String,
}

impl<'a> XmlAdapter<'a> {
    pub fn new(out: &'a mut String) -> Self {
        Self { out }
    }
}

impl<'a> FormatAdapter for XmlAdapter<'a> {
    fn begin_property(&mut self, name: &str) {
        self.out.push_str("<imgdir name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\">");
    }

    fn end_property(&mut self, _name: &str) {
        self.out.push_str("</imgdir>\n");
    }

    fn begin_canvas(&mut self, name: &str, width: i32, height: i32) {
        self.out.push_str("<canvas name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\" width=\"");
        self.out.push_str(&width.to_string());
        self.out.push_str("\" height=\"");
        self.out.push_str(&height.to_string());
        self.out.push_str("\">");
    }

    fn end_canvas(&mut self, _name: &str) {
        self.out.push_str("</canvas>\n");
    }

    fn write_scalar(&mut self, name: &str, tag: &'static str, val: &ScalarValue) {
        self.out.push('<');
        self.out.push_str(tag);
        self.out.push_str(" name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\" value=\"");
        match val {
            ScalarValue::Short(v) => self.out.push_str(&v.to_string()),
            ScalarValue::Int(v) => self.out.push_str(&v.to_string()),
            ScalarValue::Long(v) => self.out.push_str(&v.to_string()),
            ScalarValue::Float(_, formatted) | ScalarValue::Double(_, formatted) => {
                xml_attr(self.out, formatted);
            }
            ScalarValue::Bool(b) => {
                self.out.push_str(if *b { "True" } else { "False" });
            }
            ScalarValue::Text(s) => xml_attr(self.out, s),
        }
        self.out.push_str("\"></");
        self.out.push_str(tag);
        self.out.push_str(">\n");
    }

    fn write_uol(&mut self, name: &str, target: &str) {
        self.out.push_str("<uol name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\" value=\"");
        xml_attr(self.out, target);
        self.out.push_str("\"></uol>\n");
    }

    fn write_vector(&mut self, name: &str, x: i32, y: i32) {
        self.out.push_str("<vector name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\" x=\"");
        self.out.push_str(&x.to_string());
        self.out.push_str("\" y=\"");
        self.out.push_str(&y.to_string());
        self.out.push_str("\"></vector>\n");
    }

    fn write_convex(&mut self, name: &str, points: &[Vec2]) {
        self.out.push_str("<convex name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\">");
        for p in points {
            self.out.push_str("<vector x=\"");
            self.out.push_str(&p.x.to_string());
            self.out.push_str("\" y=\"");
            self.out.push_str(&p.y.to_string());
            self.out.push_str("\" />");
        }
        self.out.push_str("</convex>\n");
    }

    fn write_sound(&mut self, name: &str) {
        self.out.push_str("<sound name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\"></sound>\n");
    }

    fn write_blob(&mut self, name: &str, kind: &'static str) {
        self.out.push('<');
        self.out.push_str(kind);
        self.out.push_str(" name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\"></");
        self.out.push_str(kind);
        self.out.push_str(">\n");
    }

    fn write_null(&mut self, name: &str) {
        self.out.push_str("<null name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\"></null>\n");
    }
}

/// Escape a string for an XML attribute value.
pub fn xml_attr(out: &mut String, s: &str) {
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
