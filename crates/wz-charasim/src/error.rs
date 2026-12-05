//! Error types for the `wz-charasim` crate.

use thiserror::Error;

/// Result alias for `wz-charasim` operations.
pub type Result<T> = std::result::Result<T, CharasimError>;

/// Errors that can occur during avatar simulation, mix dye blending, or tooltip generation.
#[derive(Debug, Error)]
pub enum CharasimError {
    /// Failure during WZ data extraction or parsing.
    #[error("Invalid or malformed data: {message}")]
    InvalidData { message: String },

    /// Requested node, frame, or part was not found.
    #[error("Not found: {message}")]
    NotFound { message: String },

    /// Mix dye color blending error.
    #[error("Mix dye error: {message}")]
    MixDye { message: String },

    /// Avatar assembly or anchor alignment error.
    #[error("Avatar assembly error: {message}")]
    Assembly { message: String },

    /// Image compositing or PNG encoding error.
    #[error("Compositor error: {message}")]
    Compositor { message: String },

    /// Tooltip construction error.
    #[error("Tooltip error: {message}")]
    Tooltip { message: String },

    /// Lower-level `wz-core` error.
    #[error("Core WZ error: {0}")]
    Core(#[from] wz_core::Error),

    /// Domain model error from `wz-model`.
    #[error("Model error: {0}")]
    Model(#[from] wz_model::ModelError),

    /// JSON serialization / deserialization error.
    #[cfg(feature = "serde")]
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// PNG encoding error.
    #[error("PNG encoding error: {0}")]
    Png(#[from] png::EncodingError),
}

impl CharasimError {
    /// Convenience helper for creating `InvalidData` variant.
    pub fn invalid<S: Into<String>>(msg: S) -> Self {
        Self::InvalidData {
            message: msg.into(),
        }
    }

    /// Convenience helper for creating `NotFound` variant.
    pub fn not_found<S: Into<String>>(msg: S) -> Self {
        Self::NotFound {
            message: msg.into(),
        }
    }

    /// Convenience helper for creating `MixDye` variant.
    pub fn mix_dye<S: Into<String>>(msg: S) -> Self {
        Self::MixDye {
            message: msg.into(),
        }
    }

    /// Convenience helper for creating `Assembly` variant.
    pub fn assembly<S: Into<String>>(msg: S) -> Self {
        Self::Assembly {
            message: msg.into(),
        }
    }
}
