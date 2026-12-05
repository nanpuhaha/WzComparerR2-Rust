//! High-speed parallel 2D spritesheet packer and metadata exporter.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::{RenderError, Result};
use crate::headless::OffscreenTarget;

/// Single input frame to be packed into the spritesheet.
#[derive(Debug, Clone)]
pub struct SpritesheetInputFrame {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba_pixels: Vec<u8>,
    pub delay_ms: u32,
}

/// JSON metadata definition for individual packed frame.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PackedFrameRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PackedFrameMeta {
    pub filename: String,
    pub frame: PackedFrameRect,
    pub rotated: bool,
    pub trimmed: bool,
    #[serde(rename = "spriteSourceSize")]
    pub sprite_source_size: PackedFrameRect,
    #[serde(rename = "sourceSize")]
    pub source_size: PackedFrameSize,
    pub duration: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PackedFrameSize {
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpritesheetMeta {
    pub app: String,
    pub version: String,
    pub image: String,
    pub format: String,
    pub size: PackedFrameSize,
    pub scale: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpritesheetData {
    pub frames: Vec<PackedFrameMeta>,
    pub meta: SpritesheetMeta,
}

/// Result of spritesheet generation.
pub struct SpritesheetResult {
    pub png_bytes: Vec<u8>,
    pub json_metadata: String,
    pub atlas_width: u32,
    pub atlas_height: u32,
}

/// 2D Shelf bin packer for packing multiple frames into a compact atlas.
pub struct SpritesheetPacker {
    padding: u32,
    max_dimension: u32,
    trim_transparent: bool,
}

impl Default for SpritesheetPacker {
    fn default() -> Self {
        Self {
            padding: 2,
            max_dimension: 4096,
            trim_transparent: true,
        }
    }
}

impl SpritesheetPacker {
    pub fn new(padding: u32, trim_transparent: bool) -> Self {
        Self {
            padding,
            max_dimension: 4096,
            trim_transparent,
        }
    }

    /// Pack a sequence of frames into a single spritesheet image and metadata JSON in parallel.
    pub fn pack(
        &self,
        frames: &[SpritesheetInputFrame],
        image_name: &str,
    ) -> Result<SpritesheetResult> {
        if frames.is_empty() {
            return Err(RenderError::ExportError(
                "no frames to pack into spritesheet".into(),
            ));
        }

        // 1. Parallel bounding box trim
        let processed_frames: Vec<TrimmedFrame> = frames
            .par_iter()
            .map(|f| {
                if self.trim_transparent {
                    compute_trimmed_frame(f)
                } else {
                    TrimmedFrame {
                        name: f.name.clone(),
                        orig_w: f.width,
                        orig_h: f.height,
                        trim_x: 0,
                        trim_y: 0,
                        crop_w: f.width,
                        crop_h: f.height,
                        cropped_rgba: f.rgba_pixels.clone(),
                        delay_ms: f.delay_ms,
                    }
                }
            })
            .collect();

        // 2. Shelf Bin Packing: sort descending by height
        let mut sorted_indices: Vec<usize> = (0..processed_frames.len()).collect();
        sorted_indices.sort_by_key(|&idx| std::cmp::Reverse(processed_frames[idx].crop_h));

        // Estimate atlas dimension
        let total_area: u64 = processed_frames
            .iter()
            .map(|f| (f.crop_w + self.padding) as u64 * (f.crop_h + self.padding) as u64)
            .sum();
        let min_dim = (total_area as f64).sqrt().ceil() as u32;
        let atlas_width = min_dim.next_power_of_two().max(128).min(self.max_dimension);

        let mut placements = vec![(0u32, 0u32); processed_frames.len()];
        let mut current_x = self.padding;
        let mut current_y = self.padding;
        let mut row_height = 0u32;
        let mut max_used_y = 0u32;

        for &idx in &sorted_indices {
            let f = &processed_frames[idx];
            let item_w = f.crop_w + self.padding;
            let item_h = f.crop_h + self.padding;

            if current_x + item_w > atlas_width {
                // Next shelf row
                current_x = self.padding;
                current_y += row_height;
                row_height = 0;
            }

            placements[idx] = (current_x, current_y);
            current_x += item_w;
            row_height = row_height.max(item_h);
            max_used_y = max_used_y.max(current_y + f.crop_h);
        }

        let atlas_height = (max_used_y + self.padding)
            .next_power_of_two()
            .max(128)
            .min(self.max_dimension);

        // 3. Blit cropped pixels into the master atlas buffer
        let mut atlas_rgba = vec![0u8; (atlas_width * atlas_height * 4) as usize];

        for (idx, f) in processed_frames.iter().enumerate() {
            let (px, py) = placements[idx];
            for row in 0..f.crop_h {
                let src_start = (row * f.crop_w * 4) as usize;
                let src_end = src_start + (f.crop_w * 4) as usize;
                let dst_start = (((py + row) * atlas_width + px) * 4) as usize;
                let dst_end = dst_start + (f.crop_w * 4) as usize;

                if dst_end <= atlas_rgba.len() && src_end <= f.cropped_rgba.len() {
                    atlas_rgba[dst_start..dst_end]
                        .copy_from_slice(&f.cropped_rgba[src_start..src_end]);
                }
            }
        }

        // 4. Encode master atlas to PNG
        let png_bytes = OffscreenTarget::encode_to_png(atlas_width, atlas_height, &atlas_rgba)?;

        // 5. Construct JSON metadata
        let mut meta_frames = Vec::with_capacity(processed_frames.len());
        for (idx, f) in processed_frames.iter().enumerate() {
            let (px, py) = placements[idx];
            meta_frames.push(PackedFrameMeta {
                filename: f.name.clone(),
                frame: PackedFrameRect {
                    x: px,
                    y: py,
                    w: f.crop_w,
                    h: f.crop_h,
                },
                rotated: false,
                trimmed: f.trim_x > 0 || f.trim_y > 0 || f.crop_w < f.orig_w || f.crop_h < f.orig_h,
                sprite_source_size: PackedFrameRect {
                    x: f.trim_x,
                    y: f.trim_y,
                    w: f.crop_w,
                    h: f.crop_h,
                },
                source_size: PackedFrameSize {
                    w: f.orig_w,
                    h: f.orig_h,
                },
                duration: f.delay_ms,
            });
        }

        let spritesheet_data = SpritesheetData {
            frames: meta_frames,
            meta: SpritesheetMeta {
                app: "WzComparerR2-Rust".into(),
                version: "0.1.0".into(),
                image: image_name.to_string(),
                format: "RGBA8888".into(),
                size: PackedFrameSize {
                    w: atlas_width,
                    h: atlas_height,
                },
                scale: 1.0,
            },
        };

        let json_metadata = serde_json::to_string_pretty(&spritesheet_data)?;

        Ok(SpritesheetResult {
            png_bytes,
            json_metadata,
            atlas_width,
            atlas_height,
        })
    }
}

struct TrimmedFrame {
    name: String,
    orig_w: u32,
    orig_h: u32,
    trim_x: u32,
    trim_y: u32,
    crop_w: u32,
    crop_h: u32,
    cropped_rgba: Vec<u8>,
    delay_ms: u32,
}

fn compute_trimmed_frame(frame: &SpritesheetInputFrame) -> TrimmedFrame {
    let w = frame.width;
    let h = frame.height;
    if w == 0 || h == 0 || frame.rgba_pixels.is_empty() {
        return TrimmedFrame {
            name: frame.name.clone(),
            orig_w: w,
            orig_h: h,
            trim_x: 0,
            trim_y: 0,
            crop_w: 1,
            crop_h: 1,
            cropped_rgba: vec![0u8; 4],
            delay_ms: frame.delay_ms,
        };
    }

    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut has_opaque = false;

    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4 + 3) as usize;
            if idx < frame.rgba_pixels.len() && frame.rgba_pixels[idx] > 5 {
                has_opaque = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }

    if !has_opaque {
        return TrimmedFrame {
            name: frame.name.clone(),
            orig_w: w,
            orig_h: h,
            trim_x: 0,
            trim_y: 0,
            crop_w: 1,
            crop_h: 1,
            cropped_rgba: vec![0u8; 4],
            delay_ms: frame.delay_ms,
        };
    }

    let crop_w = max_x - min_x + 1;
    let crop_h = max_y - min_y + 1;
    let mut cropped_rgba = Vec::with_capacity((crop_w * crop_h * 4) as usize);

    for y in min_y..=max_y {
        let src_start = ((y * w + min_x) * 4) as usize;
        let src_end = src_start + (crop_w * 4) as usize;
        if src_end <= frame.rgba_pixels.len() {
            cropped_rgba.extend_from_slice(&frame.rgba_pixels[src_start..src_end]);
        }
    }

    TrimmedFrame {
        name: frame.name.clone(),
        orig_w: w,
        orig_h: h,
        trim_x: min_x,
        trim_y: min_y,
        crop_w,
        crop_h,
        cropped_rgba,
        delay_ms: frame.delay_ms,
    }
}
