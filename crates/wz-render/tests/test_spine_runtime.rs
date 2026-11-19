use std::sync::Arc;
use wz_render::batch::SpriteBatch;
use wz_render::spine::{
    parse_skeleton_json, AnimationState, BoneWeight, MeshAttachment, MeshVertices, Skeleton,
    SpineAtlas, SpineRenderer,
};

#[test]
fn test_spine_bone_hierarchy_transform() {
    let json_text = r#"{
        "skeleton": { "spine": "3.8", "width": 100, "height": 100 },
        "bones": [
            { "name": "root", "x": 100, "y": 200 },
            { "name": "child", "parent": "root", "x": 50, "y": 0, "rotation": 90, "scaleX": 2.0, "scaleY": 1.0 },
            { "name": "subchild", "parent": "child", "x": 30, "y": 0 }
        ],
        "slots": [],
        "skins": [{ "name": "default" }]
    }"#;

    let skel_data = Arc::new(parse_skeleton_json(json_text).unwrap());
    let mut skeleton = Skeleton::new(skel_data);
    skeleton.update_world_transform();

    // Root bone world transform
    let root = &skeleton.bones[0];
    assert_eq!(root.world_x, 100.0);
    assert_eq!(root.world_y, 200.0);

    // Child bone world transform: root_x + 50 = 150, root_y = 200
    let child = &skeleton.bones[1];
    assert_eq!(child.world_x, 150.0);
    assert_eq!(child.world_y, 200.0);

    // Subchild bone is rotated 90 deg by child, so x: 30 along child's rotation moves in +Y direction!
    let subchild = &skeleton.bones[2];
    assert!((subchild.world_x - 150.0).abs() < 1e-4);
    assert!((subchild.world_y - (200.0 + 30.0 * 2.0)).abs() < 1e-4); // scaleX=2.0
}

#[test]
fn test_spine_mesh_skinning_vertices() {
    let json_text = r#"{
        "skeleton": { "spine": "3.8" },
        "bones": [
            { "name": "root" },
            { "name": "bone1", "parent": "root", "x": 0, "y": 0 },
            { "name": "bone2", "parent": "root", "x": 100, "y": 0 }
        ],
        "slots": [
            { "name": "skin_slot", "bone": "root", "attachment": "mesh1" }
        ],
        "skins": [{ "name": "default" }]
    }"#;

    let skel_data = Arc::new(parse_skeleton_json(json_text).unwrap());
    let mut skeleton = Skeleton::new(skel_data);

    // Move bone2 to (200, 0)
    skeleton.bones[2].x = 200.0;
    skeleton.update_world_transform();

    let weighted_mesh = MeshAttachment {
        name: "mesh1".into(),
        path: "mesh1".into(),
        vertices: MeshVertices::Weighted(vec![
            // Vertex 0: 100% bone 1 (0, 0)
            vec![BoneWeight {
                bone_index: 1,
                weight: 1.0,
                local_pos: [10.0, 10.0],
            }],
            // Vertex 1: 50% bone 1, 50% bone 2
            vec![
                BoneWeight {
                    bone_index: 1,
                    weight: 0.5,
                    local_pos: [0.0, 0.0],
                },
                BoneWeight {
                    bone_index: 2,
                    weight: 0.5,
                    local_pos: [0.0, 0.0],
                },
            ],
        ]),
        triangles: vec![0, 1, 0],
        uvs: vec![[0.0, 0.0], [1.0, 1.0]],
        hull: 2,
        edges: vec![],
        width: 100.0,
        height: 100.0,
        color: [1.0, 1.0, 1.0, 1.0],
    };

    let (vertices, triangles) = skeleton.compute_mesh_vertices(0, &weighted_mesh);
    assert_eq!(triangles.len(), 3);
    assert_eq!(vertices.len(), 2);

    // Vertex 0: bone 1 at (0,0) + (10,10) = (10, 10)
    assert_eq!(vertices[0].position, [10.0, 10.0]);

    // Vertex 1: 0.5*(0,0) + 0.5*(200,0) = (100, 0)
    assert_eq!(vertices[1].position, [100.0, 0.0]);
}

#[test]
fn test_spine_animation_interpolation() {
    let json_text = r#"{
        "skeleton": { "spine": "3.8" },
        "bones": [
            { "name": "root" },
            { "name": "arm", "parent": "root", "rotation": 0 }
        ],
        "slots": [],
        "skins": [{ "name": "default" }],
        "animations": {
            "swing": {
                "bones": {
                    "arm": {
                        "rotate": [
                            { "time": 0.0, "angle": 0.0 },
                            { "time": 1.0, "angle": 90.0 }
                        ]
                    }
                }
            }
        }
    }"#;

    let skel_data = Arc::new(parse_skeleton_json(json_text).unwrap());
    let mut skeleton = Skeleton::new(Arc::clone(&skel_data));
    let mut anim_state = AnimationState::new();

    let swing = skel_data.animations.get("swing").unwrap().clone();
    anim_state.set_animation(swing, true);

    // At t = 0.5s (halfway through linear interpolation)
    anim_state.update(0.5);
    anim_state.apply(&mut skeleton);

    let arm = &skeleton.bones[1];
    assert!((arm.rotation - 45.0).abs() < 1e-4);
}

#[test]
fn test_spine_renderer_batch_draw() {
    let json_text = r#"{
        "skeleton": { "spine": "3.8" },
        "bones": [
            { "name": "root" }
        ],
        "slots": [
            { "name": "slot0", "bone": "root", "attachment": "box" }
        ],
        "skins": [
            {
                "name": "default",
                "attachments": {
                    "slot0": {
                        "box": {
                            "type": "region",
                            "width": 50,
                            "height": 50
                        }
                    }
                }
            }
        ]
    }"#;

    let skel_data = Arc::new(parse_skeleton_json(json_text).unwrap());
    let skeleton = Skeleton::new(skel_data);
    let atlas = SpineAtlas::default();
    let mut batch = SpriteBatch::new();

    SpineRenderer::draw_skeleton(&skeleton, &atlas, &mut batch, [10.0, 20.0]);

    assert_eq!(batch.quad_count(), 1);
    assert_eq!(batch.vertex_count(), 4);
    assert_eq!(batch.index_count(), 6);
}
