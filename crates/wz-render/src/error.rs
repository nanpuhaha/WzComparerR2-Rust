//! Error types for `wz-render`.

use thiserror::Error;

/// Errors that can occur during 2D sprite and text rendering.
#[derive(Debug, Error)]
pub enum RenderError {
    /// Failed to request or initialize a WGPU adapter or device.
    #[error("WGPU device initialization failed: {0}")]
    DeviceInitFailed(String),

    /// Error from WGPU core operations.
    #[error("WGPU error: {0}")]
    Wgpu(#[from] wgpu::Error),

    /// Texture atlas has run out of space for the requested allocation.
    #[error(
        "texture atlas out of space: requested {requested_width}x{requested_height}, atlas size is {atlas_size}x{atlas_size}"
    )]
    AtlasFull {
        requested_width: u32,
        requested_height: u32,
        atlas_size: u32,
    },

    /// Invalid dimension for texture or viewport.
    #[error("invalid dimensions: {width}x{height}")]
    InvalidDimensions { width: u32, height: u32 },

    /// Headless pixel buffer readback failed.
    #[error("pixel readback failed: {0}")]
    ReadbackFailed(String),

    /// Text shaping or font rendering error.
    #[error("text layout error: {0}")]
    TextError(String),

    /// Animation clip contains no frames or invalid duration.
    #[error("invalid animation: {0}")]
    InvalidAnimation(String),

    /// PNG encoding error.
    #[error("PNG encoding error: {0}")]
    PngError(String),

    /// Spine 2D runtime or parsing error.
    #[error("Spine error: {0}")]
    SpineError(String),

    /// Media export error (GIF/WebP/MP4/Spritesheet).
    #[error("Media export error: {0}")]
    ExportError(String),

    /// JSON serialization/deserialization error.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// IO error.
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// Error from WZ core.
    #[error("wz-core error: {0}")]
    Core(#[from] wz_core::Error),

    /// Error from WZ model domain layer.
    #[error("wz-model error: {0}")]
    Model(#[from] wz_model::ModelError),
}

/// Convenience alias for results in `wz-render`.
pub type Result<T> = std::result::Result<T, RenderError>;
