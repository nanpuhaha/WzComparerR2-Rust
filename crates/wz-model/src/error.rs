//! Error types for the `wz-model` crate.

use thiserror::Error;

/// Result alias for model operations.
pub type Result<T> = std::result::Result<T, ModelError>;

/// Errors that can occur during domain model parsing, link resolution, and entity extraction.
#[derive(Debug, Error)]
pub enum ModelError {
    /// A required node or path was not found in the property tree.
    #[error("Node not found: {path}")]
    NodeNotFound { path: String },

    /// Cyclic link reference detected while resolving UOL, _inlink, or _outlink.
    #[error("Cyclic link reference detected at path: {path}")]
    CyclicLink { path: String },

    /// Unexpected node value type.
    #[error("Invalid node type: expected {expected}, found {found}")]
    InvalidNodeType {
        expected: &'static str,
        found: &'static str,
    },

    /// Corrupted or invalid property value in domain model.
    #[error("Invalid data: {message}")]
    InvalidData { message: String },

    /// Underlying wz-core container or reader error.
    #[error("wz-core error: {0}")]
    Core(#[from] wz_core::Error),
}
