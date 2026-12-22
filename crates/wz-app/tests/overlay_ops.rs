//! `anim.overlay`(#134)를 합성 `Effect.img` 로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::json;
use wz_app::ops::{
    build_scene_items, merge_overlay_down, render_overlay, render_overlay_items, OverlayLayerInput,
    OverlaySpec, SceneItem,
};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx(dir: &Path) -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(dir.to_path_buf()),
    )
}

fn data(dir: &Path) -> PathBuf {
    let wz = dir.join("Effect.wz");
    std::fs::write(&wz, corpus_builder::overlay_pkg1()).unwrap();
    wz
}

fn spec(value: serde_json::Value) -> OverlaySpec {
    serde_json::from_value(value).unwrap()
}

fn px(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * width + x) * 4) as usize;
    rgba[at..at + 4].try_into().unwrap()
}

#[test]
fn animation_layer_reads_numbered_frames_and_fades() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let result = render_overlay(
        &Engine::default(),
        &wz,
        &spec(json!({ "layers": [{ "path": "Effect.img/anim" }] })),
        None,
        &cx(dir.path()),
    )
    .unwrap();
    // 0, 1, 2(UOL → 0) 을 읽고 정수 `3` 에서 멈춘다.
    let layer = &result.layers[0];
    assert_eq!((layer.frames, layer.start_ms, layer.end_ms), (3, 0, 300));
    assert_eq!(layer.name, "anim");
    assert_eq!(layer.path.as_deref(), Some("Effect.img/anim"));
    let render = &result.render;
    assert_eq!((render.width, render.height), (4, 4));
    assert_eq!((render.viewport.x, render.viewport.y), (-2, -2));
    // 프레임 1 은 a0 0 → a1 255 라 30ms 로 쪼갠다.
    let delays: Vec<u32> = render.frames.iter().map(|f| f.delay_ms).collect();
    assert_eq!(delays, vec![100, 30, 30, 40, 100]);
    assert_eq!(px(&render.frames[0].rgba, 4, 0, 0), [255, 0, 0, 255]);
    assert_eq!(px(&render.frames[1].rgba, 4, 0, 0), [0, 0, 0, 0]);
    assert_eq!(px(&render.frames[2].rgba, 4, 0, 0), [0, 255, 0, 76]);
    assert_eq!(px(&render.frames[4].rgba, 4, 0, 0), [255, 0, 0, 255]);
}

#[test]
fn png_layer_offsets_and_hitbox_uses_auto_area() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let result = render_overlay(
        &Engine::default(),
        &wz,
        &spec(json!({
            "layers": [
                { "path": "Effect.img/anim", "end_index": 0 },
                { "path": "Effect.img/icon", "offset": 50, "x": 3, "name": "아이콘" },
                { "path": "Effect.img/anim", "hitbox": { "auto_area": true } },
            ],
            "background": "#000000",
        })),
        None,
        &cx(dir.path()),
    )
    .unwrap();
    let names: Vec<_> = result.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["anim", "아이콘", "범위"]);
    // 한 장짜리 그림은 120ms, 시작 50ms.
    assert_eq!(
        (result.layers[1].start_ms, result.layers[1].end_ms),
        (50, 170)
    );
    // 범위 층은 앞 층들의 길이 170ms 만큼, 프레임 lt/rb 를 따라간다(3 프레임 = 100+70).
    let hitbox = &result.layers[2];
    assert!(hitbox.hitbox);
    assert_eq!((hitbox.frames, hitbox.end_ms), (2, 170));
    let render = &result.render;
    // 범위 두 번째 프레임(-3..3)과 아이콘(3..5)을 덮는다.
    assert_eq!((render.viewport.x, render.viewport.y), (-3, -3));
    assert_eq!((render.width, render.height), (8, 6));
    let first = &render.frames[0].rgba;
    // 범위 외곽선(불투명 Cyan)이 빨강 위에 그려진다.
    assert_eq!(px(first, render.width, 1, 1), [0, 255, 255, 255]);
    // 첫 범위(4x4)는 다 외곽선이다.
    assert_eq!(px(first, render.width, 3, 3), [0, 255, 255, 255]);
    // 프레임 0 만 고른 애니메이션 층은 100ms 에 끝난다. 그 뒤 두 번째 범위(6x6)의 안쪽은
    // 검은 배경 위 60% Cyan.
    assert_eq!(result.layers[0].end_ms, 100);
    let delays: Vec<u32> = render.frames.iter().map(|f| f.delay_ms).collect();
    assert_eq!(delays, vec![50, 50, 70]);
    let last = &render.frames[2].rgba;
    assert_eq!(px(last, render.width, 3, 3), [0, 153, 153, 255]);
    assert_eq!(px(last, render.width, 0, 0), [0, 255, 255, 255]);
}

#[test]
fn bad_layers_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let run = |value: serde_json::Value| {
        render_overlay(&Engine::default(), &wz, &spec(value), None, &cx(dir.path())).unwrap_err()
    };
    for (value, needle) in [
        (json!({ "layers": [] }), "층이 하나도"),
        (json!({ "layers": [{}] }), "path 나 hitbox"),
        (
            json!({ "layers": [{ "path": "Effect.img/empty" }] }),
            "번호 프레임이 없다",
        ),
        (
            json!({ "layers": [{ "hitbox": { "auto_area": true } }] }),
            "자동 범위",
        ),
        (
            json!({ "layers": [{ "hitbox": { "lt": [0, 0], "rb": [0, 5] } }] }),
            "범위가 올바르지",
        ),
        (
            json!({ "layers": [{ "hitbox": { "shape": "circle" } }] }),
            "반지름",
        ),
        (
            json!({ "layers": [{ "path": "Effect.img/icon", "color": "red" }] }),
            "#RRGGBB",
        ),
    ] {
        let err = run(value.clone());
        assert_eq!(err.code, ErrorCode::InvalidInput, "{value}");
        assert!(err.message.contains(needle), "{value}: {}", err.message);
    }
    let err = run(json!({ "layers": [{ "path": "Effect.img/nothing" }] }));
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn long_holds_are_split_for_the_encoder() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let scene = spec(json!({ "layers": scene_layers() }));
    let result = render_overlay(
        &Engine::default(),
        &wz,
        &scene,
        Some(wz_app::ops::OVERLAY_APNG_MAX_DELAY_MS),
        &cx(dir.path()),
    )
    .unwrap();
    let delays: Vec<u32> = result.render.frames.iter().map(|f| f.delay_ms).collect();
    assert_eq!(delays, vec![65535, 4465, 120]);
    let out = Registry::builtin()
        .dispatch(
            &Engine::default(),
            "anim.overlay",
            json!({ "root": wz.to_str().unwrap(), "layers": scene_layers() }),
            &cx(dir.path()),
        )
        .unwrap();
    assert_eq!(out["delays_ms"], json!([65535, 4465, 120]));
    assert_eq!(out["length_ms"], 70120);
}

fn scene_layers() -> serde_json::Value {
    json!([
        { "path": "Effect.img/icon", "png_delay": 70000 },
        { "path": "Effect.img/icon", "offset": 70000, "x": 1 },
    ])
}

#[test]
fn the_op_returns_an_animation_artifact() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let registry = Registry::builtin();
    let out = registry
        .dispatch(
            &Engine::default(),
            "anim.overlay",
            json!({
                "root": wz.to_str().unwrap(),
                "layers": [{ "path": "Effect.img/icon", "speed_x": 100, "go_x": 6 }],
                "format": "gif",
            }),
            &cx(dir.path()),
        )
        .unwrap();
    assert_eq!(out["animation"]["mime"], "image/gif");
    assert_eq!(out["layers"][0]["end_ms"], 120);
    assert_eq!(out["width"], 8);
    assert_eq!(out["length_ms"], 120);
    let err = registry
        .dispatch(
            &Engine::default(),
            "anim.overlay",
            json!({ "root": wz.to_str().unwrap(), "layers": [{ "path": "Effect.img/icon" }], "format": "bmp" }),
            &cx(dir.path()),
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

#[test]
fn chat_balloon_ring_becomes_a_layer() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("UI.wz");
    std::fs::write(&wz, corpus_builder::chat_balloon_pkg1()).unwrap();
    let result = render_overlay(
        &Engine::default(),
        &wz,
        &spec(
            json!({ "layers": [{ "path": "ChatBalloon.img/ring", "chat_balloon": true, "x": 5 }] }),
        ),
        None,
        &cx(dir.path()),
    )
    .unwrap();
    let layer = &result.layers[0];
    assert_eq!(layer.name, "말풍선 반지");
    assert_eq!((layer.frames, layer.end_ms), (4, 150 + 150 + 90 + 120));
    let render = &result.render;
    assert_eq!((render.width, render.height), (56, 28));
    assert_eq!(render.viewport.x, 5);
    for (value, needle) in [
        (
            json!({ "layers": [{ "path": "ChatBalloon.img/broken", "chat_balloon": true }] }),
            "nw, n, ne",
        ),
        (
            json!({ "layers": [{ "path": "ChatBalloon.img/ring", "chat_balloon": true, "hitbox": {} }] }),
            "범위 층",
        ),
    ] {
        let err = render_overlay(&Engine::default(), &wz, &spec(value), None, &cx(dir.path()))
            .unwrap_err();
        assert!(err.message.contains(needle), "{}", err.message);
    }
}

#[test]
fn multi_frame_layer_picks_one_animation_name() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Effect.wz");
    std::fs::write(&wz, corpus_builder::overlay_multi_pkg1()).unwrap();
    let render = |value: serde_json::Value| {
        render_overlay(&Engine::default(), &wz, &spec(value), None, &cx(dir.path()))
    };
    let result = render(json!({
        "layers": [{ "path": "Effect.img/multi", "multi_frame": "b" }]
    }))
    .unwrap();
    // 지연은 프레임 노드의 delay: |-80| 과 기본 120.
    let layer = &result.layers[0];
    assert_eq!((layer.frames, layer.end_ms), (2, 200));
    let frames = &result.render.frames;
    assert_eq!(
        frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
        [80, 120]
    );
    assert_eq!(px(&frames[0].rgba, 2, 0, 0), [0, 0, 255, 255]);
    assert_eq!(px(&frames[1].rgba, 2, 0, 0), [255, 0, 0, 255]);

    // 없는 이름은 고를 수 있는 이름을 알려 준다.
    let err = render(json!({
        "layers": [{ "path": "Effect.img/multi", "multi_frame": "c" }]
    }))
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("a, b"), "{}", err.message);

    // 프레임마다 이름이 다르면 멀티프레임이 아니다(원본은 null).
    let err = render(json!({
        "layers": [{ "path": "Effect.img/bad", "multi_frame": "a" }]
    }))
    .unwrap_err();
    assert!(
        err.message.contains("멀티프레임이 아니다"),
        "{}",
        err.message
    );

    // 다른 종류와 함께 쓰면 거절.
    let err = render(json!({
        "layers": [{ "path": "Effect.img/multi", "multi_frame": "a", "scan_all": true }]
    }))
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

#[test]
fn spine_layer_needs_spine_data() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let err = render_overlay(
        &Engine::default(),
        &wz,
        &spec(json!({ "layers": [{ "path": "Effect.img/anim", "spine": {} }] })),
        None,
        &cx(dir.path()),
    )
    .unwrap_err();
    assert_ne!(err.code, ErrorCode::Internal);
    let err = render_overlay(
        &Engine::default(),
        &wz,
        &spec(json!({ "layers": [{ "path": "Effect.img/anim", "spine": {}, "hitbox": {} }] })),
        None,
        &cx(dir.path()),
    )
    .unwrap_err();
    assert!(
        err.message.contains("Spine 층은 범위 층"),
        "{}",
        err.message
    );
}

#[test]
fn merging_down_keeps_the_picture() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let engine = Engine::default();
    let inputs: Vec<OverlayLayerInput> = vec![
        serde_json::from_value(json!({ "path": "Effect.img/anim", "offset": 20 })).unwrap(),
        serde_json::from_value(json!({ "path": "Effect.img/icon", "offset": 60, "x": 3 })).unwrap(),
    ];
    let items: Vec<SceneItem<'_>> = inputs
        .iter()
        .map(|i| SceneItem::Input(wz.as_path(), i))
        .collect();
    let before = render_overlay_items(&engine, &items, None, None, None, &cx(dir.path())).unwrap();
    let merged = merge_overlay_down(&engine, &items, 1, &cx(dir.path())).unwrap();
    assert_eq!(merged.name, "anim+icon");
    assert_eq!(merged.options.ani_offset, 20);
    let blank = OverlayLayerInput::default();
    let after = render_overlay_items(
        &engine,
        &[SceneItem::Baked(&merged, &blank)],
        None,
        None,
        None,
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(after.render.viewport, before.render.viewport);
    assert_eq!(after.render.frames, before.render.frames);
    assert_eq!(after.layers[0].path, None);
    // 구운 층에도 설정을 덮는다.
    let moved: OverlayLayerInput = serde_json::from_value(json!({ "offset": 0 })).unwrap();
    let shifted = render_overlay_items(
        &engine,
        &[SceneItem::Baked(&merged, &moved)],
        None,
        None,
        None,
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(shifted.layers[0].start_ms, 0);

    // 맨 아래 층은 합칠 아래가 없다.
    assert!(merge_overlay_down(&engine, &items, 0, &cx(dir.path())).is_err());
}

#[test]
fn multi_frame_layer_follows_uol_parts() {
    // 리뷰 #147: `ring/2` 는 조각 아홉이 모두 UOL 이다. 따라가서 같은 이름으로 본다.
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("UI.wz");
    std::fs::write(&wz, corpus_builder::chat_balloon_pkg1()).unwrap();
    let result = render_overlay(
        &Engine::default(),
        &wz,
        &spec(json!({ "layers": [{ "path": "ChatBalloon.img/ring", "multi_frame": "nw" }] })),
        None,
        &cx(dir.path()),
    )
    .unwrap();
    let layer = &result.layers[0];
    assert_eq!((layer.frames, layer.end_ms), (4, 150 + 150 + 90 + 120));
    // 같은 그림이 이어지는 앞 세 프레임은 그리기에서 하나로 합쳐진다.
    let frames = &result.render.frames;
    assert_eq!(
        frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
        [390, 120]
    );
    let (w, h) = (result.render.width, result.render.height);
    assert_eq!((w, h), (14, 14));
    // `nw` 는 빨강 10, 마지막 프레임은 공유 조각(빨강 200).
    assert_eq!(px(&frames[0].rgba, w, 0, 0)[0], 10);
    assert_eq!(px(&frames[1].rgba, w, 0, 0)[0], 200);
}

#[test]
fn merging_keeps_scene_derived_hitbox_lengths() {
    // 리뷰 #147: 길이를 안 준 범위 층은 앞 장면 길이를 쓴다. 합칠 때도 같아야 한다.
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let engine = Engine::default();
    let inputs: Vec<OverlayLayerInput> = vec![
        serde_json::from_value(json!({ "path": "Effect.img/anim" })).unwrap(),
        serde_json::from_value(json!({ "path": "Effect.img/icon" })).unwrap(),
        serde_json::from_value(json!({ "hitbox": { "lt": [0, 0], "rb": [2, 2] } })).unwrap(),
    ];
    let items: Vec<SceneItem<'_>> = inputs
        .iter()
        .map(|i| SceneItem::Input(wz.as_path(), i))
        .collect();
    let (scene, _) = build_scene_items(&engine, &items, &cx(dir.path())).unwrap();
    let times = scene.item_times();
    let span = times[1].1.max(times[2].1) - times[1].0.min(times[2].0);
    assert!(
        times[2].1 > times[1].1,
        "범위 층이 앞 장면만큼 길다: {times:?}"
    );
    let merged = merge_overlay_down(&engine, &items, 2, &cx(dir.path())).unwrap();
    assert_eq!(i64::from(merged.options.png_delay), span);
}
