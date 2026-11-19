//! Unified parallel media export pipeline supporting GIF, WebP, MP4, and Spritesheet formats.

use super::gif::{GifEncoder, GifFrame};
use super::mp4::{Mp4Encoder, Mp4Frame};
use super::spritesheet::{SpritesheetInputFrame, SpritesheetPacker};
use super::webp::{WebpEncoder, WebpFrame};
use crate::error::{RenderError, Result};

/// Target media format for export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Gif,
    Webp,
    Mp4,
    Spritesheet,
}

impl std::str::FromStr for ExportFormat {
    type Err = RenderError;

    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "gif" => Ok(Self::Gif),
            "webp" => Ok(Self::Webp),
            "mp4" => Ok(Self::Mp4),
            "spritesheet" | "sheet" => Ok(Self::Spritesheet),
            other => Err(RenderError::ExportError(format!(
                "unsupported export format: {other}"
            ))),
        }
    }
}

/// A generic input frame for the export pipeline.
#[derive(Debug, Clone)]
pub struct ExportFrame {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba_pixels: Vec<u8>,
    pub delay_ms: u32,
}

impl ExportFrame {
    pub fn new(
        name: impl Into<String>,
        width: u32,
        height: u32,
        rgba_pixels: Vec<u8>,
        delay_ms: u32,
    ) -> Self {
        Self {
            name: name.into(),
            width,
            height,
            rgba_pixels,
            delay_ms,
        }
    }
}

/// Options configuring the export output.
#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub fps: u32,
    pub loop_count: u16,
    pub scale: f32,
    pub trim_transparent: bool,
    pub padding: u32,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Gif,
            fps: 30,
            loop_count: 0,
            scale: 1.0,
            trim_transparent: true,
            padding: 2,
        }
    }
}

/// Exported artifact payload containing raw bytes and optional metadata.
#[derive(Debug, Clone)]
pub struct ExportOutput {
    pub data: Vec<u8>,
    pub metadata: Option<String>,
    pub mime_type: &'static str,
    pub width: u32,
    pub height: u32,
}

/// High-speed media exporter.
pub struct MediaExporter;

impl MediaExporter {
    /// Export animated frames according to the specified options.
    pub fn export(frames: &[ExportFrame], options: &ExportOptions) -> Result<ExportOutput> {
        if frames.is_empty() {
            return Err(RenderError::ExportError(
                "cannot export empty frame sequence".into(),
            ));
        }

        let first = &frames[0];
        let width = first.width;
        let height = first.height;

        match options.format {
            ExportFormat::Gif => {
                let gif_frames: Vec<GifFrame> = frames
                    .iter()
                    .map(|f| GifFrame::new(f.width, f.height, f.rgba_pixels.clone(), f.delay_ms))
                    .collect();

                let encoder = GifEncoder::new(width, height, options.loop_count);
                let data = encoder.encode(&gif_frames)?;

                Ok(ExportOutput {
                    data,
                    metadata: None,
                    mime_type: "image/gif",
                    width,
                    height,
                })
            }
            ExportFormat::Webp => {
                let webp_frames: Vec<WebpFrame> = frames
                    .iter()
                    .map(|f| WebpFrame::new(f.width, f.height, f.rgba_pixels.clone(), f.delay_ms))
                    .collect();

                let encoder = WebpEncoder::new(width, height, options.loop_count);
                let data = encoder.encode(&webp_frames)?;

                Ok(ExportOutput {
                    data,
                    metadata: None,
                    mime_type: "image/webp",
                    width,
                    height,
                })
            }
            ExportFormat::Mp4 => {
                let mp4_frames: Vec<Mp4Frame> = frames
                    .iter()
                    .map(|f| Mp4Frame::new(f.width, f.height, f.rgba_pixels.clone(), f.delay_ms))
                    .collect();

                let encoder = Mp4Encoder::new(width, height, options.fps);
                let data = encoder.encode(&mp4_frames)?;

                Ok(ExportOutput {
                    data,
                    metadata: None,
                    mime_type: "video/mp4",
                    width,
                    height,
                })
            }
            ExportFormat::Spritesheet => {
                let sheet_frames: Vec<SpritesheetInputFrame> = frames
                    .iter()
                    .map(|f| SpritesheetInputFrame {
                        name: f.name.clone(),
                        width: f.width,
                        height: f.height,
                        rgba_pixels: f.rgba_pixels.clone(),
                        delay_ms: f.delay_ms,
                    })
                    .collect();

                let packer = SpritesheetPacker::new(options.padding, options.trim_transparent);
                let result = packer.pack(&sheet_frames, "spritesheet.png")?;

                Ok(ExportOutput {
                    data: result.png_bytes,
                    metadata: Some(result.json_metadata),
                    mime_type: "image/png",
                    width: result.atlas_width,
                    height: result.atlas_height,
                })
            }
        }
    }
}
