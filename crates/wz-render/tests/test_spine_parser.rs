use wz_render::spine::{
    parse_skeleton_binary, parse_skeleton_json, Attachment, BlendMode, MeshVertices, SpineAtlas,
    Timeline, TimelineCurve,
};

#[test]
fn test_parse_spine_json_skeleton() {
    let json_text = r#"{
        "skeleton": {
            "spine": "3.8.99",
            "hash": "test_hash_123",
            "width": 300,
            "height": 400,
            "fps": 60
        },
        "bones": [
            { "name": "root" },
            { "name": "hip", "parent": "root", "x": 0, "y": 100, "rotation": 90, "length": 50 },
            { "name": "torso", "parent": "hip", "x": 50, "y": 0, "rotation": 0, "length": 60 }
        ],
        "slots": [
            { "name": "torso_slot", "bone": "torso", "attachment": "torso_mesh", "color": "ff0000ff", "blend": "additive" },
            { "name": "hip_slot", "bone": "hip", "attachment": "hip_reg", "color": "ffffffff" }
        ],
        "skins": [
            {
                "name": "default",
                "attachments": {
                    "hip_slot": {
                        "hip_reg": {
                            "type": "region",
                            "x": 10,
                            "y": 20,
                            "scaleX": 1.2,
                            "scaleY": 1.2,
                            "rotation": 45,
                            "width": 50,
                            "height": 50,
                            "color": "ffffff80"
                        }
                    },
                    "torso_slot": {
                        "torso_mesh": {
                            "type": "mesh",
                            "width": 100,
                            "height": 120,
                            "uvs": [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
                            "triangles": [0, 1, 2, 0, 2, 3],
                            "vertices": [
                                1, 1, 0.0, 0.0, 1.0,
                                1, 2, 50.0, 0.0, 1.0,
                                2, 1, 0.0, 50.0, 0.5, 2, 50.0, 50.0, 0.5,
                                1, 1, -50.0, 50.0, 1.0
                            ]
                        }
                    }
                }
            }
        ],
        "animations": {
            "walk": {
                "bones": {
                    "hip": {
                        "rotate": [
                            { "time": 0.0, "angle": 0.0 },
                            { "time": 0.5, "angle": 30.0, "curve": [0.25, 0.0, 0.75, 1.0] },
                            { "time": 1.0, "angle": 0.0 }
                        ],
                        "translate": [
                            { "time": 0.0, "x": 0.0, "y": 0.0 },
                            { "time": 1.0, "x": 20.0, "y": 0.0 }
                        ]
                    }
                },
                "slots": {
                    "torso_slot": {
                        "color": [
                            { "time": 0.0, "color": "ffffffff" },
                            { "time": 1.0, "color": "00ffffff" }
                        ]
                    }
                }
            }
        }
    }"#;

    let skeleton = parse_skeleton_json(json_text).expect("valid Spine JSON should parse");

    assert_eq!(skeleton.version, "3.8.99");
    assert_eq!(skeleton.hash.as_deref(), Some("test_hash_123"));
    assert_eq!(skeleton.width, 300.0);
    assert_eq!(skeleton.height, 400.0);
    assert_eq!(skeleton.fps, 60.0);

    // Bones
    assert_eq!(skeleton.bones.len(), 3);
    assert_eq!(skeleton.bones[0].name, "root");
    assert_eq!(skeleton.bones[0].parent_index, None);

    assert_eq!(skeleton.bones[1].name, "hip");
    assert_eq!(skeleton.bones[1].parent_index, Some(0));
    assert_eq!(skeleton.bones[1].rotation, 90.0);

    assert_eq!(skeleton.bones[2].name, "torso");
    assert_eq!(skeleton.bones[2].parent_index, Some(1));

    // Slots
    assert_eq!(skeleton.slots.len(), 2);
    let torso_slot = &skeleton.slots[0];
    assert_eq!(torso_slot.name, "torso_slot");
    assert_eq!(torso_slot.blend_mode, BlendMode::Additive);
    assert_eq!(torso_slot.color, [1.0, 0.0, 0.0, 1.0]);

    // Attachments
    let skin = skeleton
        .skins
        .get("default")
        .expect("default skin must exist");
    assert_eq!(skin.attachments.len(), 2);

    let hip_att = skin
        .attachments
        .get(&(1, "hip_reg".to_string()))
        .expect("hip_reg must exist");
    match hip_att {
        Attachment::Region(reg) => {
            assert_eq!(reg.name, "hip_reg");
            assert_eq!(reg.scale_x, 1.2);
            assert_eq!(reg.rotation, 45.0);
            assert_eq!(reg.color[3], 128.0 / 255.0);
        }
        _ => panic!("hip_reg should be RegionAttachment"),
    }

    let torso_att = skin
        .attachments
        .get(&(0, "torso_mesh".to_string()))
        .expect("torso_mesh must exist");
    match torso_att {
        Attachment::Mesh(mesh) => {
            assert_eq!(mesh.name, "torso_mesh");
            assert_eq!(mesh.triangles, vec![0, 1, 2, 0, 2, 3]);
            assert_eq!(mesh.uvs.len(), 4);
            match &mesh.vertices {
                MeshVertices::Weighted(w_list) => {
                    assert_eq!(w_list.len(), 4);
                    // Third vertex has 2 bones
                    assert_eq!(w_list[2].len(), 2);
                    assert_eq!(w_list[2][0].weight, 0.5);
                    assert_eq!(w_list[2][1].weight, 0.5);
                }
                _ => panic!("torso_mesh should have Weighted vertices"),
            }
        }
        _ => panic!("torso_mesh should be MeshAttachment"),
    }

    // Animation
    let walk_anim = skeleton
        .animations
        .get("walk")
        .expect("walk animation must exist");
    assert_eq!(walk_anim.duration, 1.0);
    assert_eq!(walk_anim.timelines.len(), 3);

    let mut found_bezier = false;
    for tl in &walk_anim.timelines {
        if let Timeline::Rotate { keys, .. } = tl {
            assert_eq!(keys.len(), 3);
            if let TimelineCurve::Bezier { cx1, cy1, cx2, cy2 } = keys[1].curve {
                assert_eq!(cx1, 0.25);
                assert_eq!(cy1, 0.0);
                assert_eq!(cx2, 0.75);
                assert_eq!(cy2, 1.0);
                found_bezier = true;
            }
        }
    }
    assert!(found_bezier, "bezier curve keyframe should be preserved");
}

#[test]
fn test_parse_spine_atlas() {
    let atlas_text = r#"
character.png
size: 1024,1024
format: RGBA8888
filter: Linear,Linear
repeat: none
head_part
  rotate: false
  xy: 2, 2
  size: 64, 64
  orig: 64, 64
  offset: 0, 0
  index: -1
body_part
  rotate: false
  xy: 70, 2
  size: 128, 128
  orig: 128, 128
  offset: 0, 0
  index: -1
"#;

    let atlas = SpineAtlas::parse(atlas_text).expect("valid atlas text should parse");
    assert_eq!(atlas.pages.len(), 1);
    assert_eq!(atlas.pages[0].name, "character.png");
    assert_eq!(atlas.pages[0].width, 1024);
    assert_eq!(atlas.pages[0].height, 1024);

    assert_eq!(atlas.regions.len(), 2);
    let head = atlas
        .find_region("head_part")
        .expect("head_part region must exist");
    assert_eq!(head.x, 2);
    assert_eq!(head.y, 2);
    assert_eq!(head.width, 64);
    assert_eq!(head.height, 64);

    let uv = head.uv_bounds(1024, 1024);
    assert!((uv[0] - 2.0 / 1024.0).abs() < 1e-5);
    assert!((uv[1] - 2.0 / 1024.0).abs() < 1e-5);
    assert!((uv[2] - 66.0 / 1024.0).abs() < 1e-5);
    assert!((uv[3] - 66.0 / 1024.0).abs() < 1e-5);
}

#[test]
fn test_parse_spine_binary_skeleton() {
    // Construct minimal binary Spine 3.8 header
    let mut binary_bytes = Vec::new();
    binary_bytes.extend_from_slice(&0x12345678u32.to_be_bytes()); // hash
                                                                  // Spine version string: varint length 4, "3.8"
    binary_bytes.push(4);
    binary_bytes.extend_from_slice(b"3.8");
    // x, y, width, height (floats)
    binary_bytes.extend_from_slice(&0.0f32.to_bits().to_be_bytes());
    binary_bytes.extend_from_slice(&0.0f32.to_bits().to_be_bytes());
    binary_bytes.extend_from_slice(&200.0f32.to_bits().to_be_bytes());
    binary_bytes.extend_from_slice(&200.0f32.to_bits().to_be_bytes());
    // nonessential: false
    binary_bytes.push(0);
    // string table count: 0
    binary_bytes.push(0);
    // bone count: 1
    binary_bytes.push(1);
    // bone name: len 5, "root"
    binary_bytes.push(5);
    binary_bytes.extend_from_slice(b"root");
    // rotation, x, y, scaleX, scaleY, shearX, shearY, length (8 floats)
    for _ in 0..8 {
        binary_bytes.extend_from_slice(&0.0f32.to_bits().to_be_bytes());
    }
    // transformMode: normal (0)
    binary_bytes.push(0);
    // slot count: 0
    binary_bytes.push(0);
    // skin attachments: 0
    binary_bytes.push(0);
    // anim count: 0
    binary_bytes.push(0);

    let skeleton =
        parse_skeleton_binary(&binary_bytes).expect("valid binary skeleton should parse");
    assert_eq!(skeleton.version, "3.8");
    assert_eq!(skeleton.width, 200.0);
    assert_eq!(skeleton.height, 200.0);
    assert_eq!(skeleton.bones.len(), 1);
    assert_eq!(skeleton.bones[0].name, "root");
}
