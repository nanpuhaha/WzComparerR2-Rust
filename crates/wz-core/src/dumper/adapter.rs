use crate::node::Value;

/// An adapter that serialises tree nodes into a text format (XML, JSON, etc.).
///
/// Nodes are visited in document order. A node begins with either
/// [`begin_property`](Self::begin_property) (for directory/property nodes) or
/// [`write_value`](Self::write_value) (for leaf nodes with values). Children
/// are visited in order, and then [`end_node`](Self::end_node) is called.
pub trait FormatAdapter {
    /// Called when starting a directory/property container node.
    fn begin_property(&mut self, name: &str);

    /// Called to emit a typed leaf value.
    fn write_value(&mut self, name: &str, value: &Value);

    /// Called for a node that has neither children nor a value (null node).
    fn write_null(&mut self, name: &str);

    /// Called when finishing a node (whether property or value).
    fn end_node(&mut self, is_property: bool, value: Option<&Value>);
}
