use crate::node::Vec2;

/// A scalar value emitted during tree walking.
#[derive(Debug, Clone, PartialEq)]
pub enum ScalarValue<'a> {
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32, String),
    Double(f64, String),
    Bool(bool),
    Text(&'a str),
}

/// An adapter that serialises tree nodes into a text format (XML, JSON, etc.).
///
/// The tree walk categorises node semantics once and emits specific events;
/// format adapters are pure renderers that do not re-inspect [`crate::node::Value`].
pub trait FormatAdapter {
    /// Called when starting a directory/property container node.
    fn begin_property(&mut self, name: &str);

    /// Called when ending a directory/property container node.
    fn end_property(&mut self, name: &str);

    /// Called when starting a canvas container node.
    fn begin_canvas(&mut self, name: &str, width: i32, height: i32);

    /// Called when ending a canvas container node.
    fn end_canvas(&mut self, name: &str);

    /// Called to emit a typed scalar value (numeric, boolean, string).
    fn write_scalar(&mut self, name: &str, tag: &'static str, val: &ScalarValue);

    /// Called to emit a UOL reference node.
    fn write_uol(&mut self, name: &str, target: &str);

    /// Called to emit a 2D integer vector node.
    fn write_vector(&mut self, name: &str, x: i32, y: i32);

    /// Called to emit a convex polygon node.
    fn write_convex(&mut self, name: &str, points: &[Vec2]);

    /// Called to emit a sound node.
    fn write_sound(&mut self, name: &str);

    /// Called to emit an opaque payload node (`raw` or `video`).
    fn write_blob(&mut self, name: &str, kind: &'static str);

    /// Called for a node that has neither children nor a value (null node).
    fn write_null(&mut self, name: &str);
}

/// A no-op format adapter used when serialization is skipped (e.g. `--only-assets`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NullAdapter;

impl FormatAdapter for NullAdapter {
    fn begin_property(&mut self, _name: &str) {}
    fn end_property(&mut self, _name: &str) {}
    fn begin_canvas(&mut self, _name: &str, _width: i32, _height: i32) {}
    fn end_canvas(&mut self, _name: &str) {}
    fn write_scalar(&mut self, _name: &str, _tag: &'static str, _val: &ScalarValue) {}
    fn write_uol(&mut self, _name: &str, _target: &str) {}
    fn write_vector(&mut self, _name: &str, _x: i32, _y: i32) {}
    fn write_convex(&mut self, _name: &str, _points: &[Vec2]) {}
    fn write_sound(&mut self, _name: &str) {}
    fn write_blob(&mut self, _name: &str, _kind: &'static str) {}
    fn write_null(&mut self, _name: &str) {}
}
