//! `archive.easy_compare`(#97)을 합성 WZ 파일로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx(dir: &Path) -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(dir.join("artifacts")),
    )
}

fn call(dir: &Path, input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(&Engine::default(), "archive.easy_compare", input, &cx(dir))
}

fn base64_decode(text: &str) -> Vec<u8> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for byte in text.bytes().filter(|b| *b != b'=') {
        acc = (acc << 6) | T.iter().position(|c| *c == byte).unwrap() as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[test]
fn easy_compare_returns_the_report_files_as_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old").join("Item_000.wz");
    let new = dir.path().join("new").join("Item_000.wz");
    for (path, bytes) in [
        (&old, corpus_builder::models_pkg1()),
        (&new, corpus_builder::outlink_mob_pkg1().0),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let out = call(dir.path(), json!({ "old": old, "new": new })).unwrap();

    // 같은 함수로 폴더에 쓴 것과 집계·파일 목록이 같다(시각만 다르다).
    let folder = dir.path().join("report");
    std::fs::create_dir_all(&folder).unwrap();
    let summary = wz_app::ops::easy_compare(
        &old,
        &new,
        &folder,
        &wz_diff::FixedClock("2026-01-01 00:00:00.000".into()),
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(out["kind"], summary.kind);
    assert_eq!(out["pages"], serde_json::to_value(&summary.pages).unwrap());
    let page = &summary.pages[0];
    assert!(page.changed + page.added + page.removed > 0, "{page:?}");

    let names: Vec<&str> = out["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["index.html", "style.css", page.file.as_str()]);
    for file in out["files"].as_array().unwrap() {
        let name = file["name"].as_str().unwrap();
        let bytes = base64_decode(file["content"]["location"]["base64"].as_str().unwrap());
        let on_disk = std::fs::read(folder.join(name)).unwrap();
        if name == "style.css" {
            assert_eq!(bytes, on_disk);
        } else {
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.contains("<html"), "{name}");
        }
        assert_eq!(
            file["content"]["mime"],
            if name == "style.css" {
                "text/css"
            } else {
                "text/html"
            }
        );
    }
    // 같은 입력을 다시 비교하면 같은 산출물이 나온다(보고서 시각 = 입력 수정 시각).
    let again = call(dir.path(), json!({ "old": old, "new": new })).unwrap();
    assert_eq!(again["files"], out["files"]);
    let stamp = wz_diff::FixedClock::at(
        [&old, &new]
            .iter()
            .map(|p| std::fs::metadata(p).unwrap().modified().unwrap())
            .max()
            .unwrap(),
    )
    .0;
    let stamped = out["files"].as_array().unwrap().iter().any(|file| {
        let bytes = base64_decode(file["content"]["location"]["base64"].as_str().unwrap());
        String::from_utf8_lossy(&bytes).contains(&stamp)
    });
    assert!(stamped, "{stamp}");

    // 임시 폴더를 남기지 않는다.
    let leftover = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(&format!("wz-easy-{}-", std::process::id()))
        });
    assert!(!leftover);
}

#[test]
fn easy_compare_errors() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Item_000.wz");
    std::fs::write(&wz, corpus_builder::models_pkg1()).unwrap();
    let err = call(
        dir.path(),
        json!({ "old": wz, "new": dir.path().join("missing.wz") }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");
    let err = call(dir.path(), json!({ "old": wz, "new": dir.path() })).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");
}
