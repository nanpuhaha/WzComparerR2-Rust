use std::sync::Arc;
use wz_render::spine::{
    parse_skeleton_binary, parse_skeleton_json, Skeleton, SpineVersion, Timeline, TimelineCurve,
};

#[test]
fn test_spine_4_0_json_format_compatibility() {
    // Spine 4.0 JSON: uses "value" instead of "angle" in rotate keys,
    // c1..c4 bezier curve keys, and "rgba" slot timelines.
    let json_text = r#"{
        "skeleton": {
            "spine": "4.0.64",
            "hash": "spine_4_0_hash",
            "width": 250,
            "height": 350,
            "fps": 60
        },
        "bones": [
            { "name": "root" },
            { "name": "body", "parent": "root", "x": 0, "y": 80, "rotation": 0 }
        ],
        "slots": [
            { "name": "body_slot", "bone": "body", "attachment": "body_img", "color": "ffffffff" }
        ],
        "skins": [
            {
                "name": "default",
                "attachments": {
                    "body_slot": {
                        "body_img": {
                            "type": "region",
                            "x": 0,
                            "y": 0,
                            "width": 64,
                            "height": 64
                        }
                    }
                }
            }
        ],
        "animations": {
            "idle": {
                "bones": {
                    "body": {
                        "rotate": [
                            { "time": 0.0, "value": 0.0 },
                            { "time": 0.5, "value": 15.0, "c1": 0.25, "c2": 0.0, "c3": 0.75, "c4": 1.0 },
                            { "time": 1.0, "value": 0.0 }
                        ],
                        "translate": [
                            { "time": 0.0, "x": 0.0, "y": 0.0 },
                            { "time": 1.0, "x": 10.0, "y": -5.0 }
                        ]
                    }
                },
                "slots": {
                    "body_slot": {
                        "rgba": [
                            { "time": 0.0, "color": "ffffffff" },
                            { "time": 0.5, "color": "ff8080ff", "c1": 0.0, "c2": 0.0, "c3": 1.0, "c4": 1.0 },
                            { "time": 1.0, "color": "ffffffff" }
                        ]
                    }
                }
            }
        }
    }"#;

    let skeleton = parse_skeleton_json(json_text).expect("Spine 4.0 JSON should parse seamlessly");

    assert_eq!(skeleton.version, "4.0.64");
    assert_eq!(skeleton.version_enum(), SpineVersion::V4_0);
    assert!(skeleton.version_enum().is_v4());

    assert_eq!(skeleton.bones.len(), 2);
    assert_eq!(skeleton.slots.len(), 1);

    let anim = skeleton
        .animations
        .get("idle")
        .expect("animation 'idle' must exist");
    assert_eq!(anim.duration, 1.0);

    // Verify Rotate timeline with c1..c4 Bezier curve
    let mut found_rotate = false;
    let mut found_color = false;
    for tl in &anim.timelines {
        match tl {
            Timeline::Rotate { bone_index, keys } => {
                assert_eq!(*bone_index, 1);
                assert_eq!(keys.len(), 3);
                assert_eq!(keys[0].angle, 0.0);
                assert_eq!(keys[1].angle, 15.0);
                match keys[1].curve {
                    TimelineCurve::Bezier { cx1, cy1, cx2, cy2 } => {
                        assert!((cx1 - 0.25).abs() < 1e-4);
                        assert!((cy1 - 0.0).abs() < 1e-4);
                        assert!((cx2 - 0.75).abs() < 1e-4);
                        assert!((cy2 - 1.0).abs() < 1e-4);
                    }
                    _ => panic!("expected Bezier curve on rotate key 1"),
                }
                found_rotate = true;
            }
            Timeline::Color { slot_index, keys } => {
                assert_eq!(*slot_index, 0);
                assert_eq!(keys.len(), 3);
                found_color = true;
            }
            _ => {}
        }
    }
    assert!(found_rotate);
    assert!(found_color);

    // Runtime test
    let mut runtime = Skeleton::new(Arc::new(skeleton));
    runtime.update_world_transform();
    assert_eq!(runtime.bones[1].world_y, 80.0);
}

#[test]
fn test_spine_4_1_json_format_compatibility() {
    // Spine 4.1 JSON: sequence attachment metadata and stepped curve numbers
    let json_text = r#"{
        "skeleton": {
            "spine": "4.1.20",
            "width": 100,
            "height": 100
        },
        "bones": [
            { "name": "root" }
        ],
        "slots": [
            { "name": "seq_slot", "bone": "root", "attachment": "frame_0" }
        ],
        "skins": [
            {
                "name": "default",
                "attachments": {
                    "seq_slot": {
                        "frame_0": {
                            "type": "region",
                            "width": 32,
                            "height": 32,
                            "sequence": {
                                "count": 4,
                                "start": 0,
                                "digits": 1,
                                "setupIndex": 0
                            }
                        }
                    }
                }
            }
        ],
        "animations": {
            "play": {
                "bones": {
                    "root": {
                        "scale": [
                            { "time": 0.0, "x": 1.0, "y": 1.0 },
                            { "time": 0.5, "x": 2.0, "y": 2.0, "curve": 1 },
                            { "time": 1.0, "x": 1.0, "y": 1.0 }
                        ]
                    }
                }
            }
        }
    }"#;

    let skeleton = parse_skeleton_json(json_text).expect("Spine 4.1 JSON should parse seamlessly");
    assert_eq!(skeleton.version, "4.1.20");
    assert_eq!(skeleton.version_enum(), SpineVersion::V4_1);
    assert!(skeleton.version_enum().is_v4());

    let anim = skeleton
        .animations
        .get("play")
        .expect("animation 'play' must exist");
    for tl in &anim.timelines {
        if let Timeline::Scale { keys, .. } = tl {
            assert_eq!(keys[1].curve, TimelineCurve::Stepped);
        }
    }
}

#[test]
fn test_spine_4_0_binary_format_compatibility() {
    // Synthetic Spine 4.0 binary payload
    let mut data = Vec::new();
    // 1. Hash (i32)
    data.extend_from_slice(&12345678i32.to_be_bytes());
    // 2. Version: "4.0.50" (len = 6 + 1 = 7)
    data.push(7);
    data.extend_from_slice(b"4.0.50");
    // x, y, width, height (f32)
    data.extend_from_slice(&0.0f32.to_bits().to_be_bytes());
    data.extend_from_slice(&0.0f32.to_bits().to_be_bytes());
    data.extend_from_slice(&100.0f32.to_bits().to_be_bytes());
    data.extend_from_slice(&200.0f32.to_bits().to_be_bytes());
    // nonessential: false
    data.push(0);

    // Strings count: 0
    data.push(0);

    // Bones count: 1
    data.push(1);
    // bone 0 name (len 4 + 1 = 5, "root")
    data.push(5);
    data.extend_from_slice(b"root");
    // rotation, x, y, scaleX, scaleY, shearX, shearY, length
    for &val in &[
        0.0f32, 10.0f32, 20.0f32, 1.0f32, 1.0f32, 0.0f32, 0.0f32, 50.0f32,
    ] {
        data.extend_from_slice(&val.to_bits().to_be_bytes());
    }
    // transformMode: normal (0)
    data.push(0);

    // Slots count: 0
    data.push(0);
    // Skins count / slot_att_count: 0
    data.push(0);

    // Animations count: 1 ("walk")
    data.push(1);
    // anim name: len 4 + 1 = 5, "walk"
    data.push(5);
    data.extend_from_slice(b"walk");
    // slot timelines: 0
    data.push(0);
    // bone timelines count: 1
    data.push(1);
    // bone index: 0
    data.push(0);
    // timeline count for this bone: 1
    data.push(1);
    // timeline type: 0 (Rotate)
    data.push(0);
    // frame count: 2
    data.push(2);
    // Frame 0: time: 0.0, angle: 0.0, curve: linear (0)
    data.extend_from_slice(&0.0f32.to_bits().to_be_bytes());
    data.extend_from_slice(&0.0f32.to_bits().to_be_bytes());
    data.push(0); // linear
                  // Frame 1: time: 1.0, angle: 90.0, curve: bezier (2) + cx1, cy1, cx2, cy2
    data.extend_from_slice(&1.0f32.to_bits().to_be_bytes());
    data.extend_from_slice(&90.0f32.to_bits().to_be_bytes());
    data.push(2); // bezier
    data.extend_from_slice(&0.25f32.to_bits().to_be_bytes());
    data.extend_from_slice(&0.0f32.to_bits().to_be_bytes());
    data.extend_from_slice(&0.75f32.to_bits().to_be_bytes());
    data.extend_from_slice(&1.0f32.to_bits().to_be_bytes());

    let skeleton = parse_skeleton_binary(&data).expect("Spine 4.0 binary should parse");
    assert_eq!(skeleton.version, "4.0.50");
    assert_eq!(skeleton.version_enum(), SpineVersion::V4_0);
    assert_eq!(skeleton.bones.len(), 1);
    assert_eq!(skeleton.bones[0].x, 10.0);
    assert_eq!(skeleton.bones[0].y, 20.0);

    let anim = skeleton
        .animations
        .get("walk")
        .expect("animation must exist");
    if let Timeline::Rotate { keys, .. } = &anim.timelines[0] {
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].curve, TimelineCurve::Linear);
        match keys[1].curve {
            TimelineCurve::Bezier { cx1, cy1, cx2, cy2 } => {
                assert!((cx1 - 0.25).abs() < 1e-4);
                assert!((cy1 - 0.0).abs() < 1e-4);
                assert!((cx2 - 0.75).abs() < 1e-4);
                assert!((cy2 - 1.0).abs() < 1e-4);
            }
            _ => panic!("expected Bezier curve on frame 1"),
        }
    } else {
        panic!("expected Rotate timeline");
    }
}
