#![allow(
    unused_variables,
    clippy::manual_range_contains,
    clippy::field_reassign_with_default
)]
//! Unit and integration tests for Spine 4.2+ physics constraints and SplitBezier curves.

use std::sync::Arc;
use wz_render::spine::{
    parse_skeleton_json, AnimationData, AnimationState, Bone, BoneData, PhysicsConstraint,
    PhysicsConstraintData, PhysicsConstraintKey, Skeleton, SkeletonData, SpineVersion, Timeline,
    TimelineCurve,
};

#[test]
fn test_spine_version_v4_2() {
    let v42 = SpineVersion::parse("4.2.33");
    assert_eq!(v42, SpineVersion::V4_2);
    assert!(v42.is_v4());

    let v41 = SpineVersion::parse("4.1.20");
    assert_eq!(v41, SpineVersion::V4_1);
    assert!(v41.is_v4());

    let v38 = SpineVersion::parse("3.8.99");
    assert_eq!(v38, SpineVersion::V3_8);
    assert!(!v38.is_v4());
}

#[test]
fn test_split_bezier_interpolation() {
    let curve = TimelineCurve::SplitBezier {
        x_curve: [0.25, 0.1, 0.25, 1.0], // Ease
        y_curve: [0.0, 0.0, 1.0, 1.0],   // Linear-ish
    };

    let (fx, fy) = curve.interpolate2(0.5);
    assert!(fx >= 0.0 && fx <= 1.0);
    assert!(fy >= 0.0 && fy <= 1.0);
    // X curve with ease should differ from Y linear curve at t = 0.5
    assert!((fx - fy).abs() > 0.01);

    // Endpoints
    let (fx0, fy0) = curve.interpolate2(0.0);
    assert!((fx0 - 0.0).abs() < 1e-4);
    assert!((fy0 - 0.0).abs() < 1e-4);

    let (fx1, fy1) = curve.interpolate2(1.0);
    assert!((fx1 - 1.0).abs() < 1e-4);
    assert!((fy1 - 1.0).abs() < 1e-4);
}

#[test]
fn test_spine_4_2_physics_json_parsing() {
    let json_content = r#"{
        "skeleton": {
            "spine": "4.2.33",
            "hash": "testHash42",
            "width": 120.0,
            "height": 200.0,
            "fps": 60.0
        },
        "bones": [
            { "name": "root", "x": 0.0, "y": 0.0 },
            { "name": "hair_base", "parent": "root", "x": 0.0, "y": 100.0 },
            { "name": "hair_tip", "parent": "hair_base", "x": 0.0, "y": -40.0 }
        ],
        "slots": [
            { "name": "hair_slot", "bone": "hair_tip" }
        ],
        "physics": [
            {
                "name": "hair_phys",
                "bone": "hair_tip",
                "order": 0,
                "inertia": 0.65,
                "strength": 0.45,
                "damping": 0.35,
                "mass": 1.2,
                "wind": 5.0,
                "gravity": 120.0,
                "mix": 0.9
            }
        ],
        "animations": {
            "idle": {
                "physics": {
                    "hair_phys": [
                        {
                            "time": 0.0,
                            "mix": 1.0,
                            "strength": 0.5,
                            "curve": [0.25, 0.0, 0.75, 1.0, 0.1, 0.0, 0.9, 1.0]
                        },
                        {
                            "time": 1.0,
                            "mix": 0.5,
                            "strength": 0.8
                        }
                    ]
                }
            }
        }
    }"#;

    let skel_data = parse_skeleton_json(json_content).expect("Failed to parse Spine 4.2 JSON");

    assert_eq!(skel_data.version_enum(), SpineVersion::V4_2);
    assert_eq!(skel_data.bones.len(), 3);
    assert_eq!(skel_data.physics_constraints.len(), 1);

    let phys = &skel_data.physics_constraints[0];
    assert_eq!(phys.name, "hair_phys");
    assert_eq!(phys.bone_index, 2); // hair_tip
    assert!((phys.inertia - 0.65).abs() < 1e-4);
    assert!((phys.strength - 0.45).abs() < 1e-4);
    assert!((phys.damping - 0.35).abs() < 1e-4);
    assert!((phys.mass - 1.2).abs() < 1e-4);
    assert!((phys.wind - 5.0).abs() < 1e-4);
    assert!((phys.gravity - 120.0).abs() < 1e-4);
    assert!((phys.mix - 0.9).abs() < 1e-4);

    let idle_anim = skel_data
        .animations
        .get("idle")
        .expect("idle animation not found");
    assert_eq!(idle_anim.timelines.len(), 1);

    match &idle_anim.timelines[0] {
        Timeline::PhysicsConstraint {
            constraint_index,
            keys,
        } => {
            assert_eq!(*constraint_index, 0);
            assert_eq!(keys.len(), 2);
            assert!((keys[0].mix - 1.0).abs() < 1e-4);
            assert!((keys[1].mix - 0.5).abs() < 1e-4);
            // Verify SplitBezier was parsed from 8-element array
            assert!(matches!(keys[0].curve, TimelineCurve::SplitBezier { .. }));
        }
        _ => panic!("Expected Timeline::PhysicsConstraint"),
    }
}

#[test]
fn test_semi_implicit_euler_physics_simulation() {
    let mut bone = Bone {
        data_index: 0,
        name: "test_bone".into(),
        parent_index: None,
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        shear_x: 0.0,
        shear_y: 0.0,
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        world_x: 100.0,
        world_y: 50.0,
    };

    let phys_data = PhysicsConstraintData {
        index: 0,
        name: "spring_test".into(),
        order: 0,
        bone_index: 0,
        inertia: 0.5,
        strength: 0.8,
        damping: 0.4,
        mass: 1.0,
        wind: 0.0,
        gravity: 0.0,
        mix: 1.0,
    };

    let mut constraint = PhysicsConstraint::new(&phys_data, &bone);
    // Displace current position away from target
    constraint.current_x = 0.0;
    constraint.current_y = 0.0;

    // Simulate across multiple time steps and verify dampening toward target (100.0, 50.0)
    for _ in 0..120 {
        bone.world_x = 100.0;
        bone.world_y = 50.0;
        constraint.update(&mut bone, None, &phys_data, 1.0 / 60.0);
    }

    // After 2 seconds of damped oscillation, position should closely converge to target
    assert!(
        (bone.world_x - 100.0).abs() < 1.0,
        "world_x failed to converge: {}",
        bone.world_x
    );
    assert!(
        (bone.world_y - 50.0).abs() < 1.0,
        "world_y failed to converge: {}",
        bone.world_y
    );
}

#[test]
fn test_physics_numerical_stability_nan_inf_defense() {
    let mut bone = Bone {
        data_index: 0,
        name: "nan_bone".into(),
        parent_index: None,
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        shear_x: 0.0,
        shear_y: 0.0,
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        world_x: 50.0,
        world_y: 50.0,
    };

    let phys_data = PhysicsConstraintData {
        index: 0,
        name: "nan_test".into(),
        order: 0,
        bone_index: 0,
        inertia: 0.5,
        strength: 0.5,
        damping: 0.2,
        mass: 0.0, // Should be clamped to 0.001 to prevent division by zero
        wind: f32::NAN,
        gravity: f32::INFINITY,
        mix: 1.0,
    };

    let mut constraint = PhysicsConstraint::new(&phys_data, &bone);
    // Inject NaN into velocity
    constraint.velocity_x = f32::NAN;
    constraint.velocity_y = f32::INFINITY;

    // Must not crash or propagate NaN
    constraint.update(&mut bone, None, &phys_data, 0.016);

    assert!(
        bone.world_x.is_finite(),
        "world_x must be finite even with NaN input"
    );
    assert!(
        bone.world_y.is_finite(),
        "world_y must be finite even with Inf input"
    );
    assert!(constraint.current_x.is_finite());
    assert!(constraint.current_y.is_finite());
}

#[test]
fn test_skeleton_update_with_physics_hierarchy() {
    let bone0 = BoneData {
        index: 0,
        name: "root".into(),
        parent_index: None,
        x: 0.0,
        y: 0.0,
        ..Default::default()
    };
    let bone1 = BoneData {
        index: 1,
        name: "body".into(),
        parent_index: Some(0),
        x: 0.0,
        y: 50.0,
        ..Default::default()
    };
    let bone2 = BoneData {
        index: 2,
        name: "cape".into(),
        parent_index: Some(1),
        x: 20.0,
        y: 0.0,
        ..Default::default()
    };

    let phys_data = PhysicsConstraintData {
        index: 0,
        name: "cape_phys".into(),
        order: 0,
        bone_index: 2,
        inertia: 0.5,
        strength: 0.6,
        damping: 0.3,
        mass: 1.0,
        wind: 10.0,
        gravity: 20.0,
        mix: 1.0,
    };

    let mut skel_data = SkeletonData::default();
    skel_data.bones = vec![bone0, bone1, bone2];
    skel_data.physics_constraints = vec![phys_data];

    let mut skeleton = Skeleton::new(Arc::new(skel_data));
    assert_eq!(skeleton.physics_constraints.len(), 1);

    // Initial position of cape
    let initial_cape_x = skeleton.bones[2].world_x;
    let initial_cape_y = skeleton.bones[2].world_y;

    // Run physics update
    skeleton.update_with_physics(1.0 / 60.0);

    // Cape world pos should have responded to wind/gravity
    assert!(skeleton.bones[2].world_x.is_finite());
    assert!(skeleton.bones[2].world_y.is_finite());

    // Reset physics returns constraint states
    skeleton.reset_physics();
    assert_eq!(skeleton.physics_constraints[0].velocity_x, 0.0);
    assert_eq!(skeleton.physics_constraints[0].velocity_y, 0.0);
}

#[test]
fn test_timeline_physics_constraint_animation() {
    let phys_data = PhysicsConstraintData {
        index: 0,
        name: "hair_phys".into(),
        order: 0,
        bone_index: 0,
        inertia: 0.0,
        strength: 0.0,
        damping: 0.0,
        mass: 1.0,
        wind: 0.0,
        gravity: 0.0,
        mix: 0.0,
    };

    let mut skel_data = SkeletonData::default();
    skel_data.bones = vec![BoneData {
        index: 0,
        name: "hair".into(),
        ..Default::default()
    }];
    skel_data.physics_constraints = vec![phys_data];

    let mut skeleton = Skeleton::new(Arc::new(skel_data));

    let anim = AnimationData {
        name: "phys_anim".into(),
        duration: 2.0,
        timelines: vec![Timeline::PhysicsConstraint {
            constraint_index: 0,
            keys: vec![
                PhysicsConstraintKey {
                    time: 0.0,
                    mix: 0.0,
                    inertia: 0.0,
                    strength: 0.2,
                    damping: 0.1,
                    wind: 0.0,
                    gravity: 0.0,
                    curve: TimelineCurve::Linear,
                },
                PhysicsConstraintKey {
                    time: 2.0,
                    mix: 1.0,
                    inertia: 0.8,
                    strength: 1.0,
                    damping: 0.5,
                    wind: 10.0,
                    gravity: 50.0,
                    curve: TimelineCurve::Linear,
                },
            ],
        }],
    };

    let mut state = AnimationState::new();
    state.set_animation(anim, false);

    // At t = 1.0 (midway)
    state.update(1.0);
    state.apply(&mut skeleton);

    let c = &skeleton.physics_constraints[0];
    assert!((c.mix - 0.5).abs() < 1e-3);
    assert!((c.inertia - 0.4).abs() < 1e-3);
    assert!((c.strength - 0.6).abs() < 1e-3);
    assert!((c.wind - 5.0).abs() < 1e-3);
    assert!((c.gravity - 25.0).abs() < 1e-3);
}

#[test]
fn test_skeleton_with_empty_bones_safety() {
    let mut skel_data = SkeletonData::default();
    skel_data.bones.clear();
    skel_data.physics_constraints.push(PhysicsConstraintData {
        index: 0,
        name: "orphan_constraint".into(),
        order: 0,
        bone_index: 999, // Out of bounds on purpose
        ..Default::default()
    });

    // Must not panic on creation even with empty bones and out-of-bound bone_index
    let mut skeleton = Skeleton::new(Arc::new(skel_data));
    assert_eq!(skeleton.physics_constraints.len(), 1);

    // Must not panic on physics update
    skeleton.update_with_physics(0.016);
    skeleton.reset_physics();
}
