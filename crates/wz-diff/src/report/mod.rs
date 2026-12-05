//! Report formatters for diff results: Markdown and JSON.

pub mod json;
pub mod markdown;

pub use json::{from_json, to_json, to_json_pretty};
pub use markdown::format_markdown;
