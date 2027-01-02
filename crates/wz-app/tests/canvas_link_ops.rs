//! 캔버스 링크(`_outlink`·`_inlink`)를 따라가는 내보내기(#52)를 합성 데이터 루트로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, OpContext, Registry};

fn context() -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir()),
    )
}

/// `Data/Mob/Mob_000.wz`(본 팩)와 `Data/Mob/_Canvas/_Canvas_000.wz`(픽셀).
fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    let mob = data.join("Mob");
    std::fs::create_dir_all(mob.join("_Canvas")).unwrap();
    let (main, canvas) = corpus_builder::outlink_mob_pkg1();
    std::fs::write(mob.join("Mob_000.wz"), main).unwrap();
    std::fs::write(mob.join("_Canvas").join("_Canvas_000.wz"), canvas).unwrap();
    data
}

/// 같은 픽셀이면 PNG 바이트도 같다(인코더가 결정적이다).
fn png_of((width, height, rgba): (u32, u32, Vec<u8>)) -> Vec<u8> {
    wz_image::encode_png_rgba8(width, height, &rgba)
}

/// `_Canvas` 팩의 캔버스를 직접 푼 픽셀.
fn canvas_pack_pixels(root: &Path, frame: &str) -> (u32, u32, Vec<u8>) {
    let archive =
        wz_core::WzArchive::open(root.join("Mob").join("_Canvas").join("_Canvas_000.wz")).unwrap();
    let image = archive
        .parse_image_at(archive.find_entry_offset("0100100.img").unwrap())
        .unwrap();
    let mv = image
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "move")
        .unwrap();
    let png = mv
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == frame)
        .unwrap()
        .first_canvas()
        .unwrap();
    wz_image::decode_png_ref_to_rgba(&png, archive.source()).unwrap()
}

#[test]
fn export_png_follows_outlink_from_a_data_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let image = wz_app::ops::export_png(
        &Engine::default(),
        &root,
        "Mob/0100100.img/move/0",
        &context(),
    )
    .unwrap();
    assert_eq!((image.width, image.height), (3, 2));
    assert_eq!(image.bytes, png_of(canvas_pack_pixels(&root, "0")));
}

#[test]
fn export_png_follows_outlink_from_a_pack_file() {
    // 팩 파일 하나를 루트로 열어도 위 폴더에서 데이터 루트(`Mob` 폴더를 가진 곳)를 찾는다.
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let pack = root.join("Mob").join("Mob_000.wz");
    let image =
        wz_app::ops::export_png(&Engine::default(), &pack, "0100100.img/move/1", &context())
            .unwrap();
    assert_eq!(image.bytes, png_of(canvas_pack_pixels(&root, "1")));
}

#[test]
fn canvas_export_png_op_reports_the_linked_size() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let out: Value = Registry::builtin()
        .dispatch(
            &Engine::default(),
            "canvas.export_png",
            json!({ "root": root, "path": "Mob/0100100.img/move/0" }),
            &context(),
        )
        .unwrap();
    assert_eq!(
        (out["width"].as_u64(), out["height"].as_u64()),
        (Some(3), Some(2))
    );
}

#[test]
fn inlink_is_followed_and_chains_into_an_outlink() {
    // `stand/0` → `_inlink` `move/1` → `_outlink` `_Canvas/.../move/1`.
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let image = wz_app::ops::export_png(
        &Engine::default(),
        &root,
        "Mob/0100100.img/stand/0",
        &context(),
    )
    .unwrap();
    assert_eq!(image.bytes, png_of(canvas_pack_pixels(&root, "1")));
}

#[test]
fn a_link_that_does_not_resolve_keeps_the_canvas_itself() {
    // 원본 `BitmapOrigin` 처럼 링크를 찾지 못하면 캔버스 자신(1x1)을 쓴다.
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let image = wz_app::ops::export_png(
        &Engine::default(),
        &root,
        "Mob/0100100.img/hit/0",
        &context(),
    )
    .unwrap();
    assert_eq!((image.width, image.height), (1, 1));
}

#[test]
fn anim_frames_take_pixels_from_the_link_and_placement_from_the_frame() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let frames = wz_app::ops::anim_frames(
        &Engine::default(),
        &root,
        "Mob/0100100.img/move",
        &context(),
    )
    .unwrap();
    let summary: Vec<_> = frames
        .iter()
        .map(|f| (f.width, f.height, f.origin.x, f.origin.y, f.delay_ms))
        .collect();
    assert_eq!(summary, vec![(3, 2, 18, 26, 180), (2, 2, 17, 25, 180)]);
    assert_eq!(frames[0].rgba, canvas_pack_pixels(&root, "0").2);
    assert_eq!(frames[1].rgba, canvas_pack_pixels(&root, "1").2);
}

#[test]
fn anim_frames_in_works_on_a_parsed_image() {
    // GUI 처럼 아카이브와 파싱한 이미지를 들고 부른다.
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let pack = root.join("Mob").join("Mob_000.wz");
    let archive = Arc::new(wz_core::WzArchive::open(&pack).unwrap());
    let image = archive
        .parse_image_at(archive.find_entry_offset("0100100.img").unwrap())
        .unwrap();
    let mv = image
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "move")
        .unwrap();
    let frames = wz_app::ops::anim_frames_in(
        &Engine::default(),
        Arc::clone(&archive),
        &image,
        mv,
        Some(&pack),
        &context(),
    )
    .unwrap();
    assert_eq!(
        frames
            .iter()
            .map(|f| (f.width, f.height))
            .collect::<Vec<_>>(),
        vec![(3, 2), (2, 2)]
    );
    let png = wz_app::ops::export_png_in(
        &Engine::default(),
        archive,
        &image,
        mv,
        Some(&pack),
        &context(),
    )
    .unwrap();
    assert_eq!((png.width, png.height), (3, 2));
}

#[test]
fn cancelled_anim_export_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(true)),
        ArtifactPolicy::new(std::env::temp_dir()),
    );
    let err = wz_app::ops::anim_frames(&Engine::default(), &root, "Mob/0100100.img/move", &cx)
        .unwrap_err();
    assert_eq!(err.code, wz_app::ErrorCode::Cancelled);
}

#[test]
fn canvas_export_anim_op_matches_encoding_the_parsed_frames() {
    // GUI 인스펙터의 GIF·APNG 저장이 데몬에 맡기는 연산(#195): 경로로 연 결과가 파싱한 노드에서
    // 같은 함수로 만든 바이트와 같다.
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let pack = root.join("Mob").join("Mob_000.wz");
    let archive = Arc::new(wz_core::WzArchive::open(&pack).unwrap());
    let image = archive
        .parse_image_at(archive.find_entry_offset("0100100.img").unwrap())
        .unwrap();
    let mv = image
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "move")
        .unwrap();
    let frames = wz_app::ops::anim_frames_in(
        &Engine::default(),
        archive,
        &image,
        mv,
        Some(&pack),
        &context(),
    )
    .unwrap();
    for (format, gif) in [(None, false), (Some("apng"), false), (Some("gif"), true)] {
        let mut input = json!({ "root": root, "path": "Mob/0100100.img/move" });
        if let Some(format) = format {
            input["format"] = Value::from(format);
        }
        let out: Value = Registry::builtin()
            .dispatch(&Engine::default(), "canvas.export_anim", input, &context())
            .unwrap();
        let local = wz_app::ops::encode_anim(&frames, gif, "move").unwrap();
        assert_eq!(out["frames"], 2);
        assert_eq!(out["delays_ms"], json!([180, 180]));
        assert_eq!(
            (out["width"].as_u64(), out["height"].as_u64()),
            (Some(u64::from(local.width)), Some(u64::from(local.height)))
        );
        assert_eq!(
            out["animation"]["mime"],
            if gif { "image/gif" } else { "image/apng" }
        );
        assert_eq!(
            wz_app::read_artifact(&out["animation"]).unwrap(),
            local.bytes
        );
    }
}

/// `wz export-anim` 의 옵션(#235): 구간·사각형·크기·배경, 프레임 PNG, 한 시점 캡처.
#[test]
fn canvas_export_anim_clips_captures_and_returns_frames() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let run = |extra: Value| {
        let mut input = json!({ "root": root, "path": "Mob/0100100.img/move" });
        for (key, value) in extra.as_object().unwrap() {
            input[key] = value.clone();
        }
        Registry::builtin().dispatch(&Engine::default(), "canvas.export_anim", input, &context())
    };
    let sizes = |out: &Value| -> Vec<(u32, u32)> {
        out["images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|image| {
                let png = wz_app::read_artifact(image).unwrap();
                let (w, h, _) = wz_image::decode_png_rgba8(&png).unwrap();
                (w, h)
            })
            .collect()
    };
    // `clip` 이 없으면 각 프레임을 제 크기로, 있으면 한 캔버스로 맞춘다.
    let raw = run(json!({ "format": "frames" })).unwrap();
    assert_eq!(sizes(&raw), [(3, 2), (2, 2)]);
    assert!(raw.get("animation").is_none(), "{raw}");
    let aligned = run(json!({ "format": "frames", "clip": {} })).unwrap();
    assert_eq!(sizes(&aligned), [(3, 3), (3, 3)]);
    assert_eq!(aligned["delays_ms"], json!([180, 180]));
    // 200ms 부터면 둘째 프레임의 남은 160ms 만.
    let clip = json!({ "start_ms": 200, "rect": [-18, -26, -16, -24], "size": [4, 5], "background": "#00ff00" });
    let clipped = run(json!({ "format": "frames", "clip": clip })).unwrap();
    assert_eq!(sizes(&clipped), [(4, 5)]);
    assert_eq!(
        (&clipped["frames"], &clipped["delays_ms"]),
        (&json!(1), &json!([160]))
    );
    let gif = run(json!({ "format": "index_gif", "clip": clip })).unwrap();
    assert_eq!(gif["animation"]["mime"], "image/gif");
    assert_eq!((&gif["width"], &gif["height"]), (&json!(4), &json!(5)));
    // 캡처는 그 시각의 한 장이고 잘라내지 않은 전체 범위다.
    let still = run(json!({ "capture_ms": 190 })).unwrap();
    assert_eq!(sizes(&still), [(3, 3)]);
    assert_eq!(
        (&still["captured_frame"], &still["frames"]),
        (&json!(1), &json!(1))
    );

    // 미리 보기는 픽셀 합을 묶고, 뺀 것이 있으면 알린다. 원본 프레임은 3x2 와 2x2, 맞춘 것은 3x3 이다.
    assert_eq!(aligned["truncated"], false);
    for (max, count) in [(1, 1), (17, 1), (18, 2)] {
        let some = json!({ "format": "frames", "clip": {}, "max_pixels": max });
        let some = run(some).unwrap();
        assert_eq!(sizes(&some).len(), count, "{max}");
        assert_eq!(some["truncated"] == true, count == 1, "{max}");
    }
    let still = run(json!({ "capture_ms": 190, "max_pixels": 1 })).unwrap();
    assert_eq!(still["captured_frame"], 1);

    // 한도를 넘는 캔버스는 잘못된 입력과 가를 수 있다.
    let err = run(json!({ "clip": { "size": [5000, 4] } })).unwrap_err();
    assert!(err.is_over_limit(), "{err:?}");
    for bad in [
        json!({ "clip": { "background": "blue" } }),
        json!({ "clip": { "size": [0, 4] } }),
        // CLI 의 한도(8192)도 넘는다.
        json!({ "clip": { "size": [8193, 4] } }),
        json!({ "clip": { "start_ms": 900 } }),
    ] {
        let err = run(bad.clone()).unwrap_err();
        assert_eq!(err.code, wz_app::ErrorCode::InvalidInput, "{bad}");
        assert!(!err.is_over_limit(), "{bad}");
    }
}

#[test]
fn canvas_export_anim_rejects_unknown_formats_and_empty_nodes() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let run = |input: Value| {
        Registry::builtin()
            .dispatch(&Engine::default(), "canvas.export_anim", input, &context())
            .unwrap_err()
    };
    let err = run(json!({ "root": root, "path": "Mob/0100100.img/move", "format": "webp" }));
    assert_eq!(err.code, wz_app::ErrorCode::InvalidInput);
    assert!(err.message.contains("webp"), "{}", err.message);
    let err = run(json!({ "root": root, "path": "Mob" }));
    assert_eq!(err.code, wz_app::ErrorCode::InvalidInput);
    let err = wz_app::ops::encode_anim(&[], false, "Mob/x.img/none").unwrap_err();
    assert_eq!(err.code, wz_app::ErrorCode::InvalidInput);
    assert!(err.message.contains("Mob/x.img/none"), "{}", err.message);
}
