use thiserror::Error;

#[derive(Debug, Error)]
pub enum MapError {
    #[error("WZ core error: {0}")]
    Core(#[from] wz_core::Error),

    #[error("PNG encoding error: {0}")]
    Png(#[from] png::EncodingError),

    #[error("Map node not found: {0}")]
    MapNotFound(String),

    #[error("Invalid map property: {0}")]
    InvalidProperty(String),

    #[error("Failed to decode canvas: {0}")]
    CanvasDecodeFailed(String),

    #[error("Asset not found: {0}")]
    AssetNotFound(String),

    #[error("Render error: {0}")]
    Render(#[from] wz_render::error::RenderError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, MapError>;
