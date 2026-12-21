//! `node.export_xml`·`sound.export`(#64)를 합성 코퍼스로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx() -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir()),
    )
}

fn call(engine: &Engine, op: &str, input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(engine, op, input, &cx())
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn write(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn export_xml_matches_the_direct_conversion() {
    let dir = tempfile::tempdir().unwrap();
    let wz = write(dir.path(), "Props.wz", &corpus_builder::props_pkg1());
    let archive = wz_core::WzArchive::open(&wz).unwrap();
    let mut node = archive
        .parse_image_at(archive.find_entry_offset("canvas.img").unwrap())
        .unwrap();
    if node.name.is_empty() {
        node.name = "canvas.img".into();
    }

    let engine = Engine::default();
    for include_png in [false, true] {
        let expected = wz_image::export_node_to_xml(&node, include_png.then_some(archive.source()));
        let out = call(
            &engine,
            "node.export_xml",
            json!({ "root": wz, "path": "canvas.img", "include_png": include_png }),
        )
        .unwrap();
        assert_eq!(out["path"], "canvas.img");
        assert_eq!(out["bytes"], expected.len());
        assert_eq!(out["xml"]["mime"], "application/xml");
        assert_eq!(out["xml"]["sha256"], sha(expected.as_bytes()));
        let direct =
            wz_app::ops::export_xml(&engine, &wz, "canvas.img", include_png, &cx()).unwrap();
        assert_eq!(direct, expected);
    }
    assert!(
        wz_app::ops::export_xml(&engine, &wz, "canvas.img", false, &cx())
            .unwrap()
            .contains("name=\"canvas.img\"")
    );

    // 이미지 안 노드도 내보낸다.
    let sub = wz_app::ops::export_xml(&engine, &wz, "canvas.img/canvas", false, &cx()).unwrap();
    assert!(sub.contains("name=\"canvas\""), "{sub}");

    let err = call(
        &engine,
        "node.export_xml",
        json!({ "root": dir.path(), "path": "" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

#[test]
fn sound_export_wraps_pcm_in_wav() {
    let dir = tempfile::tempdir().unwrap();
    let wz = write(dir.path(), "Sound.wz", &corpus_builder::sounds_pkg1());
    let engine = Engine::default();

    let file = wz_app::ops::export_sound(&engine, &wz, "Bgm.img/pcm", &cx()).unwrap();
    assert_eq!(
        (file.codec_name(), file.extension, file.duration_ms),
        ("pcm", "wav", 2)
    );
    assert_eq!(&file.bytes[..4], b"RIFF");
    assert_eq!(
        &file.bytes[44..],
        corpus_builder::sound_pcm_samples().as_slice()
    );

    let out = call(
        &engine,
        "sound.export",
        json!({ "root": wz, "path": "Bgm.img/pcm" }),
    )
    .unwrap();
    assert_eq!(out["codec"], "pcm");
    assert_eq!(out["extension"], "wav");
    assert_eq!(out["duration_ms"], 2);
    assert_eq!(out["sound"]["mime"], "audio/wav");
    assert_eq!(out["sound"]["sha256"], sha(&file.bytes));

    // 소리가 아닌 노드.
    let err = call(
        &engine,
        "sound.export",
        json!({ "root": wz, "path": "Bgm.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}
