use wz_core::node::{Value, Vec2};
use wz_core::tree::Tree;
use wz_render::animation::{AnimationClip, AnimationController, AnimationFrame, LoopMode};
use wz_render::origin::Origin;

#[test]
fn test_animation_loop_playback() {
    let f0 = AnimationFrame::new(0, 100, Origin::new(10, 20), 30, 30);
    let f1 = AnimationFrame::new(1, 150, Origin::new(10, 20), 30, 30);
    let f2 = AnimationFrame::new(2, 200, Origin::new(10, 20), 30, 30);

    let clip = AnimationClip::new("walk", vec![f0, f1, f2], LoopMode::Loop).expect("clip");
    assert_eq!(clip.total_duration_ms, 450);

    let mut controller = AnimationController::new(clip);
    assert_eq!(controller.current_frame_index(), 0);

    // Advance 50ms: still in f0 (0..100)
    controller.update(50);
    assert_eq!(controller.current_frame_index(), 0);

    // Advance another 60ms (total 110ms): in f1 (100..250)
    controller.update(60);
    assert_eq!(controller.current_frame_index(), 1);

    // Advance another 150ms (total 260ms): in f2 (250..450)
    controller.update(150);
    assert_eq!(controller.current_frame_index(), 2);

    // Advance another 200ms (total 460ms -> normalized 10ms): back to f0
    controller.update(200);
    assert_eq!(controller.current_frame_index(), 0);
}

#[test]
fn test_animation_once_playback() {
    let f0 = AnimationFrame::new(0, 100, Origin::default(), 10, 10);
    let f1 = AnimationFrame::new(1, 100, Origin::default(), 10, 10);

    let clip = AnimationClip::new("die", vec![f0, f1], LoopMode::Once).expect("clip");
    let mut controller = AnimationController::new(clip);

    controller.update(50);
    assert_eq!(controller.current_frame_index(), 0);
    assert!(controller.is_playing());

    controller.update(60);
    assert_eq!(controller.current_frame_index(), 1);
    assert!(controller.is_playing());

    // Advance beyond total duration (200ms)
    controller.update(200);
    assert_eq!(controller.current_frame_index(), 1);
    assert!(!controller.is_playing());
}

#[test]
fn test_animation_pingpong_playback() {
    let f0 = AnimationFrame::new(0, 100, Origin::default(), 10, 10);
    let f1 = AnimationFrame::new(1, 100, Origin::default(), 10, 10);
    let f2 = AnimationFrame::new(2, 100, Origin::default(), 10, 10);

    let clip = AnimationClip::new("idle", vec![f0, f1, f2], LoopMode::PingPong).expect("clip");
    let mut controller = AnimationController::new(clip);

    assert_eq!(controller.current_frame_index(), 0);
    controller.update(100);
    assert_eq!(controller.current_frame_index(), 1);
    controller.update(100);
    assert_eq!(controller.current_frame_index(), 2);
    // Bounces back
    controller.update(100);
    assert_eq!(controller.current_frame_index(), 1);
    controller.update(100);
    assert_eq!(controller.current_frame_index(), 0);
}

#[test]
fn test_animation_seek() {
    let f0 = AnimationFrame::new(0, 100, Origin::default(), 10, 10);
    let f1 = AnimationFrame::new(1, 100, Origin::default(), 10, 10);
    let f2 = AnimationFrame::new(2, 100, Origin::default(), 10, 10);

    let clip = AnimationClip::new("seek_test", vec![f0, f1, f2], LoopMode::Loop).expect("clip");
    let mut controller = AnimationController::new(clip);

    controller.seek(250);
    assert_eq!(controller.current_frame_index(), 2);

    controller.seek(50);
    assert_eq!(controller.current_frame_index(), 0);
}

#[test]
fn test_from_wz_tree() {
    let mut tree = Tree::new();
    let root = tree.alloc("stand1");

    // Frame 0
    let f0 = tree.add_child(root, "0");
    let f0_delay = tree.add_child(f0, "delay");
    tree.get_mut(f0_delay).value = Some(Value::Int(120));
    let f0_origin = tree.add_child(f0, "origin");
    tree.get_mut(f0_origin).value = Some(Value::Vector(Vec2 { x: 15, y: 35 }));
    let f0_z = tree.add_child(f0, "z");
    tree.get_mut(f0_z).value = Some(Value::Text("body".into()));

    // Frame 1
    let f1 = tree.add_child(root, "1");
    let f1_delay = tree.add_child(f1, "delay");
    tree.get_mut(f1_delay).value = Some(Value::Int(140));

    let clip = AnimationClip::from_wz_tree(&tree, root, "stand1").expect("parse clip");
    assert_eq!(clip.name, "stand1");
    assert_eq!(clip.frame_count(), 2);
    assert_eq!(clip.frames[0].delay_ms, 120);
    assert_eq!(clip.frames[0].origin.x, 15);
    assert_eq!(clip.frames[0].origin.y, 35);
    assert_eq!(clip.frames[0].z_layer.as_deref(), Some("body"));
    assert_eq!(clip.frames[1].delay_ms, 140);
    assert_eq!(clip.total_duration_ms, 260);
}
