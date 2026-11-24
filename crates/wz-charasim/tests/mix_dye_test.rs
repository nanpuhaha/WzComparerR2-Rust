//! Tests for mix dye (믹스염색) pixel blending and color variants.

use wz_charasim::dye::{
    blend_pixel, blend_rgba8, derive_color_variant_id, extract_color_index, ColorPreset,
    MixDyeConfig,
};

#[test]
fn test_mix_dye_ratio_boundaries() {
    let base = vec![255, 0, 0, 255];
    let mix = vec![0, 255, 0, 255];

    // 0.0 ratio should return base unchanged
    let out_0 = blend_rgba8(&base, &mix, 0.0).unwrap();
    assert_eq!(out_0, base);

    // 1.0 ratio should return mix unchanged
    let out_1 = blend_rgba8(&base, &mix, 1.0).unwrap();
    assert_eq!(out_1, mix);

    // 0.5 ratio should return even blend
    let out_half = blend_rgba8(&base, &mix, 0.5).unwrap();
    assert_eq!(out_half, vec![128, 128, 0, 255]);
}

#[test]
fn test_mix_dye_alpha_preservation() {
    // Transparent pixels
    let trans = [0, 0, 0, 0];
    let red_half = [200, 0, 0, 100];

    let blended = blend_pixel(trans, red_half, 0.5);
    // Alpha should be 50, color scaled
    assert_eq!(blended[3], 50);
}

#[test]
fn test_color_presets_and_variant_derivation() {
    let hair_id = 30000; // Black
    assert_eq!(extract_color_index(hair_id), 0);

    for idx in 0..8 {
        let variant = derive_color_variant_id(hair_id, idx);
        assert_eq!(variant, 30000 + idx);
        assert_eq!(extract_color_index(variant), idx);

        let preset = ColorPreset::from_index(idx).unwrap();
        assert!(!preset.name_ko().is_empty());
        assert!(!preset.name_en().is_empty());
    }

    let config = MixDyeConfig::new(30000, 30005, 0.40);
    assert_eq!(config.ratio_str(), "60:40");
    assert!((config.base_ratio() - 0.60).abs() < 1e-5);
}
