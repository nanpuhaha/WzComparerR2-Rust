//! Headless integration tests for the CharaSim avatar simulator and tooltip engine in `wz-gui`.
//!
//! Verifies avatar assembly, software compositing, presets, mix dye blending, and tooltip exports
//! without any GPU or windowing context.

use wz_charasim::{CharacterAction, EarType, Expression, TooltipFormatter};
use wz_gui::{AvatarPreset, CharasimState};

#[test]
fn test_charasim_state_loads_all_canonical_presets() {
    let mut state = CharasimState::default();

    for &preset in AvatarPreset::all() {
        state.load_preset(preset);
        assert_eq!(state.active_preset, preset);
        assert!(
            !state.model.equips.is_empty(),
            "Preset must have equipped parts"
        );

        // Composited bitmap must be valid non-empty RGBA image
        let comp = state
            .composited_image
            .as_ref()
            .expect("Frame must be composited");
        assert!(comp.width > 0, "Width must be positive");
        assert!(comp.height > 0, "Height must be positive");
        assert_eq!(
            comp.data.len(),
            (comp.width * comp.height * 4) as usize,
            "Pixel buffer size must match width * height * 4"
        );

        // Verify non-zero alpha pixels exist (not completely blank)
        let has_visible_pixels = comp.data.as_chunks::<4>().0.iter().any(|p| p[3] > 0);
        assert!(
            has_visible_pixels,
            "Composited avatar must contain visible pixels"
        );

        // Verify tooltip generation for preset default weapon
        let tooltip = state
            .selected_tooltip
            .as_ref()
            .expect("Preset must have active tooltip");
        assert!(!tooltip.title.name.is_empty());

        let md = TooltipFormatter::to_markdown(tooltip);
        assert!(md.contains(&tooltip.title.name));

        let html = TooltipFormatter::to_html(tooltip);
        assert!(html.contains(&tooltip.title.name));

        let json = TooltipFormatter::to_json(tooltip).expect("Tooltip JSON must serialize");
        assert!(json.contains(&tooltip.title.name));
    }
}

#[test]
fn test_charasim_animation_and_expression_switching() {
    let mut state = CharasimState::new();

    // Test action switching
    state.set_action(CharacterAction::Walk1);
    assert_eq!(state.model.action, CharacterAction::Walk1);
    assert_eq!(state.model.frame, 0);
    assert!(state.composited_image.is_some());

    // Test expression switching
    state.set_expression(Expression::Smile);
    assert_eq!(state.model.expression, Expression::Smile);
    assert!(state.composited_image.is_some());

    // Test ear switching
    state.set_ear_type(EarType::Elf);
    assert_eq!(state.model.ear_type, EarType::Elf);
    assert!(state.composited_image.is_some());

    // Test animation step
    state.is_playing = true;
    state.step_animation(0.3); // Exceeds 0.25s frame duration
    assert_eq!(state.model.frame, 1);
}

#[test]
fn test_charasim_mix_dye_blending() {
    let mut state = CharasimState::new();
    assert!(!state.mix_dye_enabled);

    // Enable mix dye with 50:50 ratio
    state.update_mix_dye(true, "black", "red", 50);
    assert!(state.mix_dye_enabled);
    assert_eq!(state.mix_ratio, 50);
    assert!(state.model.hair_mix.is_some());

    let dye = state.model.hair_mix.as_ref().unwrap();
    assert!((dye.mix_ratio - 0.5).abs() < 1e-4);
    assert_eq!(dye.ratio_str(), "50:50");

    // Frame must successfully recompile and composite
    assert!(state.composited_image.is_some());
}
