//! In-game 9-slice visual tooltip renderer and software graphic blitter powered by `cosmic-text`.
//!
//! Renders authentic MapleStory style item, gear, and skill tooltips as high-definition
//! 32-bit RGBA bitmaps with 9-slice borders, Starforce stars, potential rank banners,
//! icon borders, and crisp CJK typography. Completely decoupled from OS windowing and GPU APIs.

use png::Encoder;
use std::cell::RefCell;
use std::path::Path;

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight,
};

use super::data::{PotentialGrade, TooltipData, TooltipTextSegment};
use crate::error::{CharasimError, Result};

/// A fully rendered 32-bit RGBA tooltip bitmap buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooltipRenderedImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Raw RGBA8 pixel bytes (length = width * height * 4).
    pub rgba: Vec<u8>,
}

impl TooltipRenderedImage {
    /// Create a blank image buffer initialized to transparent black.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; (width * height * 4) as usize],
        }
    }

    /// Create an image buffer filled with a solid color.
    pub fn filled(width: u32, height: u32, color: [u8; 4]) -> Self {
        let mut img = Self::new(width, height);
        for chunk in img.rgba.as_chunks_mut::<4>().0 {
            chunk.copy_from_slice(&color);
        }
        img
    }

    /// Read pixel at `(x, y)`. Returns `[0, 0, 0, 0]` if out of bounds.
    #[inline]
    pub fn get_pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let idx = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[idx],
            self.rgba[idx + 1],
            self.rgba[idx + 2],
            self.rgba[idx + 3],
        ]
    }

    /// Set pixel directly at `(x, y)` without blending.
    #[inline]
    pub fn set_pixel(&mut self, x: u32, y: u32, color: [u8; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = ((y * self.width + x) * 4) as usize;
        self.rgba[idx..idx + 4].copy_from_slice(&color);
    }

    /// Blend pixel at `(x, y)` using standard Alpha Over compositing.
    #[inline]
    pub fn blend_pixel(&mut self, x: u32, y: u32, src: [u8; 4]) {
        if x >= self.width || y >= self.height || src[3] == 0 {
            return;
        }
        if src[3] == 255 {
            self.set_pixel(x, y, src);
            return;
        }

        let idx = ((y * self.width + x) * 4) as usize;
        let dst_r = self.rgba[idx] as u32;
        let dst_g = self.rgba[idx + 1] as u32;
        let dst_b = self.rgba[idx + 2] as u32;
        let dst_a = self.rgba[idx + 3] as u32;

        let src_r = src[0] as u32;
        let src_g = src[1] as u32;
        let src_b = src[2] as u32;
        let src_a = src[3] as u32;

        let out_a = src_a + (dst_a * (255 - src_a)) / 255;
        if out_a == 0 {
            self.rgba[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            return;
        }

        let out_r = ((src_r * src_a + dst_r * dst_a * (255 - src_a) / 255) / out_a).min(255) as u8;
        let out_g = ((src_g * src_a + dst_g * dst_a * (255 - src_a) / 255) / out_a).min(255) as u8;
        let out_b = ((src_b * src_a + dst_b * dst_a * (255 - src_a) / 255) / out_a).min(255) as u8;

        self.rgba[idx] = out_r;
        self.rgba[idx + 1] = out_g;
        self.rgba[idx + 2] = out_b;
        self.rgba[idx + 3] = out_a.min(255) as u8;
    }

    /// Draw a filled rectangle with alpha blending.
    pub fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: [u8; 4]) {
        let x0 = x.max(0) as u32;
        let y0 = y.max(0) as u32;
        let x1 = ((x + w as i32).max(0) as u32).min(self.width);
        let y1 = ((y + h as i32).max(0) as u32).min(self.height);

        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_pixel(px, py, color);
            }
        }
    }

    /// Draw a hollow rectangle border.
    pub fn draw_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: [u8; 4]) {
        if w == 0 || h == 0 {
            return;
        }
        for px in 0..w {
            self.blend_pixel((x + px as i32).max(0) as u32, y.max(0) as u32, color);
            self.blend_pixel(
                (x + px as i32).max(0) as u32,
                (y + h as i32 - 1).max(0) as u32,
                color,
            );
        }
        for py in 0..h {
            self.blend_pixel(x.max(0) as u32, (y + py as i32).max(0) as u32, color);
            self.blend_pixel(
                (x + w as i32 - 1).max(0) as u32,
                (y + py as i32).max(0) as u32,
                color,
            );
        }
    }

    /// Draw a horizontal dashed separator line matching MapleStory tooltips.
    pub fn draw_horizontal_dashed_line(
        &mut self,
        x1: i32,
        x2: i32,
        y: i32,
        color: [u8; 4],
        dash_len: u32,
        gap_len: u32,
    ) {
        if y < 0 || y >= self.height as i32 {
            return;
        }
        let step = dash_len + gap_len;
        let mut cx = x1;
        while cx < x2 {
            for i in 0..dash_len {
                let px = cx + i as i32;
                if px >= x1 && px < x2 && px >= 0 && px < self.width as i32 {
                    self.blend_pixel(px as u32, y as u32, color);
                }
            }
            cx += step as i32;
        }
    }

    /// Blit another image buffer with alpha blending at `(dst_x, dst_y)`.
    pub fn blit(&mut self, src: &[u8], src_w: u32, src_h: u32, dst_x: i32, dst_y: i32) {
        for sy in 0..src_h {
            let dy = dst_y + sy as i32;
            if dy < 0 || dy >= self.height as i32 {
                continue;
            }
            for sx in 0..src_w {
                let dx = dst_x + sx as i32;
                if dx < 0 || dx >= self.width as i32 {
                    continue;
                }
                let s_idx = ((sy * src_w + sx) * 4) as usize;
                if s_idx + 3 < src.len() {
                    let pixel = [src[s_idx], src[s_idx + 1], src[s_idx + 2], src[s_idx + 3]];
                    self.blend_pixel(dx as u32, dy as u32, pixel);
                }
            }
        }
    }

    /// Draw an authentic 7x7 Starforce star (filled or empty).
    pub fn draw_star(&mut self, cx: i32, cy: i32, filled: bool) {
        self.draw_star_colored(cx, cy, filled, None);
    }

    /// Draw an authentic 7x7 Starforce star with optional custom color (e.g. Superior cyan/blue).
    pub fn draw_star_colored(
        &mut self,
        cx: i32,
        cy: i32,
        filled: bool,
        custom_color: Option<[u8; 4]>,
    ) {
        // 7x7 Starforce bitmap pattern
        let star_pattern: [[u8; 7]; 7] = [
            [0, 0, 0, 1, 0, 0, 0],
            [0, 0, 1, 1, 1, 0, 0],
            [1, 1, 1, 1, 1, 1, 1],
            [0, 1, 1, 1, 1, 1, 0],
            [0, 0, 1, 1, 1, 0, 0],
            [0, 1, 1, 0, 1, 1, 0],
            [1, 1, 0, 0, 0, 1, 1],
        ];

        let fg = if filled {
            custom_color.unwrap_or([255, 204, 0, 255]) // Gold / Yellow
        } else {
            [68, 68, 68, 255] // Dark Gray
        };
        let shadow = [20, 20, 20, 200];

        // Draw shadow first (1px offset)
        for (y, row) in star_pattern.iter().enumerate() {
            for (x, &val) in row.iter().enumerate() {
                if val == 1 {
                    self.blend_pixel(
                        (cx + x as i32 + 1).max(0) as u32,
                        (cy + y as i32 + 1).max(0) as u32,
                        shadow,
                    );
                }
            }
        }

        // Draw star foreground
        for (y, row) in star_pattern.iter().enumerate() {
            for (x, &val) in row.iter().enumerate() {
                if val == 1 {
                    self.blend_pixel(
                        (cx + x as i32).max(0) as u32,
                        (cy + y as i32).max(0) as u32,
                        fg,
                    );
                }
            }
        }
    }

    /// Encode this image into PNG byte format.
    pub fn to_png_bytes(&self) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        let mut encoder = Encoder::new(&mut buf, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);

        let mut writer = encoder
            .write_header()
            .map_err(|e| CharasimError::invalid(format!("Failed to write PNG header: {}", e)))?;

        writer
            .write_image_data(&self.rgba)
            .map_err(|e| CharasimError::invalid(format!("Failed to write PNG data: {}", e)))?;

        drop(writer);
        Ok(buf)
    }

    /// Save this rendered image directly to a file on disk.
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<()> {
        let bytes = self.to_png_bytes()?;
        std::fs::write(path, bytes)
            .map_err(|e| CharasimError::invalid(format!("Failed to save image file: {}", e)))
    }

    /// Copy this image directly to the OS system clipboard.
    #[cfg(feature = "clipboard")]
    pub fn copy_to_clipboard(&self) -> Result<()> {
        let mut cb = arboard::Clipboard::new()
            .map_err(|e| CharasimError::invalid(format!("Failed to access clipboard: {}", e)))?;

        let img_data = arboard::ImageData {
            width: self.width as usize,
            height: self.height as usize,
            bytes: std::borrow::Cow::Borrowed(&self.rgba),
        };

        cb.set_image(img_data)
            .map_err(|e| CharasimError::invalid(format!("Failed to set clipboard image: {}", e)))?;

        Ok(())
    }
}

/// 9-Slice in-game visual frame generator for MapleStory tooltips.
#[derive(Debug, Clone)]
pub struct TooltipNineSlice;

impl TooltipNineSlice {
    /// Render a procedural 9-slice frame with authentic dark gradient, rounded corners, and bevel borders.
    pub fn render_frame(width: u32, height: u32) -> TooltipRenderedImage {
        let mut img = TooltipRenderedImage::new(width, height);
        let corner_r = 5;

        // Dark gradient navy/charcoal background: [13, 16, 24, 238] -> [18, 22, 34, 245]
        for y in 0..height {
            let factor = y as f32 / height.max(1) as f32;
            let bg_r = (13.0 + factor * 5.0) as u8;
            let bg_g = (16.0 + factor * 6.0) as u8;
            let bg_b = (24.0 + factor * 10.0) as u8;
            let bg_a = 240;

            for x in 0..width {
                // Check rounded corners
                if (x < corner_r
                    && y < corner_r
                    && (corner_r - x).pow(2) + (corner_r - y).pow(2) > corner_r.pow(2))
                    || (x >= width - corner_r
                        && y < corner_r
                        && (x - (width - corner_r)).pow(2) + (corner_r - y).pow(2)
                            > corner_r.pow(2))
                    || (x < corner_r
                        && y >= height - corner_r
                        && (corner_r - x).pow(2) + (y - (height - corner_r)).pow(2)
                            > corner_r.pow(2))
                    || (x >= width - corner_r
                        && y >= height - corner_r
                        && (x - (width - corner_r)).pow(2) + (y - (height - corner_r)).pow(2)
                            > corner_r.pow(2))
                {
                    continue; // Skip outer corner pixels
                }

                img.set_pixel(x, y, [bg_r, bg_g, bg_b, bg_a]);
            }
        }

        // Draw outer bevel borders
        let border_light = [64, 72, 94, 255]; // Top / Left highlight
        let border_dark = [28, 32, 46, 255]; // Bottom / Right shadow
        let inner_line = [36, 42, 58, 255]; // 1px inner inset

        // Horizontal borders
        for x in corner_r..(width - corner_r) {
            img.set_pixel(x, 0, border_light);
            img.set_pixel(x, 1, inner_line);
            img.set_pixel(x, height - 1, border_dark);
        }

        // Vertical borders
        for y in corner_r..(height - corner_r) {
            img.set_pixel(0, y, border_light);
            img.set_pixel(1, y, inner_line);
            img.set_pixel(width - 1, y, border_dark);
        }

        img
    }
}

/// Find the best available CJK font family from the loaded system font database.
fn get_cjk_family<'a>(font_system: &FontSystem) -> Family<'a> {
    for candidate in [
        "Apple SD Gothic Neo",
        "Malgun Gothic",
        "맑은 고딕",
        "Noto Sans CJK KR",
        "Noto Sans KR",
        "NanumGothic",
        "NanumGothicCoding",
    ] {
        if font_system.db().faces().any(|f| {
            f.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(candidate) || name.contains(candidate))
        }) {
            return Family::Name(candidate);
        }
    }
    Family::SansSerif
}

/// Blit rasterized glyph image with alpha blending into target image.
fn blit_glyph(
    img: &mut TooltipRenderedImage,
    image: &cosmic_text::SwashImage,
    gx: i32,
    gy: i32,
    color: [u8; 4],
) {
    let w = image.placement.width;
    let h = image.placement.height;
    if w == 0 || h == 0 {
        return;
    }

    match image.content {
        SwashContent::Mask => {
            for row in 0..h {
                let dy = gy + row as i32;
                if dy < 0 || dy >= img.height as i32 {
                    continue;
                }
                for col in 0..w {
                    let dx = gx + col as i32;
                    if dx < 0 || dx >= img.width as i32 {
                        continue;
                    }
                    let alpha_mask = image.data[(row * w + col) as usize];
                    if alpha_mask == 0 {
                        continue;
                    }
                    let final_a = ((color[3] as u32 * alpha_mask as u32) / 255) as u8;
                    img.blend_pixel(
                        dx as u32,
                        dy as u32,
                        [color[0], color[1], color[2], final_a],
                    );
                }
            }
        }
        SwashContent::Color => {
            for row in 0..h {
                let dy = gy + row as i32;
                if dy < 0 || dy >= img.height as i32 {
                    continue;
                }
                for col in 0..w {
                    let dx = gx + col as i32;
                    if dx < 0 || dx >= img.width as i32 {
                        continue;
                    }
                    let idx = ((row * w + col) * 4) as usize;
                    if idx + 3 < image.data.len() {
                        let src_a = image.data[idx + 3];
                        if src_a == 0 {
                            continue;
                        }
                        let final_a = ((color[3] as u32 * src_a as u32) / 255) as u8;
                        img.blend_pixel(
                            dx as u32,
                            dy as u32,
                            [
                                image.data[idx],
                                image.data[idx + 1],
                                image.data[idx + 2],
                                final_a,
                            ],
                        );
                    }
                }
            }
        }
        SwashContent::SubpixelMask => {
            for row in 0..h {
                let dy = gy + row as i32;
                if dy < 0 || dy >= img.height as i32 {
                    continue;
                }
                for col in 0..w {
                    let dx = gx + col as i32;
                    if dx < 0 || dx >= img.width as i32 {
                        continue;
                    }
                    let idx = ((row * w + col) * 3) as usize;
                    if idx + 2 < image.data.len() {
                        let avg_a = ((image.data[idx] as u32
                            + image.data[idx + 1] as u32
                            + image.data[idx + 2] as u32)
                            / 3) as u8;
                        if avg_a == 0 {
                            continue;
                        }
                        let final_a = ((color[3] as u32 * avg_a as u32) / 255) as u8;
                        img.blend_pixel(
                            dx as u32,
                            dy as u32,
                            [color[0], color[1], color[2], final_a],
                        );
                    }
                }
            }
        }
    }
}

/// Style parameters for rendering a styled text run with `cosmic-text`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextRunStyle {
    pub font_size: f32,
    pub line_height: f32,
    pub color: [u8; 4],
    pub bold: bool,
    pub shadow: bool,
}

impl TextRunStyle {
    pub const fn new(
        font_size: f32,
        line_height: f32,
        color: [u8; 4],
        bold: bool,
        shadow: bool,
    ) -> Self {
        Self {
            font_size,
            line_height,
            color,
            bold,
            shadow,
        }
    }
}

/// In-game tooltip visual software renderer powered by `cosmic-text`.
pub struct TooltipVisualRenderer {
    /// Desired width of the tooltip canvas (default 290px).
    pub width: u32,
    font_system: RefCell<FontSystem>,
    swash_cache: RefCell<SwashCache>,
}

impl std::fmt::Debug for TooltipVisualRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TooltipVisualRenderer")
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

impl Default for TooltipVisualRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl TooltipVisualRenderer {
    /// Create a new renderer instance with default width (290px) and initialized `cosmic-text` engine.
    pub fn new() -> Self {
        Self {
            width: 290,
            font_system: RefCell::new(FontSystem::new()),
            swash_cache: RefCell::new(SwashCache::new()),
        }
    }

    /// Create a renderer instance with specific target width.
    pub fn with_width(width: u32) -> Self {
        let mut r = Self::new();
        r.width = width;
        r
    }

    /// Draw a styled text run using `cosmic-text` layout and glyph shaping.
    ///
    /// Returns the formatted width in pixels of the rendered text line.
    fn draw_text_run(
        &self,
        img: &mut TooltipRenderedImage,
        x: i32,
        y: i32,
        text: &str,
        style: TextRunStyle,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }

        let mut font_system = self.font_system.borrow_mut();
        let mut swash_cache = self.swash_cache.borrow_mut();

        let cjk_family = get_cjk_family(&font_system);
        let weight = if style.bold {
            Weight::BOLD
        } else {
            Weight::NORMAL
        };
        let attrs = Attrs::new().family(cjk_family).weight(weight);

        let metrics = Metrics::new(style.font_size, style.line_height);
        let mut buffer = Buffer::new(&mut font_system, metrics);
        buffer.set_text(&mut font_system, text, attrs, Shaping::Advanced);
        buffer.shape_until_scroll(&mut font_system, false);

        let mut max_w: f32 = 0.0;

        for run in buffer.layout_runs() {
            if run.line_w > max_w {
                max_w = run.line_w;
            }

            let baseline_y = y as f32 + run.line_y;

            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((x as f32, 0.0), 1.0);
                let cache_key = physical.cache_key;

                if let Some(image) = swash_cache.get_image_uncached(&mut font_system, cache_key) {
                    let w = image.placement.width;
                    let h = image.placement.height;
                    if w == 0 || h == 0 {
                        continue;
                    }

                    let gx = physical.x + image.placement.left;
                    let gy = (baseline_y - image.placement.top as f32).round() as i32;

                    // 1. Draw 1px drop shadow for crisp in-game readability
                    if style.shadow {
                        let shadow_color = [12, 14, 20, 210];
                        blit_glyph(img, &image, gx + 1, gy + 1, shadow_color);
                    }

                    // 2. Draw foreground glyph
                    blit_glyph(img, &image, gx, gy, style.color);
                }
            }
        }

        max_w
    }

    /// Draw a line composed of multiple styled `TooltipTextSegment` instances.
    fn draw_line_segments(
        &self,
        img: &mut TooltipRenderedImage,
        start_x: i32,
        y: i32,
        segments: &[TooltipTextSegment],
        font_size: f32,
        line_height: f32,
    ) {
        let mut cur_x = start_x;
        for seg in segments {
            if seg.text.is_empty() {
                continue;
            }
            let color = [seg.color.r, seg.color.g, seg.color.b, 255];
            let style = TextRunStyle::new(font_size, line_height, color, seg.bold, true);
            let width = self.draw_text_run(img, cur_x, y, &seg.text, style);
            cur_x += width.ceil() as i32;
        }
    }

    /// Render any `TooltipData` into an in-game 9-slice graphical image with CJK typography.
    pub fn render(&self, tooltip: &TooltipData) -> Result<TooltipRenderedImage> {
        let width = self.width.max(260);

        // Calculate total content height dynamically
        let mut total_height: u32 = 16; // Top padding

        // Starforce height
        if let Some(ref sf) = tooltip.starforce {
            if sf.max_stars > 0 {
                let rows = (sf.max_stars as u32).div_ceil(15);
                total_height += rows * 13 + 6;
            }
        }

        // Title and potential rank header
        total_height += 24;
        if tooltip.potential.is_some() {
            total_height += 18;
        }

        // Separator
        total_height += 10;

        // Requirements & Icon block
        total_height += 62;

        // Attribute Sections and lines
        for sec in &tooltip.sections {
            if sec.has_separator_above {
                total_height += 10;
            }
            if sec.title.is_some() {
                total_height += 18;
            }
            total_height += sec.lines.len() as u32 * 17 + 4;
        }

        // Potential lines
        if let Some(ref pot) = tooltip.potential {
            total_height += 12; // Separator
            total_height += 20; // Grade title
            total_height += pot.lines.len() as u32 * 17 + 4;
        }

        // Additional potential lines
        if let Some(ref add_pot) = tooltip.additional_potential {
            total_height += 12;
            total_height += 20;
            total_height += add_pot.lines.len() as u32 * 17 + 4;
        }

        // Soul Weapon
        if let Some(ref _soul) = tooltip.soul_weapon {
            total_height += 12;
            total_height += 36;
        }

        // Description
        if tooltip.desc.is_some() {
            total_height += 12;
            total_height += 28;
        }

        total_height += 18; // Bottom padding
        total_height = total_height.max(120);

        // Generate 9-slice frame
        let mut img = TooltipNineSlice::render_frame(width, total_height);
        let mut cur_y = 14;

        // 1. Render Starforce stars
        if let Some(ref sf) = tooltip.starforce {
            if sf.max_stars > 0 {
                let star_w = 8;
                let group_gap = 4;
                let rows = (sf.max_stars as u32).div_ceil(15);

                for r in 0..rows {
                    let row_start_idx = r * 15;
                    let row_stars = (sf.max_stars as u32 - row_start_idx).min(15);
                    let row_w =
                        row_stars * star_w + ((row_stars.saturating_sub(1)) / 5) * group_gap;
                    let start_x = ((width - row_w) / 2) as i32;

                    for i in 0..row_stars {
                        let global_idx = row_start_idx + i;
                        let group = i / 5;
                        let sx = start_x
                            + (i as i32 * star_w as i32)
                            + (group as i32 * group_gap as i32);
                        let filled = global_idx < sf.stars as u32;

                        let custom_color = if sf.is_superior {
                            Some([102, 187, 255, 255]) // Superior cyan/blue star
                        } else {
                            None
                        };
                        img.draw_star_colored(sx, cur_y as i32, filled, custom_color);
                    }
                    cur_y += 13;
                }
                cur_y += 4;
            }
        }

        // 2. Render Title
        let title_color = [
            tooltip.title.color.r,
            tooltip.title.color.g,
            tooltip.title.color.b,
            255,
        ];
        let mut title_str = tooltip.title.name.clone();
        if tooltip.title.upgrade_count > 0 {
            title_str.push_str(&format!(" (+{})", tooltip.title.upgrade_count));
        }

        let title_x = 16;
        self.draw_text_run(
            &mut img,
            title_x,
            cur_y as i32,
            &title_str,
            TextRunStyle::new(14.0, 18.0, title_color, true, true),
        );
        cur_y += 20;

        // 3. Potential Grade Banner
        if let Some(ref pot) = tooltip.potential {
            let grade_str = match pot.grade {
                PotentialGrade::Rare => "(레어 아이템)",
                PotentialGrade::Epic => "(에픽 아이템)",
                PotentialGrade::Unique => "(유니크 아이템)",
                PotentialGrade::Legendary => "(레전드리 아이템)",
            };
            let gc = pot.grade.color();
            self.draw_text_run(
                &mut img,
                title_x,
                cur_y as i32,
                grade_str,
                TextRunStyle::new(12.0, 16.0, [gc.r, gc.g, gc.b, 255], true, true),
            );
            cur_y += 18;
        }

        // 4. Horizontal Separator
        img.draw_horizontal_dashed_line(
            12,
            (width - 12) as i32,
            cur_y as i32,
            [80, 88, 110, 255],
            3,
            2,
        );
        cur_y += 8;

        // 5. Requirements & Icon Slot Block
        let icon_box_x = 16;
        let icon_box_y = cur_y as i32;
        let icon_box_size = 44;

        // Draw icon slot background and border
        img.fill_rect(
            icon_box_x,
            icon_box_y,
            icon_box_size,
            icon_box_size,
            [20, 24, 35, 255],
        );
        img.draw_rect(
            icon_box_x,
            icon_box_y,
            icon_box_size,
            icon_box_size,
            [60, 68, 88, 255],
        );

        // Blit icon if available
        if let Some(ref icon_rgba) = tooltip.icon.rgba_data {
            if tooltip.icon.width > 0 && tooltip.icon.height > 0 {
                let ox = icon_box_x + ((icon_box_size - tooltip.icon.width) / 2) as i32;
                let oy = icon_box_y + ((icon_box_size - tooltip.icon.height) / 2) as i32;
                img.blit(icon_rgba, tooltip.icon.width, tooltip.icon.height, ox, oy);
            }
        }

        // Requirements text (to the right of icon box)
        let req_x = icon_box_x + icon_box_size as i32 + 12;
        if let Some(ref req) = tooltip.requirements {
            let req_lev_str = format!("REQ LEV : {}", req.req_level);
            self.draw_text_run(
                &mut img,
                req_x,
                icon_box_y,
                &req_lev_str,
                TextRunStyle::new(11.0, 14.0, [255, 255, 0, 255], true, true),
            );

            // Job abbreviation indicators (WAR MAG ARC THI PIR)
            let mut jx = req_x;
            let jobs_data = [
                ("WAR", req.jobs.warrior),
                ("MAG", req.jobs.magician),
                ("ARC", req.jobs.bowman),
                ("THI", req.jobs.thief),
                ("PIR", req.jobs.pirate),
            ];
            for (jname, active) in jobs_data {
                let color = if active {
                    [255, 170, 0, 255]
                } else {
                    [100, 100, 100, 255]
                };
                let w = self.draw_text_run(
                    &mut img,
                    jx,
                    icon_box_y + 14,
                    jname,
                    TextRunStyle::new(10.5, 14.0, color, active, true),
                );
                jx += w.ceil() as i32 + 5;
            }

            let stats_str = format!(
                "STR:{} DEX:{} INT:{} LUK:{}",
                req.req_str, req.req_dex, req.req_int, req.req_luk
            );
            self.draw_text_run(
                &mut img,
                req_x,
                icon_box_y + 28,
                &stats_str,
                TextRunStyle::new(10.5, 14.0, [200, 200, 200, 255], false, true),
            );
        }
        cur_y += icon_box_size + 8;

        // 6. Attribute Sections
        for sec in &tooltip.sections {
            if sec.has_separator_above {
                img.draw_horizontal_dashed_line(
                    12,
                    (width - 12) as i32,
                    cur_y as i32,
                    [80, 88, 110, 255],
                    3,
                    2,
                );
                cur_y += 8;
            }

            if let Some(ref title) = sec.title {
                self.draw_text_run(
                    &mut img,
                    16,
                    cur_y as i32,
                    title,
                    TextRunStyle::new(12.0, 16.0, [255, 204, 0, 255], true, true),
                );
                cur_y += 18;
            }

            for line in &sec.lines {
                self.draw_line_segments(&mut img, 16, cur_y as i32, &line.segments, 12.0, 16.0);
                cur_y += 17;
            }
        }

        // 7. Potential Options Block
        if let Some(ref pot) = tooltip.potential {
            img.draw_horizontal_dashed_line(
                12,
                (width - 12) as i32,
                cur_y as i32,
                [80, 88, 110, 255],
                3,
                2,
            );
            cur_y += 8;

            let pot_title = format!("● 잠재옵션 ({})", pot.grade.name_ko());
            let pc = pot.grade.color();
            self.draw_text_run(
                &mut img,
                16,
                cur_y as i32,
                &pot_title,
                TextRunStyle::new(12.0, 16.0, [pc.r, pc.g, pc.b, 255], true, true),
            );
            cur_y += 18;

            for line in &pot.lines {
                self.draw_text_run(
                    &mut img,
                    16,
                    cur_y as i32,
                    line,
                    TextRunStyle::new(11.5, 16.0, [255, 255, 255, 255], false, true),
                );
                cur_y += 17;
            }
        }

        // 8. Additional Potential Options Block
        if let Some(ref add_pot) = tooltip.additional_potential {
            img.draw_horizontal_dashed_line(
                12,
                (width - 12) as i32,
                cur_y as i32,
                [80, 88, 110, 255],
                3,
                2,
            );
            cur_y += 8;

            let add_pot_title = format!("● 에디셔널 잠재옵션 ({})", add_pot.grade.name_ko());
            let pc = add_pot.grade.color();
            self.draw_text_run(
                &mut img,
                16,
                cur_y as i32,
                &add_pot_title,
                TextRunStyle::new(12.0, 16.0, [pc.r, pc.g, pc.b, 255], true, true),
            );
            cur_y += 18;

            for line in &add_pot.lines {
                self.draw_text_run(
                    &mut img,
                    16,
                    cur_y as i32,
                    line,
                    TextRunStyle::new(11.5, 16.0, [255, 255, 255, 255], false, true),
                );
                cur_y += 17;
            }
        }

        // 9. Soul Weapon Block
        if let Some(ref soul) = tooltip.soul_weapon {
            img.draw_horizontal_dashed_line(
                12,
                (width - 12) as i32,
                cur_y as i32,
                [80, 88, 110, 255],
                3,
                2,
            );
            cur_y += 8;

            let soul_title = format!("[소울] {}", soul.name);
            self.draw_text_run(
                &mut img,
                16,
                cur_y as i32,
                &soul_title,
                TextRunStyle::new(12.0, 16.0, [255, 204, 0, 255], true, true),
            );
            cur_y += 18;

            self.draw_text_run(
                &mut img,
                16,
                cur_y as i32,
                &soul.option_text,
                TextRunStyle::new(11.5, 16.0, [220, 220, 220, 255], false, true),
            );
            cur_y += 17;
        }

        // 10. Description / Flavor Text
        if let Some(ref desc) = tooltip.desc {
            img.draw_horizontal_dashed_line(
                12,
                (width - 12) as i32,
                cur_y as i32,
                [80, 88, 110, 255],
                3,
                2,
            );
            cur_y += 8;
            self.draw_text_run(
                &mut img,
                16,
                cur_y as i32,
                desc,
                TextRunStyle::new(11.5, 16.0, [180, 180, 180, 255], false, true),
            );
        }

        Ok(img)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tooltip::data::{
        TooltipCategory, TooltipLine, TooltipRequirements, TooltipSection, TooltipTitle,
    };
    use crate::tooltip::style::TooltipColors;

    #[test]
    fn test_rendered_image_creation_and_blitting() {
        let mut img = TooltipRenderedImage::new(100, 100);
        assert_eq!(img.get_pixel(50, 50), [0, 0, 0, 0]);

        img.fill_rect(10, 10, 20, 20, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(15, 15), [255, 0, 0, 255]);

        let png_bytes = img.to_png_bytes().expect("PNG encoding should succeed");
        assert!(png_bytes.len() > 8);
        assert_eq!(&png_bytes[1..4], b"PNG");
    }

    #[test]
    fn test_tooltip_visual_renderer_with_cjk_typography() {
        let title = TooltipTitle {
            name: "앱솔랩스 메이지글러브".to_string(),
            sub_name: None,
            upgrade_count: 1,
            color: TooltipColors::ORANGE,
        };

        let mut data = TooltipData::new(1082000, TooltipCategory::Gear, title);
        data.requirements = Some(TooltipRequirements {
            req_level: 160,
            level_reduction: 0,
            req_str: 0,
            req_dex: 0,
            req_int: 480,
            req_luk: 0,
            req_pop: 0,
            jobs: Default::default(),
        });

        let mut sec = TooltipSection::new();
        sec.add_line(TooltipLine::plain("마력 : +5"));
        data.sections.push(sec);

        let renderer = TooltipVisualRenderer::new();
        let rendered = renderer
            .render(&data)
            .expect("Visual tooltip rendering should succeed");

        assert!(rendered.width >= 260);
        assert!(rendered.height >= 120);
        assert_eq!(
            rendered.rgba.len(),
            (rendered.width * rendered.height * 4) as usize
        );

        // Verify non-zero alpha pixels exist (text rasterized successfully)
        let non_zero_pixels = rendered
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0)
            .count();
        assert!(
            non_zero_pixels > 500,
            "Should have rasterized glyphs and background"
        );

        // Verify PNG encoding
        let png = rendered
            .to_png_bytes()
            .expect("Should encode PNG successfully");
        assert!(!png.is_empty());
        assert_eq!(&png[1..4], b"PNG");
    }
}
