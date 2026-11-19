//! In-game 9-slice visual tooltip renderer and software graphic blitter.
//!
//! Renders authentic MapleStory style item, gear, and skill tooltips as high-definition
//! 32-bit RGBA bitmaps with 9-slice borders, Starforce stars, potential rank banners,
//! icon borders, and crisp typography. Completely decoupled from OS windowing and GPU APIs.

use png::Encoder;
use std::path::Path;

use super::data::{PotentialGrade, TooltipData};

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
        for chunk in img.rgba.chunks_exact_mut(4) {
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
            [255, 204, 0, 255] // Gold / Yellow
        } else {
            [68, 68, 68, 255] // Dark Gray
        };
        let shadow = [20, 20, 20, 200];

        // Draw shadow first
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

/// Software raster font engine for rendering text without external OS font files.
mod simple_font {
    use super::*;

    /// Basic 6x10 ASCII glyph table.
    pub fn draw_char(img: &mut TooltipRenderedImage, x: i32, y: i32, c: char, color: [u8; 4]) {
        let glyph = get_glyph(c);
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    img.blend_pixel(
                        (x + col).max(0) as u32,
                        (y + row as i32).max(0) as u32,
                        color,
                    );
                }
            }
        }
    }

    pub fn draw_text_line(
        img: &mut TooltipRenderedImage,
        x: i32,
        y: i32,
        text: &str,
        color: [u8; 4],
    ) {
        let mut cur_x = x;
        for c in text.chars() {
            if c == ' ' {
                cur_x += 4;
            } else if c.is_ascii() {
                draw_char(img, cur_x, y, c, color);
                cur_x += 6;
            } else {
                // For non-ASCII (e.g. Korean / CJK), render placeholder glyph block or two spaces
                img.fill_rect(cur_x, y + 1, 8, 8, [color[0], color[1], color[2], 180]);
                cur_x += 10;
            }
        }
    }

    fn get_glyph(c: char) -> [u8; 8] {
        match c {
            'A' | 'a' => [
                0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001, 0,
            ],
            'B' | 'b' => [
                0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110, 0,
            ],
            'C' | 'c' => [
                0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111, 0,
            ],
            'D' | 'd' => [
                0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110, 0,
            ],
            'E' | 'e' => [
                0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111, 0,
            ],
            'F' | 'f' => [
                0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000, 0,
            ],
            'G' | 'g' => [
                0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111, 0,
            ],
            'H' | 'h' => [
                0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001, 0,
            ],
            'I' | 'i' => [
                0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111, 0,
            ],
            'J' | 'j' => [
                0b00001, 0b00001, 0b00001, 0b00001, 0b10001, 0b10001, 0b01110, 0,
            ],
            'K' | 'k' => [
                0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001, 0,
            ],
            'L' | 'l' => [
                0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111, 0,
            ],
            'M' | 'm' => [
                0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001, 0,
            ],
            'N' | 'n' => [
                0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001, 0,
            ],
            'O' | 'o' => [
                0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110, 0,
            ],
            'P' | 'p' => [
                0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000, 0,
            ],
            'Q' | 'q' => [
                0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10011, 0b01111, 0,
            ],
            'R' | 'r' => [
                0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001, 0,
            ],
            'S' | 's' => [
                0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110, 0,
            ],
            'T' | 't' => [
                0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0,
            ],
            'U' | 'u' => [
                0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110, 0,
            ],
            'V' | 'v' => [
                0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100, 0,
            ],
            'W' | 'w' => [
                0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001, 0,
            ],
            'X' | 'x' => [
                0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001, 0,
            ],
            'Y' | 'y' => [
                0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100, 0,
            ],
            'Z' | 'z' => [
                0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111, 0,
            ],
            '0' => [
                0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110, 0,
            ],
            '1' => [
                0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110, 0,
            ],
            '2' => [
                0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111, 0,
            ],
            '3' => [
                0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110, 0,
            ],
            '4' => [
                0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010, 0,
            ],
            '5' => [
                0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110, 0,
            ],
            '6' => [
                0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110, 0,
            ],
            '7' => [
                0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0,
            ],
            '8' => [
                0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110, 0,
            ],
            '9' => [
                0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110, 0,
            ],
            '+' => [
                0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000, 0,
            ],
            '-' => [
                0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000, 0,
            ],
            ':' => [
                0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000, 0,
            ],
            '.' => [
                0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100, 0,
            ],
            '%' => [
                0b11001, 0b11010, 0b00100, 0b01000, 0b01011, 0b10011, 0b00000, 0,
            ],
            '(' => [
                0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010, 0,
            ],
            ')' => [
                0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000, 0,
            ],
            '[' => [
                0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110, 0,
            ],
            ']' => [
                0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110, 0,
            ],
            '#' => [
                0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010, 0,
            ],
            _ => [
                0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111, 0,
            ],
        }
    }
}

/// In-game tooltip visual software renderer.
#[derive(Debug, Clone, Default)]
pub struct TooltipVisualRenderer {
    /// Desired width of the tooltip canvas (default 290px).
    pub width: u32,
}

impl TooltipVisualRenderer {
    /// Create a new renderer instance with default width (290px).
    pub fn new() -> Self {
        Self { width: 290 }
    }

    /// Render any `TooltipData` into an in-game 9-slice graphical image.
    pub fn render(&self, tooltip: &TooltipData) -> Result<TooltipRenderedImage> {
        let width = self.width.max(260);

        // Calculate total content height dynamically
        let mut total_height: u32 = 16; // Top padding

        // Starforce height
        if let Some(ref sf) = tooltip.starforce {
            if sf.max_stars > 0 {
                let rows = (sf.max_stars as u32).div_ceil(15);
                total_height += rows * 12 + 6;
            }
        }

        // Title and potential rank header
        total_height += 24;
        if tooltip.potential.is_some() {
            total_height += 16;
        }

        // Separator
        total_height += 10;

        // Requirements & Icon block
        total_height += 62;

        // Sections and lines
        for sec in &tooltip.sections {
            if sec.has_separator_above {
                total_height += 10;
            }
            total_height += sec.lines.len() as u32 * 15 + 4;
        }

        // Potential lines
        if let Some(ref pot) = tooltip.potential {
            total_height += 12; // Separator
            total_height += 18; // Grade title
            total_height += pot.lines.len() as u32 * 15 + 4;
        }

        // Additional potential lines
        if let Some(ref add_pot) = tooltip.additional_potential {
            total_height += 12;
            total_height += 18;
            total_height += add_pot.lines.len() as u32 * 15 + 4;
        }

        // Description
        if tooltip.desc.is_some() {
            total_height += 12;
            total_height += 28;
        }

        total_height += 16; // Bottom padding
        total_height = total_height.max(120);

        // Generate 9-slice frame
        let mut img = TooltipNineSlice::render_frame(width, total_height);
        let mut cur_y = 14;

        // 1. Render Starforce stars
        if let Some(ref sf) = tooltip.starforce {
            if sf.max_stars > 0 {
                let stars_per_row = (15).min(sf.max_stars) as u32;
                let star_w = 8;
                let group_gap = 4;
                let row_w = stars_per_row * star_w + ((stars_per_row - 1) / 5) * group_gap;
                let start_x = ((width - row_w) / 2) as i32;

                for i in 0..sf.max_stars {
                    let group = (i as u32) / 5;

                    let sx =
                        start_x + (i as i32 * star_w as i32) + (group as i32 * group_gap as i32);
                    let filled = i < sf.stars;
                    img.draw_star(sx, cur_y as i32, filled);
                }
                cur_y += 16;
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
        simple_font::draw_text_line(&mut img, title_x, cur_y as i32, &title_str, title_color);
        cur_y += 18;

        // 3. Potential Grade Banner
        if let Some(ref pot) = tooltip.potential {
            let grade_str = match pot.grade {
                PotentialGrade::Rare => "(레어 아이템)",
                PotentialGrade::Epic => "(에픽 아이템)",
                PotentialGrade::Unique => "(유니크 아이템)",
                PotentialGrade::Legendary => "(레전드리 아이템)",
            };
            let gc = pot.grade.color();
            simple_font::draw_text_line(
                &mut img,
                title_x,
                cur_y as i32,
                grade_str,
                [gc.r, gc.g, gc.b, 255],
            );
            cur_y += 16;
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
            simple_font::draw_text_line(
                &mut img,
                req_x,
                icon_box_y,
                &req_lev_str,
                [255, 255, 0, 255],
            );

            let jobs_str = "WAR   MAG   ARC   THI   PIR";
            simple_font::draw_text_line(
                &mut img,
                req_x,
                icon_box_y + 14,
                jobs_str,
                [255, 170, 0, 255],
            );

            let stats_str = format!(
                "STR:{} DEX:{} INT:{} LUK:{}",
                req.req_str, req.req_dex, req.req_int, req.req_luk
            );
            simple_font::draw_text_line(
                &mut img,
                req_x,
                icon_box_y + 28,
                &stats_str,
                [200, 200, 200, 255],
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

            for line in &sec.lines {
                let mut lx = 16;
                for seg in &line.segments {
                    let sc = [seg.color.r, seg.color.g, seg.color.b, 255];
                    simple_font::draw_text_line(&mut img, lx, cur_y as i32, &seg.text, sc);
                    lx += (seg.text.len() as i32) * 6 + 2;
                }
                cur_y += 15;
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
            simple_font::draw_text_line(
                &mut img,
                16,
                cur_y as i32,
                &pot_title,
                [pc.r, pc.g, pc.b, 255],
            );
            cur_y += 16;

            for line in &pot.lines {
                simple_font::draw_text_line(&mut img, 16, cur_y as i32, line, [255, 255, 255, 255]);
                cur_y += 15;
            }
        }

        // 8. Description / Flavor Text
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
            simple_font::draw_text_line(&mut img, 16, cur_y as i32, desc, [180, 180, 180, 255]);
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
    fn test_tooltip_visual_renderer() {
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

        // Verify PNG encoding
        let png = rendered
            .to_png_bytes()
            .expect("Should encode PNG successfully");
        assert!(!png.is_empty());
    }
}
