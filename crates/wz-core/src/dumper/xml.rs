use super::adapter::FormatAdapter;
use crate::node::Value;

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

    fn write_value(&mut self, name: &str, value: &Value) {
        match value {
            Value::Canvas(info) => {
                self.out.push_str("<canvas name=\"");
                xml_attr(self.out, name);
                self.out.push_str("\" width=\"");
                self.out.push_str(&info.width.to_string());
                self.out.push_str("\" height=\"");
                self.out.push_str(&info.height.to_string());
                self.out.push_str("\">");
            }
            Value::Uol(target) => {
                self.out.push_str("<uol name=\"");
                xml_attr(self.out, name);
                self.out.push_str("\" value=\"");
                xml_attr(self.out, target);
                self.out.push_str("\">");
            }
            Value::Vector(v) => {
                self.out.push_str("<vector name=\"");
                xml_attr(self.out, name);
                self.out.push_str("\" x=\"");
                self.out.push_str(&v.x.to_string());
                self.out.push_str("\" y=\"");
                self.out.push_str(&v.y.to_string());
                self.out.push_str("\">");
            }
            Value::Sound(_) => {
                self.out.push_str("<sound name=\"");
                xml_attr(self.out, name);
                self.out.push_str("\">");
            }
            Value::Convex(points) => {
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
            }
            Value::Raw(_) => {
                self.out.push_str("<raw name=\"");
                xml_attr(self.out, name);
                self.out.push_str("\">");
            }
            Value::Video(_) => {
                self.out.push_str("<video name=\"");
                xml_attr(self.out, name);
                self.out.push_str("\">");
            }
            other => {
                let tag = other.xml_tag();
                self.out.push('<');
                self.out.push_str(tag);
                self.out.push_str(" name=\"");
                xml_attr(self.out, name);
                self.out.push_str("\" value=\"");
                xml_attr(self.out, &other.to_dump_string());
                self.out.push_str("\">");
            }
        }
    }

    fn write_null(&mut self, name: &str) {
        self.out.push_str("<null name=\"");
        xml_attr(self.out, name);
        self.out.push_str("\">");
    }

    fn end_node(&mut self, is_property: bool, value: Option<&Value>) {
        self.out.push_str("</");
        self.out.push_str(if is_property {
            "imgdir"
        } else {
            value.map(|v| v.xml_tag()).unwrap_or("null")
        });
        self.out.push_str(">\n");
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
