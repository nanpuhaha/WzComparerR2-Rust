use wz_charasim::avatar::{AssembledFrame, AssembledLayer, AvatarPartKind};
use wz_charasim::mount_chair::{BossMobModel, ChairFrame, ChairModel, MountFrame, MountModel};

#[test]
fn test_chair_avatar_layering_assembly() {
    let mut chair = ChairModel::new(3010000, "Comfortable Wooden Chair");
    chair.frames.push(ChairFrame {
        sit_anchor: (15, 25),
        back_layers: vec![AssembledLayer {
            layer_name: "chairBack".into(),
            z_index: -5,
            part_kind: AvatarPartKind::Body,
            part_id: 3010000,
            position: (0, 0),
            origin: (50, 80),
            width: 100,
            height: 120,
            flip_x: false,
            delay: 100,
            canvas_node: None,
            rgba_data: None,
        }],
        front_layers: vec![AssembledLayer {
            layer_name: "chairFront".into(),
            z_index: 5,
            part_kind: AvatarPartKind::Body,
            part_id: 3010000,
            position: (5, 50),
            origin: (45, 30),
            width: 90,
            height: 40,
            flip_x: false,
            delay: 100,
            canvas_node: None,
            rgba_data: None,
        }],
        delay: 100,
    });

    let avatar_frame = AssembledFrame {
        layers: vec![AssembledLayer {
            layer_name: "body".into(),
            z_index: 0,
            part_kind: AvatarPartKind::Body,
            part_id: 2000,
            position: (0, 0),
            origin: (20, 30),
            width: 40,
            height: 60,
            flip_x: false,
            delay: 100,
            canvas_node: None,
            rgba_data: None,
        }],
        bounds: (0, 0, 40, 60),
        delay: 100,
    };

    let assembled = chair.assemble_with_avatar(0, &avatar_frame);

    // Should have 3 layers: back chair -> avatar (shifted) -> front chair
    assert_eq!(assembled.layers.len(), 3);
    assert_eq!(assembled.layers[0].layer_name, "chairBack");
    assert_eq!(assembled.layers[1].layer_name, "body");
    assert_eq!(assembled.layers[2].layer_name, "chairFront");

    // Avatar position shifted by sit_anchor (15, 25)
    assert_eq!(assembled.layers[1].position, (15, 25));
}

#[test]
fn test_mount_avatar_alignment_assembly() {
    let mut mount = MountModel::new(1902000, "Rider Ostrich");
    mount.actions.insert(
        "stand1".into(),
        vec![MountFrame {
            navel_anchor: (10, 40),
            back_layers: vec![AssembledLayer {
                layer_name: "tamingMobBack".into(),
                z_index: 0,
                part_kind: AvatarPartKind::Body,
                part_id: 1902000,
                position: (0, 10),
                origin: (30, 50),
                width: 80,
                height: 100,
                flip_x: false,
                delay: 120,
                canvas_node: None,
                rgba_data: None,
            }],
            front_layers: vec![],
            delay: 120,
        }],
    );

    let avatar_frame = AssembledFrame {
        layers: vec![AssembledLayer {
            layer_name: "character".into(),
            z_index: 0,
            part_kind: AvatarPartKind::Body,
            part_id: 2000,
            position: (0, 0),
            origin: (15, 30),
            width: 30,
            height: 50,
            flip_x: false,
            delay: 120,
            canvas_node: None,
            rgba_data: None,
        }],
        bounds: (0, 0, 30, 50),
        delay: 120,
    };

    let assembled = mount.assemble_with_avatar("stand1", 0, &avatar_frame);

    assert_eq!(assembled.layers.len(), 2);
    assert_eq!(assembled.layers[0].layer_name, "tamingMobBack");
    assert_eq!(assembled.layers[1].layer_name, "character");

    // Avatar offset by navel anchor (10, 40)
    assert_eq!(assembled.layers[1].position, (10, 40));
}

#[test]
fn test_boss_mob_actions() {
    let mut boss = BossMobModel::new(8880000, "Lucid");
    let stand_frames = vec![AssembledFrame {
        layers: vec![],
        bounds: (-100, -150, 200, 300),
        delay: 100,
    }];
    boss.actions.insert("stand".into(), stand_frames);

    assert_eq!(boss.name, "Lucid");
    assert_eq!(boss.action_names(), vec!["stand".to_string()]);
    assert!(boss.get_frame("stand", 0).is_some());
    assert!(boss.get_frame("stand", 1).is_none());
}
