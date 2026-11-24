//! JSON serialization and deserialization for WZ diff results.

use crate::node_diff::WzDiffResult;

/// Serialize a [`WzDiffResult`] into a compact JSON string.
pub fn to_json(result: &WzDiffResult) -> Result<String, serde_json::Error> {
    serde_json::to_string(result)
}

/// Serialize a [`WzDiffResult`] into a pretty-printed, indented JSON string.
pub fn to_json_pretty(result: &WzDiffResult) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(result)
}

/// Deserialize a [`WzDiffResult`] from a JSON string.
pub fn from_json(json_str: &str) -> Result<WzDiffResult, serde_json::Error> {
    serde_json::from_str(json_str)
}
