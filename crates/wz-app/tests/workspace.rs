//! 합성 코퍼스(`corpus_builder::props_pkg1`)로 가상 경로 연산을 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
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

/// `Data/Item/Item_000.wz`(분할 팩)와 `Data/Etc.wz`(예전 배치)를 만든다.
fn data_root(dir: &Path) -> std::path::PathBuf {
    let bytes = corpus_builder::props_pkg1();
    let data = dir.join("Data");
    std::fs::create_dir_all(data.join("Item")).unwrap();
    std::fs::write(data.join("Item").join("Item_000.wz"), &bytes).unwrap();
    std::fs::write(data.join("Etc.wz"), &bytes).unwrap();
    data
}

#[test]
fn lists_split_packs_and_legacy_files_as_directories() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let out = call(&engine, "node.list", json!({ "root": root })).unwrap();
    let names: Vec<_> = out["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["name"].as_str().unwrap(), c["kind"].as_str().unwrap()))
        .collect();
    assert_eq!(names, [("Item", "directory"), ("Etc", "directory")]);

    let out = call(
        &engine,
        "node.list",
        json!({ "root": root, "path": "Item" }),
    )
    .unwrap();
    assert_eq!(out["total"], 2);
    assert_eq!(out["children"][1]["name"], "01000000.img");
    assert_eq!(out["children"][1]["kind"], "image");
}

#[test]
fn pages_with_limit_and_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let path = "Item/01000000.img/info";
    let first = call(
        &engine,
        "node.list",
        json!({ "root": root, "path": path, "limit": 4 }),
    )
    .unwrap();
    assert_eq!(first["total"], 10);
    assert_eq!(first["truncated"], true);
    assert_eq!(first["next_cursor"], "4");
    let rest = call(
        &engine,
        "node.list",
        json!({ "root": root, "path": path, "limit": 100, "cursor": "4" }),
    )
    .unwrap();
    assert_eq!(rest["children"].as_array().unwrap().len(), 6);
    assert_eq!(rest["truncated"], false);
    assert!(rest.get("next_cursor").is_none());
}

#[test]
fn gets_values_through_a_virtual_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "Etc/01000000.img/info/islot", "depth": 0 }),
    )
    .unwrap();
    assert_eq!(out["node"]["value"], "Cp");
    assert_eq!(out["node"]["value_type"], "String");

    let out = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "/Item//canvas.img/canvas/" }),
    )
    .unwrap();
    assert_eq!(out["path"], "Item/canvas.img/canvas");
    assert_eq!(out["node"]["value"]["width"], 4);
    assert_eq!(out["node"]["value_type"], "Canvas");

    // 한 파일을 루트로 열어도 같다.
    let file = root.join("Etc.wz");
    let out = call(
        &engine,
        "node.get",
        json!({ "root": file, "path": "01000000.img/info/tuc", "depth": 0 }),
    )
    .unwrap();
    assert_eq!(out["node"]["value"], 7);
}

#[test]
fn depth_and_node_budget_limit_expansion() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "Item/01000000.img", "depth": 2, "max_nodes": 3 }),
    )
    .unwrap();
    assert_eq!(out["truncated"], true);
    assert_eq!(out["node"]["kind"], "image");
    let info = &out["node"]["children"][0];
    assert_eq!(info["name"], "info");
    assert_eq!(info["children"].as_array().unwrap().len(), 2);
}

#[test]
fn missing_paths_and_bad_input_have_stable_codes() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let err = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "Item/x.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    let err = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "Item/../Etc" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let err = call(&engine, "node.list", json!({ "root": root, "limit": 0 })).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let err = call(
        &engine,
        "node.list",
        json!({ "root": dir.path().join("nope") }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    let err = call(&engine, "node.list", json!({ "root": root, "bogus": 1 })).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

#[test]
fn search_finds_names_and_values() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "node.search",
        json!({ "root": root, "path": "Item", "name": "inc", "value_contains": "3" }),
    )
    .unwrap();
    let paths: Vec<_> = out["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["Item/01000000.img/info/incSTR"]);

    let out = call(
        &engine,
        "node.search",
        json!({ "root": root, "name": "img", "limit": 3 }),
    )
    .unwrap();
    assert_eq!(out["hits"].as_array().unwrap().len(), 3);
    assert_eq!(out["truncated"], true);

    let out = call(
        &engine,
        "node.search",
        json!({ "root": root, "name": "caption", "max_images": 1 }),
    )
    .unwrap();
    assert_eq!(out["images_scanned"], 1);
    assert_eq!(out["truncated"], true);
}

#[test]
fn detect_reports_header_and_version() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let out = call(
        &Engine::default(),
        "archive.detect",
        json!({ "path": root.join("Etc.wz") }),
    )
    .unwrap();
    assert_eq!(out["header"]["profile"], "PKG1_ENCVER_MISSING");
    assert_eq!(out["version"]["wz_version"], 777);
    assert_eq!(out["version"]["root_entry_count"], 2);
}

#[test]
fn engine_reuses_opened_archives() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    for _ in 0..3 {
        call(
            &engine,
            "node.list",
            json!({ "root": root, "path": "Item" }),
        )
        .unwrap();
    }
    let stats = call(&engine, "engine.stats", json!({})).unwrap();
    assert_eq!(stats["open_archives"], 1);
    assert_eq!(stats["archive_misses"], 1);
    assert_eq!(stats["archive_hits"], 2);
}
