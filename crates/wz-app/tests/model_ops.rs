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

/// `archive.models`(#235)는 파일의 이미지마다 `mob.model` 등과 같은 모델을 이미지 순서대로 모은다.
#[test]
fn archive_models_collects_every_image_of_the_kind() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Models.wz");
    std::fs::write(&wz, corpus_builder::models_pkg1()).unwrap();
    let engine = Engine::default();
    let models = |extra: Value| {
        let mut input = json!({ "path": wz });
        for (key, value) in extra.as_object().unwrap() {
            input[key] = value.clone();
        }
        call(&engine, "archive.models", input)
    };
    let one =
        |op: &str, image: &str| call(&engine, op, json!({ "root": wz, "path": image })).unwrap();

    let mob = models(json!({ "kind": "mob" })).unwrap();
    assert_eq!(
        mob["rows"],
        json!([
            { "image": "8800000.img", "mob": one("mob.model", "8800000.img")["model"] },
            { "image": "1002000.img", "mob": one("mob.model", "1002000.img")["model"] },
        ])
    );
    assert_eq!(mob["truncated"], false);
    for (kind, image, key, expected) in [
        (
            "map",
            "100000000.img",
            "map",
            &one("map.model", "100000000.img")["model"],
        ),
        (
            "gear",
            "01302000.img",
            "gear",
            &one("gear.model", "01302000.img")["model"],
        ),
        (
            "skill",
            "100.img",
            "skills",
            &one("skill.model", "100.img")["skills"],
        ),
        (
            "item",
            "0200.img",
            "items",
            &one("item.model", "0200.img")["items"],
        ),
    ] {
        let out = models(json!({ "kind": kind, "image": image })).unwrap();
        assert_eq!(
            out["rows"],
            json!([{ "image": image, key: expected }]),
            "{kind}"
        );
        // 파일 전체에서도 같은 줄이 나온다.
        let whole = models(json!({ "kind": kind, "all": true, "limit": 0 })).unwrap();
        assert!(
            whole["rows"].as_array().unwrap().contains(&out["rows"][0]),
            "{kind}"
        );
        assert_eq!(whole["truncated"], false, "{kind}");
    }

    // 상한은 모델 수로 센다(스킬은 이미지 안에서도 자른다).
    let first = models(json!({ "kind": "mob", "limit": 1 })).unwrap();
    assert_eq!(first["rows"].as_array().unwrap().len(), 1);
    assert_eq!(first["truncated"], true);
    let skills = models(json!({ "kind": "skill", "image": "100.img", "limit": 1 })).unwrap();
    assert_eq!(skills["rows"][0]["skills"].as_array().unwrap().len(), 1);
    assert_eq!(skills["truncated"], true);

    // 0 개면 없는 이미지여도 빈 결과다.
    let none = models(json!({ "kind": "mob", "image": "nope.img", "limit": 0 })).unwrap();
    assert_eq!(none["rows"], json!([]));
    let err = models(json!({ "kind": "mob", "image": "nope.img" })).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    let err = call(
        &engine,
        "archive.models",
        json!({ "path": dir.path(), "kind": "mob" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}
