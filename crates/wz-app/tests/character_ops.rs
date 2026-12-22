//! `character.stats`(#110)를 합성 데이터 루트로 확인한다.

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

/// `Character/Cap/Cap_000.wz` 에 모자 `01000000.img`(STR 3·DEX 1·LUK 2, 요구 레벨 10).
fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    let path = data.join("Character/Cap/Cap_000.wz");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, corpus_builder::props_pkg1()).unwrap();
    data
}

fn call(dir: &Path, input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(&Engine::default(), "character.stats", input, &cx(dir))
}

#[test]
fn equipping_adds_gear_stats() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let out = call(
        dir.path(),
        json!({ "root": root.to_str().unwrap(), "level": 10, "equips": [1000000, 1999999] }),
    )
    .unwrap();
    assert_eq!(out["level"], 10);
    assert_eq!(out["props"]["strength"]["gear"], 3);
    assert_eq!(out["props"]["dexterity"]["gear"], 1);
    assert_eq!(out["props"]["luck"]["gear"], 2);
    let equip = out["equip"].as_array().unwrap();
    assert_eq!(equip.len(), 1);
    assert_eq!(equip[0]["item"], 1000000);
    assert_eq!(
        out["failures"],
        json!(["1999999: 장비 이미지를 찾지 못했습니다"])
    );

    // 장비 없이도 기본 능력치를 돌려준다.
    let bare = call(dir.path(), json!({ "root": root.to_str().unwrap() })).unwrap();
    assert_eq!(bare["level"], 1);
    assert_eq!(bare["props"]["strength"]["gear"], 0);
    assert_eq!(bare["equip"], json!([]));

    // 같은 함수라 결과가 같다.
    let sim = wz_app::ops::simulate_character(
        &root,
        &wz_app::ops::CharacterRequest {
            job: 0,
            level: 10,
            version: "bigbang",
            equips: &[1000000, 1999999],
        },
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(wz_app::ops::character_stats_json(&sim), out);
}

#[test]
fn bad_inputs_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let err = call(
        dir.path(),
        json!({ "root": root.to_str().unwrap(), "version": "nope" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let err = call(
        dir.path(),
        json!({ "root": root.to_str().unwrap(), "equips": vec![1000000; 97] }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let err = call(
        dir.path(),
        json!({ "root": dir.path().join("missing").to_str().unwrap() }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);

    // 취소되면 장비를 찾다가도 멈춘다.
    let cancel = Arc::new(AtomicBool::new(true));
    let cx = OpContext::new(cancel, ArtifactPolicy::new(dir.path().to_path_buf()));
    let err = wz_app::ops::simulate_character(
        &root,
        &wz_app::ops::CharacterRequest {
            job: 0,
            level: 1,
            version: "bigbang",
            equips: &[1000000],
        },
        &cx,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
}
