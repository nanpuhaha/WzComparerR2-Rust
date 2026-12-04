//! Comprehensive integration tests for Phase 6:
//! Real data pipeline, dynamic Z-Map binding, weapon action mapping,
//! and 9-slice in-game visual tooltip renderer.

use wz_charasim::{
    tooltip::{PotentialGrade, TooltipCategory},
    AvatarPartKind, CharacterAction, GearTooltipBuilder, TooltipNineSlice, TooltipVisualRenderer,
    WeaponActionMapper, WeaponType, WzCatalog, ZMapRegistry,
};
use wz_core::node::Value;
use wz_core::tree::Tree;
use wz_model::equip::{Equip, EquipCategory, EquipStats};

#[test]
fn test_wz_catalog_character_and_item_indexing_and_search() {
    let mut tree = Tree::new();
    let root = tree.alloc("Character.wz");

    // 1. Cap: 01000000.img
    let cap_dir = tree.add_child(root, "Cap");
    let cap_img = tree.add_child(cap_dir, "01000000.img");
    let cap_info = tree.add_child(cap_img, "info");
    let cap_name = tree.add_child(cap_info, "name");
    tree.get_mut(cap_name).value = Some(Value::Text("갈색 삿갓".to_string()));

    // 2. Coat: 01040000.img
    let coat_dir = tree.add_child(root, "Coat");
    let coat_img = tree.add_child(coat_dir, "01040000.img");
    let coat_info = tree.add_child(coat_img, "info");
    let coat_name = tree.add_child(coat_info, "name");
    tree.get_mut(coat_name).value = Some(Value::Text("파란색 수련복(상의)".to_string()));

    // 3. Weapon: 01402000.img (Two-Handed Sword)
    let wep_dir = tree.add_child(root, "Weapon");
    let wep_img = tree.add_child(wep_dir, "01402000.img");
    let wep_info = tree.add_child(wep_img, "info");
    let wep_name = tree.add_child(wep_info, "name");
    tree.get_mut(wep_name).value = Some(Value::Text("양손검".to_string()));
    let wep_pad = tree.add_child(wep_info, "incPAD");
    tree.get_mut(wep_pad).value = Some(Value::Int(50));
    let wep_req = tree.add_child(wep_info, "reqLevel");
    tree.get_mut(wep_req).value = Some(Value::Int(30));

    let mut catalog = WzCatalog::new();
    catalog.index_character_tree(&tree, None);

    assert_eq!(catalog.len(), 3);

    // Search by name
    let found_coat = catalog.search("수련복", None);
    assert_eq!(found_coat.len(), 1);
    assert_eq!(found_coat[0].id, 1040000);
    assert_eq!(found_coat[0].kind, AvatarPartKind::Coat);

    // Search by category filter
    let found_weps = catalog.search("", Some(AvatarPartKind::Weapon));
    assert_eq!(found_weps.len(), 1);
    assert_eq!(found_weps[0].id, 1402000);
    assert_eq!(found_weps[0].kind, AvatarPartKind::Weapon);

    // Load part
    let coat_part = catalog
        .load_part(&tree, 1040000)
        .expect("Should load coat part");
    assert_eq!(coat_part.id, 1040000);
    assert_eq!(coat_part.kind, AvatarPartKind::Coat);

    // Load gear tooltip
    let tooltip = catalog
        .load_gear_tooltip(&tree, 1402000, None)
        .expect("Should load weapon tooltip");
    assert_eq!(tooltip.id, 1402000);
    assert_eq!(tooltip.category, TooltipCategory::Gear);
    assert!(tooltip.title.name.contains("양손검"));
}

#[test]
fn test_dynamic_zmap_binding() {
    let mut tree = Tree::new();
    let root = tree.alloc("Base.wz");
    let zmap_img = tree.add_child(root, "zmap.img");

    tree.add_child(zmap_img, "customBackLayer");
    tree.add_child(zmap_img, "customBodyLayer");
    tree.add_child(zmap_img, "customFrontLayer");

    let mut registry = ZMapRegistry::with_defaults();
    let initial_back = registry.z_index("customBackLayer");
    assert_eq!(initial_back, 999); // Unknown before binding

    assert!(registry.bind_from_tree(&tree));
    assert_eq!(registry.z_index("customBackLayer"), 0);
    assert_eq!(registry.z_index("customBodyLayer"), 1);
    assert_eq!(registry.z_index("customFrontLayer"), 2);
}

#[test]
fn test_weapon_action_mapping_pipeline() {
    // 1. One-handed weapon
    let one_hand_sword = WeaponType::from_id(1302000);
    assert_eq!(one_hand_sword, WeaponType::OneHandedSword);
    assert!(!one_hand_sword.is_two_handed());
    assert_eq!(
        WeaponActionMapper::default_stand_action(one_hand_sword),
        CharacterAction::Stand1
    );
    assert_eq!(
        WeaponActionMapper::default_walk_action(one_hand_sword),
        CharacterAction::Walk1
    );

    // 2. Two-handed weapon
    let two_hand_sword = WeaponType::from_id(1402000);
    assert_eq!(two_hand_sword, WeaponType::TwoHandedSword);
    assert!(two_hand_sword.is_two_handed());
    assert_eq!(
        WeaponActionMapper::default_stand_action(two_hand_sword),
        CharacterAction::Stand2
    );
    assert_eq!(
        WeaponActionMapper::default_walk_action(two_hand_sword),
        CharacterAction::Walk2
    );

    let two_hand_actions = WeaponActionMapper::available_actions(two_hand_sword);
    assert!(two_hand_actions.contains(&CharacterAction::SwingP1));
    assert!(two_hand_actions.contains(&CharacterAction::SwingP2));

    // 3. Bow
    let bow = WeaponType::from_id(1452000);
    assert_eq!(bow, WeaponType::Bow);
    let bow_actions = WeaponActionMapper::available_actions(bow);
    assert!(bow_actions.contains(&CharacterAction::Shoot1));

    // 4. Test explicit info/stand & info/walk parsing
    let mut tree = Tree::new();
    let root = tree.alloc("root");
    let wep_node = tree.add_child(root, "01402000.img");
    let info = tree.add_child(wep_node, "info");
    let stand_node = tree.add_child(info, "stand");
    tree.get_mut(stand_node).value = Some(Value::Int(2));
    let walk_node = tree.add_child(info, "walk");
    tree.get_mut(walk_node).value = Some(Value::Int(2));

    let (stand_act, walk_act) = WeaponActionMapper::parse_weapon_motion_from_node(&tree, wep_node);
    assert_eq!(stand_act, Some(CharacterAction::Stand2));
    assert_eq!(walk_act, Some(CharacterAction::Walk2));
}

#[test]
fn test_visual_tooltip_9slice_rendering() {
    let equip = Equip {
        id: 1082000,
        category: EquipCategory::Glove,
        name: Some("앱솔랩스 메이지글러브".to_string()),
        desc: Some("착용 시 마법사의 강력한 힘이 깃드는 장갑.".to_string()),
        stats: EquipStats {
            req_level: 160,
            req_int: 480,
            inc_int: 30,
            inc_luk: 30,
            inc_mad: 5,
            inc_pdd: 150,
            inc_mdd: 150,
            tuc: 7,
            ..Default::default()
        },
        is_cash: false,
        is_boss_reward: false,
        is_superior: false,
        is_trade_block: true,
        icon: None,
        icon_raw: None,
    };

    let builder = GearTooltipBuilder::new(equip)
        .with_stars(17)
        .with_upgrade_count(7)
        .with_potential(
            PotentialGrade::Unique,
            vec![
                "INT : +9%".to_string(),
                "INT : +6%".to_string(),
                "마력 : +10".to_string(),
            ],
        );

    let tooltip = builder.build();

    // Render 9-slice in-game visual tooltip bitmap
    let renderer = TooltipVisualRenderer::new();
    let rendered = renderer
        .render(&tooltip)
        .expect("Should render 9-slice tooltip");

    assert!(rendered.width >= 260);
    assert!(rendered.height >= 180);
    assert_eq!(
        rendered.rgba.len(),
        (rendered.width * rendered.height * 4) as usize
    );

    // Verify non-empty pixels exist (not all transparent)
    let non_zero_pixels = rendered
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 0)
        .count();
    assert!(
        non_zero_pixels > 1000,
        "Tooltip should contain painted pixels"
    );

    // Verify PNG encoding
    let png_bytes = rendered
        .to_png_bytes()
        .expect("PNG encoding should succeed");
    assert!(!png_bytes.is_empty());
    assert_eq!(&png_bytes[1..4], b"PNG");

    // Verify 9-slice frame generator direct invocation
    let frame = TooltipNineSlice::render_frame(300, 200);
    assert_eq!(frame.width, 300);
    assert_eq!(frame.height, 200);
}
