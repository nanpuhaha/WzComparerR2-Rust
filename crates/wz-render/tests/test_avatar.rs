use wz_core::node::Vec2;
use wz_model::character::ZMap;
use wz_render::avatar_renderer::{AvatarFrameAssembler, AvatarPart};
use wz_render::batch::SpriteBatch;
use wz_render::origin::Origin;

#[test]
fn test_avatar_assembly_and_zmap_ordering() {
    let z_map = ZMap::default();

    // Body: defines reference anchors
    let body = AvatarPart::new(
        "body",
        "body",
        Origin::new(10, 20),
        20,
        30,
        [0.0, 0.0],
        [1.0, 1.0],
    )
    .with_anchor("navel", Vec2 { x: 0, y: 0 })
    .with_anchor("neck", Vec2 { x: 0, y: -15 });

    // Head: binds to neck
    let head = AvatarPart::new(
        "head",
        "head",
        Origin::new(15, 25),
        30,
        30,
        [0.0, 0.0],
        [1.0, 1.0],
    )
    .with_anchor("neck", Vec2 { x: 0, y: 5 })
    .with_parent_anchor("neck");

    // Pants: binds to navel
    let pants = AvatarPart::new(
        "pants",
        "pants",
        Origin::new(10, 10),
        20,
        15,
        [0.0, 0.0],
        [1.0, 1.0],
    )
    .with_anchor("navel", Vec2 { x: 2, y: 3 })
    .with_parent_anchor("navel");

    let mut assembler = AvatarFrameAssembler::new(&z_map, &body);
    assembler.add_part(&head);
    assembler.add_part(&pants);

    let base_pos = [200.0, 300.0];
    let resolved = assembler.resolve(base_pos, false);

    assert_eq!(resolved.len(), 3);

    // In DEFAULT_ZMAP_LAYERS: pants (index 5) < body (index 8) < head (index 9)
    assert_eq!(resolved[0].part.name, "pants");
    assert_eq!(resolved[1].part.name, "body");
    assert_eq!(resolved[2].part.name, "head");

    // Verify anchor offset calculations:
    // Body is at base_pos = [200, 300]
    assert_eq!(resolved[1].position, [200.0, 300.0]);

    // Head offset: neck dx = 0 - 0 = 0, dy = -15 - 5 = -20
    // Head pos = [200 + 0, 300 - 20] = [200, 280]
    assert_eq!(resolved[2].position, [200.0, 280.0]);

    // Pants offset: navel dx = 0 - 2 = -2, dy = 0 - 3 = -3
    // Pants pos = [200 - 2, 300 - 3] = [198, 297]
    assert_eq!(resolved[0].position, [198.0, 297.0]);

    // Test draw into SpriteBatch
    let mut batch = SpriteBatch::new();
    assembler.draw(base_pos, false, &mut batch);
    assert_eq!(batch.quad_count(), 3);
    assert_eq!(batch.vertex_count(), 12);
    assert_eq!(batch.index_count(), 18);
}

#[test]
fn test_avatar_flip_x_anchor_delta() {
    let z_map = ZMap::default();

    let body = AvatarPart::new(
        "body",
        "body",
        Origin::default(),
        10,
        10,
        [0.0, 0.0],
        [1.0, 1.0],
    )
    .with_anchor("navel", Vec2 { x: 10, y: 0 });

    let pants = AvatarPart::new(
        "pants",
        "pants",
        Origin::default(),
        10,
        10,
        [0.0, 0.0],
        [1.0, 1.0],
    )
    .with_anchor("navel", Vec2 { x: 5, y: 0 })
    .with_parent_anchor("navel");

    let mut assembler = AvatarFrameAssembler::new(&z_map, &body);
    assembler.add_part(&pants);

    // Normal (dx = 10 - 5 = 5)
    let normal_resolved = assembler.resolve([100.0, 100.0], false);
    assert_eq!(normal_resolved[0].position[0], 105.0);

    // Flipped horizontally: dx is inverted (-5)
    let flipped_resolved = assembler.resolve([100.0, 100.0], true);
    assert_eq!(flipped_resolved[0].position[0], 95.0);
}
