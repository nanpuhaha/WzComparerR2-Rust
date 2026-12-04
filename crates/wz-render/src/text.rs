//! OS-independent text layout and glyph rendering using `cosmic-text`.

use std::collections::HashMap;

use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent,
};

use crate::atlas::{AtlasRegion, TextureAtlas};
use crate::batch::SpriteBatch;
use crate::error::Result;
use crate::origin::QuadBounds;

/// Cached glyph entry stored in the texture atlas.
#[derive(Debug, Clone, Copy)]
pub struct CachedGlyph {
    pub region: AtlasRegion,
    pub left: i32,
    pub top: i32,
}

/// Text formatting and layout configuration.
#[derive(Debug, Clone)]
pub struct TextOptions {
    pub font_size: f32,
    pub line_height: f32,
    pub max_width: Option<f32>,
    pub color: [f32; 4],
}

impl Default for TextOptions {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            line_height: 18.0,
            max_width: None,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

/// Text metrics reporting the dimensions of laid-out text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub line_count: usize,
}

/// Text renderer backed by `cosmic-text` and integrated with `TextureAtlas` & `SpriteBatch`.
pub struct TextRenderer {
    font_system: FontSystem,
    swash_cache: SwashCache,
    glyph_cache: HashMap<CacheKey, CachedGlyph>,
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextRenderer {
    /// Create a new text renderer.
    pub fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            glyph_cache: HashMap::new(),
        }
    }

    /// Access the underlying `FontSystem` to load custom fonts or inspect system fonts.
    pub fn font_system_mut(&mut self) -> &mut FontSystem {
        &mut self.font_system
    }

    /// Measure the width, height, and line count of a string without rendering.
    pub fn measure(&mut self, text: &str, options: &TextOptions) -> TextMetrics {
        let metrics = Metrics::new(options.font_size, options.line_height);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_size(&mut self.font_system, options.max_width, None);
        buffer.set_text(
            &mut self.font_system,
            text,
            Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut max_w = 0.0f32;
        let mut line_count = 0;

        for run in buffer.layout_runs() {
            line_count += 1;
            if run.line_w > max_w {
                max_w = run.line_w;
            }
        }

        let height = (line_count as f32) * options.line_height;
        TextMetrics {
            width: max_w,
            height,
            line_count,
        }
    }

    /// Layout text and queue glyph quads into a `SpriteBatch`, rasterizing new glyphs into `TextureAtlas`.
    pub fn queue_text(
        &mut self,
        text: &str,
        origin_pos: [f32; 2],
        options: &TextOptions,
        batch: &mut SpriteBatch,
        atlas: &mut TextureAtlas,
        queue: &wgpu::Queue,
    ) -> Result<TextMetrics> {
        let metrics = Metrics::new(options.font_size, options.line_height);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_size(&mut self.font_system, options.max_width, None);
        buffer.set_text(
            &mut self.font_system,
            text,
            Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut max_w = 0.0f32;
        let mut line_count = 0;

        for run in buffer.layout_runs() {
            line_count += 1;
            if run.line_w > max_w {
                max_w = run.line_w;
            }

            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((origin_pos[0], origin_pos[1]), 1.0);
                let cache_key = physical.cache_key;

                // Ensure glyph is in the atlas
                if !self.glyph_cache.contains_key(&cache_key) {
                    if let Some(image) = self
                        .swash_cache
                        .get_image_uncached(&mut self.font_system, cache_key)
                    {
                        let width = image.placement.width;
                        let height = image.placement.height;

                        if width > 0 && height > 0 {
                            let mut rgba = Vec::with_capacity((width * height * 4) as usize);
                            match image.content {
                                SwashContent::Mask => {
                                    for &alpha in &image.data {
                                        rgba.extend_from_slice(&[255, 255, 255, alpha]);
                                    }
                                }
                                SwashContent::Color => {
                                    rgba.extend_from_slice(&image.data);
                                }
                                SwashContent::SubpixelMask => {
                                    for chunk in image.data.as_chunks::<3>().0 {
                                        let alpha =
                                            ((chunk[0] as u16 + chunk[1] as u16 + chunk[2] as u16)
                                                / 3)
                                                as u8;
                                        rgba.extend_from_slice(&[255, 255, 255, alpha]);
                                    }
                                }
                            }

                            let region = atlas.allocate_and_upload(queue, width, height, &rgba)?;
                            self.glyph_cache.insert(
                                cache_key,
                                CachedGlyph {
                                    region,
                                    left: image.placement.left,
                                    top: image.placement.top,
                                },
                            );
                        }
                    }
                }

                // If cached and visible, add quad to sprite batch
                if let Some(cached) = self.glyph_cache.get(&cache_key) {
                    let gx = (physical.x + cached.left) as f32;
                    let gy = (origin_pos[1] + run.line_y - cached.top as f32).round();
                    let gw = cached.region.width as f32;
                    let gh = cached.region.height as f32;

                    let bounds = QuadBounds::new(gx, gy, gx + gw, gy + gh);
                    batch.draw_sprite(
                        bounds,
                        cached.region.uv_min,
                        cached.region.uv_max,
                        false,
                        false,
                        options.color,
                    );
                }
            }
        }

        let height = (line_count as f32) * options.line_height;
        Ok(TextMetrics {
            width: max_w,
            height,
            line_count,
        })
    }

    /// Clear the glyph cache (call if atlas was cleared).
    pub fn clear_cache(&mut self) {
        self.glyph_cache.clear();
    }
}
