//! `mob.model`·`npc.model`·`map.model`·`skill.model`(#64)을 합성 코퍼스로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

/// 예전 CLI 처럼 아카이브에서 직접 읽어 이름을 붙인 이미지.
fn image(archive: &wz_core::WzArchive, name: &str) -> wz_core::Node {
    let mut node = archive
        .parse_image_at(archive.find_entry_offset(name).unwrap())
        .unwrap();
    node.name = name.into();
    node
}

#[test]
fn image_models_match_wz_avatar() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Models.wz");
    std::fs::write(&wz, corpus_builder::models_pkg1()).unwrap();
    let archive = wz_core::WzArchive::open(&wz).unwrap();
    let engine = Engine::default();

    let mob = image(&archive, "8800000.img");
    let expected = wz_avatar::mob_model_json(
        &wz_avatar::Mob::create_from_node(&mob, &[], &mob, None).unwrap(),
    );
    let out = call(
        &engine,
        "mob.model",
        json!({ "root": wz, "path": "8800000.img" }),
    )
    .unwrap();
    assert_eq!(out["path"], "8800000.img");
    assert_eq!(out["model"], expected);
    assert_eq!(out["model"]["id"], 8_800_000);

    let npc = image(&archive, "1002000.img");
    let expected = wz_avatar::npc_model_json(
        &wz_avatar::Npc::create_from_node(&npc, &[], &npc, None).unwrap(),
    );
    let out = call(
        &engine,
        "npc.model",
        json!({ "root": wz, "path": "1002000.img" }),
    )
    .unwrap();
    assert_eq!(out["model"], expected);

    let map = image(&archive, "100000000.img");
    let expected = wz_avatar::map_model_json(
        &wz_avatar::MapModel::create_from_node(&map, &[], &map, None).unwrap(),
    );
    let out = call(
        &engine,
        "map.model",
        json!({ "root": wz, "path": "100000000.img" }),
    )
    .unwrap();
    assert_eq!(out["model"], expected);

    // 종류가 다른 이미지(맵 ID 는 9자리)와 디렉터리는 invalid_input.
    let err = call(
        &engine,
        "map.model",
        json!({ "root": wz, "path": "8800000.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let err = call(&engine, "mob.model", json!({ "root": wz, "path": "" })).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

#[test]
fn skill_models_list_filter_and_truncate() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Models.wz");
    std::fs::write(&wz, corpus_builder::models_pkg1()).unwrap();
    let archive = wz_core::WzArchive::open(&wz).unwrap();
    let book = image(&archive, "100.img");
    let skills = book
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "skill")
        .unwrap();
    let expected: Vec<Value> = skills
        .object_children()
        .iter()
        .map(|node| {
            let base = ["skill".to_owned(), node.name.to_string()];
            wz_avatar::skill_model_json(
                &wz_avatar::Skill::create_from_node(&book, &base, node).unwrap(),
            )
        })
        .collect();
    assert_eq!(expected.len(), 2);

    let engine = Engine::default();
    let out = call(
        &engine,
        "skill.model",
        json!({ "root": wz, "path": "100.img" }),
    )
    .unwrap();
    assert_eq!(out["skills"], json!(expected));
    assert_eq!(out["truncated"], false);

    let out = call(
        &engine,
        "skill.model",
        json!({ "root": wz, "path": "100.img", "limit": 1 }),
    )
    .unwrap();
    assert_eq!(out["skills"], json!([expected[0]]));
    assert_eq!(out["truncated"], true);

    let out = call(
        &engine,
        "skill.model",
        json!({ "root": wz, "path": "100.img", "id": "1001004" }),
    )
    .unwrap();
    assert_eq!(out["skills"], json!([expected[1]]));

    let err = call(
        &engine,
        "skill.model",
        json!({ "root": wz, "path": "100.img", "id": "9999999" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn item_and_gear_models_match_wz_avatar() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Models.wz");
    std::fs::write(&wz, corpus_builder::models_pkg1()).unwrap();
    let archive = wz_core::WzArchive::open(&wz).unwrap();
    let engine = Engine::default();

    let consume = image(&archive, "0200.img");
    let expected: Vec<Value> = consume
        .object_children()
        .iter()
        .map(|node| {
            let base = [node.name.to_string()];
            wz_avatar::item_model_json(
                &wz_avatar::Item::create_from_node(&consume, &base, node).unwrap(),
            )
        })
        .collect();
    assert_eq!(expected.len(), 2);
    let out = call(
        &engine,
        "item.model",
        json!({ "root": wz, "path": "0200.img" }),
    )
    .unwrap();
    assert_eq!(out["items"], json!(expected));
    assert_eq!(out["truncated"], false);
    let out = call(
        &engine,
        "item.model",
        json!({ "root": wz, "path": "0200.img", "id": "02000001" }),
    )
    .unwrap();
    assert_eq!(out["items"], json!([expected[1]]));
    let out = call(
        &engine,
        "item.model",
        json!({ "root": wz, "path": "0200.img", "limit": 1 }),
    )
    .unwrap();
    assert_eq!(out["truncated"], true);
    let err = call(
        &engine,
        "item.model",
        json!({ "root": wz, "path": "0200.img", "id": "02999999" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);

    let gear = image(&archive, "01302000.img");
    let expected = wz_avatar::gear_model_json(
        &wz_avatar::Gear::create_from_node(&gear, &[], &gear, &wz_avatar::GearDeps::default())
            .unwrap(),
        &Default::default(),
        &Default::default(),
    );
    let out = call(
        &engine,
        "gear.model",
        json!({ "root": wz, "path": "01302000.img" }),
    )
    .unwrap();
    assert_eq!(out["model"], expected);
    let err = call(
        &engine,
        "gear.model",
        json!({ "root": wz, "path": "0200.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}
