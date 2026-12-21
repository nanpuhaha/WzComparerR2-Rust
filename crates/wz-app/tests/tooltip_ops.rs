//! `item.tooltip`(#64)을 합성 데이터 루트로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn call(engine: &Engine, op: &str, input: Value) -> Result<Value, wz_app::AppError> {
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir()),
    );
    Registry::builtin().dispatch(engine, op, input, &cx)
}

/// `Data/String/String_000.wz`(Consume.img) 와 `Data/Item/Consume/Consume_000.wz`(0200.img …).
fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    std::fs::create_dir_all(data.join("String")).unwrap();
    std::fs::create_dir_all(data.join("Item").join("Consume")).unwrap();
    std::fs::write(
        data.join("String").join("String_000.wz"),
        corpus_builder::item_strings_pkg1(),
    )
    .unwrap();
    std::fs::write(
        data.join("Item").join("Consume").join("Consume_000.wz"),
        corpus_builder::models_pkg1(),
    )
    .unwrap();
    data
}

#[test]
fn item_tooltip_matches_build_item_tooltip() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "item.tooltip",
        json!({ "root": root, "path": "Item/Consume/0200.img/02000000" }),
    )
    .unwrap();

    // 예전 CLI 처럼 직접 만든 결과.
    let archive =
        wz_core::WzArchive::open(root.join("Item").join("Consume").join("Consume_000.wz")).unwrap();
    let image = archive
        .parse_image_at(archive.find_entry_offset("0200.img").unwrap())
        .unwrap();
    let item = image
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "02000000")
        .unwrap();
    let strings = wz_core::WzArchive::open(root.join("String").join("String_000.wz")).unwrap();
    let (arena, sroot) = wz_db::Arena::from_archive(&strings);
    let mut linker = wz_db::StringLinker::new();
    assert!(linker.load_string_wz(&arena, sroot));
    let expected = wz_db::build_item_tooltip(item, "02000000", &linker).unwrap();

    assert_eq!(expected.name, "Red Potion");
    assert_eq!(out["path"], "Item/Consume/0200.img/02000000");
    assert_eq!(out["id"], expected.id);
    assert_eq!(out["name"], expected.name);
    assert_eq!(out["desc"], expected.desc);
    assert_eq!(out["auto_desc"], expected.auto_desc);
    assert_eq!(out["attributes"], json!(expected.attributes));

    // 이름표가 없는 아이템은 빈 이름.
    let out = call(
        &engine,
        "item.tooltip",
        json!({ "root": root, "path": "Item/Consume/0200.img/02000001" }),
    )
    .unwrap();
    assert_eq!(out["name"], "");

    // 이미지 자체(아이템 노드가 아님)는 invalid_input, 없는 String 경로는 not_found.
    let err = call(
        &engine,
        "item.tooltip",
        json!({ "root": root, "path": "Item/Consume/0200.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let err = call(
        &engine,
        "item.tooltip",
        json!({ "root": root, "path": "Item/Consume/0200.img/02000000", "strings": "Nope" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}
