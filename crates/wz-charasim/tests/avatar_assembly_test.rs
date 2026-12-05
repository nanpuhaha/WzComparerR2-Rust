//! Integration tests for character avatar assembly and Z-Map layering.

use std::collections::HashMap;
use wz_charasim::avatar::{
    AvatarAssembler, AvatarFrameData, AvatarPart, AvatarPartKind, CharacterAction, CharacterModel,
};
use wz_charasim::zmap::ZMapRegistry;

fn make_test_frame(
    layer: &str,
    origin: (i32, i32),
    width: u32,
    height: u32,
    map_points: &[(&str, (i32, i32))],
) -> AvatarFrameData {
    let mut map = HashMap::new();
    for &(name, pt) in map_points {
        map.insert(name.to_string(), pt);
    }
    AvatarFrameData {
        layer: layer.to_string(),
        origin,
        map_points: map,
        delay: 100,
        width,
        height,
        rgba_data: Some(vec![128u8; (width * height * 4) as usize]),
        canvas_node: None,
    }
}

#[test]
fn test_hierarchical_avatar_assembly() {
    let zmap = ZMapRegistry::default();
    let assembler = AvatarAssembler::new(&zmap);
    let mut model = CharacterModel::new();
    model.set_action(CharacterAction::Stand1);

    // 1. Body part
    let body_frame = make_test_frame(
        "body",
        (15, 30),
        30,
        40,
        &[("navel", (0, 0)), ("neck", (0, -12)), ("hand", (-10, 5))],
    );
    let mut body_actions = HashMap::new();
    body_actions.insert("stand1".to_string(), vec![body_frame]);
    let body_part = AvatarPart {
        id: 2000,
        kind: AvatarPartKind::Body,
        vslot: None,
        islot: None,
        actions: body_actions,
    };

    // 2. Head part
    let head_frame = make_test_frame(
        "head",
        (15, 15),
        30,
        30,
        &[("neck", (0, 15)), ("brow", (0, -3))],
    );
    let mut head_actions = HashMap::new();
    head_actions.insert("stand1".to_string(), vec![head_frame]);
    let head_part = AvatarPart {
        id: 12000,
        kind: AvatarPartKind::Head,
        vslot: None,
        islot: None,
        actions: head_actions,
    };

    // 3. Hair part (with hair and hairOverHead layers)
    let hair_below = make_test_frame("hairBelowBody", (15, 25), 30, 40, &[("brow", (0, 0))]);
    let hair_over = make_test_frame("hairOverHead", (15, 15), 30, 30, &[("brow", (0, 0))]);
    let mut hair_actions = HashMap::new();
    hair_actions.insert("stand1".to_string(), vec![hair_below, hair_over]);
    let hair_part = AvatarPart {
        id: 30000,
        kind: AvatarPartKind::Hair,
        vslot: None,
        islot: None,
        actions: hair_actions,
    };

    // 4. Coat part
    let coat_frame = make_test_frame("mail", (12, 18), 24, 25, &[("navel", (0, 0))]);
    let mut coat_actions = HashMap::new();
    coat_actions.insert("stand1".to_string(), vec![coat_frame]);
    let coat_part = AvatarPart {
        id: 1040000,
        kind: AvatarPartKind::Coat,
        vslot: None,
        islot: None,
        actions: coat_actions,
    };

    // 5. Weapon part
    let weapon_frame = make_test_frame("weapon", (5, 5), 40, 40, &[("hand", (0, 0))]);
    let mut weapon_actions = HashMap::new();
    weapon_actions.insert("stand1".to_string(), vec![weapon_frame]);
    let weapon_part = AvatarPart {
        id: 1302000,
        kind: AvatarPartKind::Weapon,
        vslot: None,
        islot: None,
        actions: weapon_actions,
    };

    let parts = [&body_part, &head_part, &hair_part, &coat_part, &weapon_part];
    let assembled = assembler.assemble(&model, &parts, "stand1", 0);

    // Verify all layers are assembled
    assert_eq!(assembled.layers.len(), 6); // body, head, hairBelowBody, hairOverHead, mail, weapon

    // Verify back-to-front Z-Map sorting
    for i in 0..assembled.layers.len() - 1 {
        assert!(
            assembled.layers[i].z_index <= assembled.layers[i + 1].z_index,
            "Layer {} (z={}) should be rendered before layer {} (z={})",
            assembled.layers[i].layer_name,
            assembled.layers[i].z_index,
            assembled.layers[i + 1].layer_name,
            assembled.layers[i + 1].z_index,
        );
    }

    // Verify hairBelowBody is at or near the back, and hairOverHead is in front of head
    let hair_below_idx = assembled
        .layers
        .iter()
        .position(|l| l.layer_name == "hairBelowBody")
        .unwrap();
    let body_idx = assembled
        .layers
        .iter()
        .position(|l| l.layer_name == "body")
        .unwrap();
    let head_idx = assembled
        .layers
        .iter()
        .position(|l| l.layer_name == "head")
        .unwrap();
    let hair_over_idx = assembled
        .layers
        .iter()
        .position(|l| l.layer_name == "hairOverHead")
        .unwrap();

    assert!(hair_below_idx < body_idx);
    assert!(body_idx < head_idx);
    assert!(head_idx < hair_over_idx);
}

#[test]
fn test_cap_hides_hair_overhead() {
    let zmap = ZMapRegistry::default();
    let assembler = AvatarAssembler::new(&zmap);
    let model = CharacterModel::new();

    let hair_frame = make_test_frame("hairOverHead", (0, 0), 10, 10, &[]);
    let mut hair_actions = HashMap::new();
    hair_actions.insert("stand1".to_string(), vec![hair_frame]);
    let hair_part = AvatarPart {
        id: 30000,
        kind: AvatarPartKind::Hair,
        vslot: None,
        islot: None,
        actions: hair_actions,
    };

    let cap_frame = make_test_frame("cap", (0, 0), 20, 20, &[]);
    let mut cap_actions = HashMap::new();
    cap_actions.insert("stand1".to_string(), vec![cap_frame]);
    let cap_part = AvatarPart {
        id: 1000000,
        kind: AvatarPartKind::Cap,
        vslot: Some("CpH1".to_string()), // Full cover cap
        islot: Some("Cp".to_string()),
        actions: cap_actions,
    };

    let parts = [&hair_part, &cap_part];
    let assembled = assembler.assemble(&model, &parts, "stand1", 0);

    // hairOverHead must be filtered out because of CpH1
    assert!(!assembled
        .layers
        .iter()
        .any(|l| l.layer_name == "hairOverHead"));
    assert!(assembled.layers.iter().any(|l| l.layer_name == "cap"));
}
