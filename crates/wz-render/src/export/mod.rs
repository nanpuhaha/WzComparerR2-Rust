//! High-speed media export engine (GIF, WebP, MP4, Spritesheet).

pub mod gif;
pub mod mp4;
pub mod pipeline;
pub mod spritesheet;
pub mod webp;

pub use gif::{GifEncoder, GifFrame};
pub use mp4::{Mp4Encoder, Mp4Frame};
pub use pipeline::{ExportFormat, ExportFrame, ExportOptions, ExportOutput, MediaExporter};
pub use spritesheet::{
    PackedFrameMeta, PackedFrameRect, PackedFrameSize, SpritesheetData, SpritesheetInputFrame,
    SpritesheetMeta, SpritesheetPacker, SpritesheetResult,
};
pub use webp::{WebpEncoder, WebpFrame};
