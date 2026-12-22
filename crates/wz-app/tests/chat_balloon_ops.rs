//! `chat_balloon.ring`(#129)을 합성 말풍선 반지로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::json;
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx(dir: &Path) -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(dir.to_path_buf()),
    )
}

fn data(dir: &Path) -> PathBuf {
    let wz = dir.join("UI.wz");
    std::fs::write(&wz, corpus_builder::chat_balloon_pkg1()).unwrap();
    wz
}

#[test]
fn nine_parts_merge_into_one_frame_per_index() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let frames = wz_app::ops::chat_balloon_ring(
        &Engine::default(),
        &wz,
        "ChatBalloon.img/ring",
        &cx(dir.path()),
    )
    .unwrap();
    // 프레임 1 은 UOL 로 프레임 0 을, 프레임 2 는 조각마다 UOL 로 프레임 0 의 조각을 쓴다.
    // 프레임 3 은 UOL 두 번(`../shared/alias` → `0`)으로 `shared/0` 에 닿는다.
    assert_eq!(frames.len(), 4);
    for frame in &frames {
        assert_eq!((frame.width, frame.height), (56, 28));
        assert_eq!((frame.origin.x, frame.origin.y), (0, 0));
    }
    let delays: Vec<u32> = frames.iter().map(|f| f.delay_ms).collect();
    assert_eq!(delays, [150, 150, 90, 120]);
    assert_eq!(frames[2].rgba, frames[0].rgba);
    assert_eq!(
        &frames[3].rgba[..4],
        [200, 0, 0, 255],
        "ring/0 이 아니라 shared/0"
    );
    let px = |x: usize, y: usize| &frames[0].rgba[(y * 56 + x) * 4..(y * 56 + x) * 4 + 4];
    // 원본 자리표는 w·c·e 도 y 0 에 둔다. 같은 origin 이면 c(50)가 위 줄을, e(60)가 오른쪽 끝을
    // 덮는다. 아래 줄은 s(80), 끝은 se(90).
    assert_eq!(px(0, 0), [50, 0, 0, 255]);
    assert_eq!(px(14, 0), [50, 0, 0, 255]);
    assert_eq!(px(42, 0), [60, 0, 0, 255]);
    assert_eq!(px(0, 14), [80, 0, 0, 255]);
    assert_eq!(px(55, 27), [90, 0, 0, 255]);
}

#[test]
fn the_op_returns_an_apng_and_refuses_missing_parts() {
    let dir = tempfile::tempdir().unwrap();
    let wz = data(dir.path());
    let registry = Registry::builtin();
    let out = registry
        .dispatch(
            &Engine::default(),
            "chat_balloon.ring",
            json!({ "root": wz.to_str().unwrap(), "path": "ChatBalloon.img/ring" }),
            &cx(dir.path()),
        )
        .unwrap();
    assert_eq!(out["frames"], 4);
    assert_eq!(out["width"], 56);
    assert_eq!(out["height"], 28);
    assert_eq!(out["delays_ms"], json!([150, 150, 90, 120]));
    assert_eq!(out["animation"]["mime"], "image/apng");

    let err = registry
        .dispatch(
            &Engine::default(),
            "chat_balloon.ring",
            json!({ "root": wz.to_str().unwrap(), "path": "ChatBalloon.img/broken" }),
            &cx(dir.path()),
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(
        err.message.contains("nw, n, ne, w, c, e, sw, s, se"),
        "{}",
        err.message
    );

    let err = registry
        .dispatch(
            &Engine::default(),
            "chat_balloon.ring",
            json!({ "root": wz.to_str().unwrap(), "path": "ChatBalloon.img/ring", "format": "bmp" }),
            &cx(dir.path()),
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}
