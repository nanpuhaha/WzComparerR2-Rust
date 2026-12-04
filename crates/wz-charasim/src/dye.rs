//! Mix dye (믹스염색) and custom color blending engine for MapleStory hair and face.
//!
//! MapleStory characters allow blending two distinct hair colors or lens colors at any
//! custom ratio (0% to 100%, commonly 50:50). This module provides accurate, high-speed
//! pixel-level RGBA blending, color preset lookups, and variant ID derivations.

#[cfg(feature = "rayon")]
use rayon::prelude::*;

use crate::error::{CharasimError, Result};

/// Standard MapleStory hair and lens color indices (0 to 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u32)]
pub enum ColorPreset {
    Black = 0,
    Red = 1,
    Orange = 2,
    Yellow = 3,
    Green = 4,
    Blue = 5,
    Purple = 6,
    Brown = 7,
}

impl ColorPreset {
    /// Convert an integer (0..=7) to standard `ColorPreset`.
    pub fn from_index(index: u32) -> Option<Self> {
        match index {
            0 => Some(Self::Black),
            1 => Some(Self::Red),
            2 => Some(Self::Orange),
            3 => Some(Self::Yellow),
            4 => Some(Self::Green),
            5 => Some(Self::Blue),
            6 => Some(Self::Purple),
            7 => Some(Self::Brown),
            _ => None,
        }
    }

    /// English name of the color preset.
    pub fn name_en(self) -> &'static str {
        match self {
            Self::Black => "Black",
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Brown => "Brown",
        }
    }

    /// Korean name of the color preset.
    pub fn name_ko(self) -> &'static str {
        match self {
            Self::Black => "검정",
            Self::Red => "빨강",
            Self::Orange => "주황",
            Self::Yellow => "노랑",
            Self::Green => "초록",
            Self::Blue => "파랑",
            Self::Purple => "보라",
            Self::Brown => "갈색",
        }
    }
}

/// Configuration for a mix dye or mix lens setup.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MixDyeConfig {
    /// Base color item ID (e.g. 30000 for Black Tobi Hair).
    pub base_id: u32,
    /// Mix color item ID (e.g. 30005 for Blue Tobi Hair).
    pub mix_id: u32,
    /// Proportion of the mix color, clamped between 0.0 and 1.0 (e.g. 0.5 for 50:50).
    pub mix_ratio: f32,
}

impl MixDyeConfig {
    /// Create a new mix dye configuration.
    ///
    /// `mix_ratio` is automatically clamped to `0.0..=1.0`.
    pub fn new(base_id: u32, mix_id: u32, mix_ratio: f32) -> Self {
        Self {
            base_id,
            mix_id,
            mix_ratio: mix_ratio.clamp(0.0, 1.0),
        }
    }

    /// Base ratio (1.0 - mix_ratio).
    pub fn base_ratio(&self) -> f32 {
        1.0 - self.mix_ratio
    }

    /// Percentage representation of the mix (e.g. "50:50", "40:60").
    pub fn ratio_str(&self) -> String {
        let mix_pct = (self.mix_ratio * 100.0).round() as u32;
        let base_pct = 100 - mix_pct;
        format!("{}:{}", base_pct, mix_pct)
    }
}

/// Derive the item ID for a different color variant of the same hair or face.
///
/// In MapleStory, hair and face IDs are grouped by base ID where the last digit
/// determines the color (e.g., 30000..30007).
pub fn derive_color_variant_id(item_id: u32, target_color_index: u32) -> u32 {
    let base = (item_id / 10) * 10;
    base + (target_color_index % 10)
}

/// Extract the color index (0..=9) from a hair or face item ID.
pub fn extract_color_index(item_id: u32) -> u32 {
    item_id % 10
}

/// Blend two RGBA8 pixels using linear channel interpolation.
///
/// `mix_ratio` determines the weight of the `mix` pixel:
/// `0.0` returns `base`, `1.0` returns `mix`, `0.5` is an even 50:50 blend.
#[inline]
pub fn blend_pixel(base: [u8; 4], mix: [u8; 4], mix_ratio: f32) -> [u8; 4] {
    let t = mix_ratio.clamp(0.0, 1.0);
    let inv_t = 1.0 - t;

    let b_a = base[3] as f32;
    let m_a = mix[3] as f32;

    // Both pixels transparent
    if b_a <= 0.0 && m_a <= 0.0 {
        return [0, 0, 0, 0];
    }

    // Blend alpha channel
    let out_a = (b_a * inv_t + m_a * t).round().clamp(0.0, 255.0) as u8;

    // Direct color channel linear interpolation
    let out_r = (base[0] as f32 * inv_t + mix[0] as f32 * t)
        .round()
        .clamp(0.0, 255.0) as u8;
    let out_g = (base[1] as f32 * inv_t + mix[1] as f32 * t)
        .round()
        .clamp(0.0, 255.0) as u8;
    let out_b = (base[2] as f32 * inv_t + mix[2] as f32 * t)
        .round()
        .clamp(0.0, 255.0) as u8;

    [out_r, out_g, out_b, out_a]
}

/// Blend two RGBA8 byte buffers of identical dimensions.
///
/// Both input slices must have identical lengths and be multiples of 4 bytes.
/// Leverages Rayon data parallelism when enabled.
pub fn blend_rgba8(base: &[u8], mix: &[u8], mix_ratio: f32) -> Result<Vec<u8>> {
    if base.len() != mix.len() {
        return Err(CharasimError::mix_dye(format!(
            "Buffer size mismatch: base len = {}, mix len = {}",
            base.len(),
            mix.len()
        )));
    }
    if !base.len().is_multiple_of(4) {
        return Err(CharasimError::mix_dye(
            "RGBA buffer length must be a multiple of 4",
        ));
    }

    let t = mix_ratio.clamp(0.0, 1.0);
    if (t - 0.0).abs() < f32::EPSILON {
        return Ok(base.to_vec());
    }
    if (t - 1.0).abs() < f32::EPSILON {
        return Ok(mix.to_vec());
    }

    let mut out = vec![0u8; base.len()];

    #[cfg(feature = "rayon")]
    {
        out.par_chunks_exact_mut(4)
            .zip(base.par_chunks_exact(4).zip(mix.par_chunks_exact(4)))
            .for_each(|(dst, (b, m))| {
                let blended = blend_pixel([b[0], b[1], b[2], b[3]], [m[0], m[1], m[2], m[3]], t);
                dst.copy_from_slice(&blended);
            });
    }

    #[cfg(not(feature = "rayon"))]
    {
        let pixel_count = base.len() / 4;
        for i in 0..pixel_count {
            let offset = i * 4;
            let b = [
                base[offset],
                base[offset + 1],
                base[offset + 2],
                base[offset + 3],
            ];
            let m = [
                mix[offset],
                mix[offset + 1],
                mix[offset + 2],
                mix[offset + 3],
            ];
            let blended = blend_pixel(b, m, t);
            out[offset..offset + 4].copy_from_slice(&blended);
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_derive_color_variant_id() {
        let black_hair = 30000;
        let blue_hair = derive_color_variant_id(black_hair, ColorPreset::Blue as u32);
        assert_eq!(blue_hair, 30005);
        assert_eq!(extract_color_index(blue_hair), 5);

        let red_face = 20002;
        let brown_face = derive_color_variant_id(red_face, ColorPreset::Brown as u32);
        assert_eq!(brown_face, 20007);
    }

    #[test]
    fn test_blend_pixel_50_50() {
        let black = [0, 0, 0, 255];
        let white = [200, 200, 200, 255];

        let blended = blend_pixel(black, white, 0.5);
        assert_eq!(blended, [100, 100, 100, 255]);
    }

    #[test]
    fn test_blend_pixel_custom_ratio() {
        let red = [200, 0, 0, 255];
        let blue = [0, 0, 200, 255];

        let blended = blend_pixel(red, blue, 0.25); // 75% red, 25% blue
        assert_eq!(blended[0], 150);
        assert_eq!(blended[1], 0);
        assert_eq!(blended[2], 50);
        assert_eq!(blended[3], 255);
    }

    #[test]
    fn test_blend_rgba8_buffer() {
        let base = vec![100, 50, 0, 255, 0, 0, 0, 0];
        let mix = vec![0, 50, 100, 255, 0, 0, 0, 0];

        let result = blend_rgba8(&base, &mix, 0.5).unwrap();
        assert_eq!(result.len(), 8);
        assert_eq!(result[0], 50);
        assert_eq!(result[1], 50);
        assert_eq!(result[2], 50);
        assert_eq!(result[3], 255);
        assert_eq!(result[7], 0);
    }
}
