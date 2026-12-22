//! `spine.info`·`spine.render`(#111)를 합성 데이터 루트로 확인한다.
//!
//! 그리기는 `spine` 기능(공식 런타임)을 켠 빌드에서만 시험한다:
//! `cargo test -p wz-app --features spine --test spine_ops`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx(dir: &Path) -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(dir.to_path_buf()),
    )
}

fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    let path = data.join("Effect/Effect_000.wz");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, corpus_builder::spine_pkg1()).unwrap();
    data
}

fn call(dir: &Path, op: &str, input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(&Engine::default(), op, input, &cx(dir))
}

fn info(dir: &Path, root: &Path, path: &str) -> Value {
    call(
        dir,
        "spine.info",
        json!({ "root": root.to_str().unwrap(), "path": path }),
    )
    .unwrap()
}

#[test]
fn info_pairs_atlas_and_skeleton_like_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());

    // 아틀라스·스켈레톤·둘을 담은 노드 어느 쪽에서 시작해도 같은 짝.
    for path in [
        "Effect/Spine.img/v4/box.atlas",
        "Effect/Spine.img/v4/box.json",
        "Effect/Spine.img/v4",
    ] {
        let out = info(dir.path(), &root, path);
        assert_eq!(out["version"], "4.2.0", "{path}");
        assert_eq!(out["major"], 4);
        assert_eq!(out["format"], "json");
        assert_eq!(out["atlas"], "v4/box.atlas");
        assert_eq!(out["skeleton"], "v4/box.json");
        assert_eq!(out["pages"], json!([{ "name": "page.png", "found": true }]));
        assert_eq!(out["runtime"], cfg!(feature = "spine"));
        assert_eq!(out["renderable"], cfg!(feature = "spine"));
    }

    // KMST 1172: 공용 이름 `atlas` 와 이름만 있는 바이너리.
    let out = info(dir.path(), &root, "Effect/Spine.img/shared/box");
    assert_eq!(out["version"], "4.1.24");
    assert_eq!(out["format"], "binary");
    assert_eq!(out["atlas"], "shared/atlas");
    if cfg!(feature = "spine") {
        // 4.2 가 아닌 바이너리는 런타임에 넘기지 않는다.
        assert!(out["load_error"].as_str().unwrap().contains("4.2"), "{out}");
    }
    // 런타임이 읽지 못하니 그릴 수 없다.
    assert_eq!(out["renderable"], false);

    // 2.x 는 감지만 한다.
    let out = info(dir.path(), &root, "Effect/Spine.img/old/old.atlas");
    assert_eq!(out["version"], "2.1.27");
    assert_eq!(out["major"], 2);
    assert_eq!(out["renderable"], false);
    assert_eq!(out["animations"], json!([]));

    // UOL 스켈레톤은 풀린 경로를 알린다.
    let out = info(dir.path(), &root, "Effect/Spine.img/link/box.atlas");
    assert_eq!(out["skeleton"], "v4/box.json");

    let out = info(dir.path(), &root, "Effect/Spine.img/nopage/box.atlas");
    assert_eq!(
        out["pages"],
        json!([{ "name": "page.png", "found": false }])
    );

    // Spine 이 아닌 노드.
    let err = call(
        dir.path(),
        "spine.info",
        json!({ "root": root.to_str().unwrap(), "path": "Effect/Spine.img/v4/page.png" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[cfg(not(feature = "spine"))]
#[test]
fn render_needs_the_runtime_feature() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let err = call(
        dir.path(),
        "spine.render",
        json!({ "root": root.to_str().unwrap(), "path": "Effect/Spine.img/v4/box.atlas" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnsupportedFormat);
    assert!(err.message.contains("spine"), "{}", err.message);
}

#[cfg(feature = "spine")]
#[test]
fn render_draws_frames_with_the_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let out = info(dir.path(), &root, "Effect/Spine.img/v4/box.atlas");
    assert_eq!(
        out["animations"],
        json!([{ "name": "move", "duration": 1.0 }])
    );
    assert_eq!(out["skins"], json!(["default"]));

    let out = call(
        dir.path(),
        "spine.render",
        json!({
            "root": root.to_str().unwrap(),
            "path": "Effect/Spine.img/v4/box.atlas",
            "fps": 10
        }),
    )
    .unwrap();
    assert_eq!(out["animation"], "move");
    assert_eq!(out["delay_ms"], 100);
    assert_eq!(
        (out["width"].as_u64(), out["height"].as_u64()),
        (Some(13), Some(4))
    );
    assert_eq!(out["origin"], json!([2, 2]));
    assert_eq!(out["missing_pages"], json!([]));
    let frames = out["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 10);

    // 첫 프레임: 왼쪽 4x4 가 빨강.
    let rendered = wz_app::ops::render_spine(
        &Engine::default(),
        &root,
        &serde_json::from_value(json!({
            "root": root.to_str().unwrap(),
            "path": "Effect/Spine.img/v4",
            "fps": 10,
            "max_frames": 3
        }))
        .unwrap(),
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(rendered.frames.len(), 3);
    let first = &rendered.frames[0];
    let width = rendered.width as usize;
    let px = |x: usize, y: usize| &first[(y * width + x) * 4..][..4];
    assert_eq!(px(0, 0), [255, 0, 0, 255]);
    assert_eq!(px(3, 3), [255, 0, 0, 255]);
    assert_eq!(px(4, 0)[3], 0);

    // 텍스처가 없으면 알린다.
    let out = call(
        dir.path(),
        "spine.render",
        json!({ "root": root.to_str().unwrap(), "path": "Effect/Spine.img/nopage/box.atlas", "max_frames": 1 }),
    )
    .unwrap();
    assert_eq!(out["missing_pages"], json!(["page.png"]));

    // 2.x 는 아직 그리지 못한다.
    let err = call(
        dir.path(),
        "spine.render",
        json!({ "root": root.to_str().unwrap(), "path": "Effect/Spine.img/old/old.atlas" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnsupportedFormat);
}
