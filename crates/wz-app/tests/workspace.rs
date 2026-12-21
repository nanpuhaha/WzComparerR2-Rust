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
fn names(list: &Value, key: &str) -> Vec<String> {
    list[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            c[if key == "hits" { "path" } else { "name" }]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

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
    let cursor = first["next_cursor"].as_str().unwrap().to_owned();
    let rest = call(
        &engine,
        "node.list",
        json!({ "root": root, "path": path, "limit": 100, "cursor": cursor }),
    )
    .unwrap();
    assert_eq!(rest["truncated"], false);
    assert!(rest.get("next_cursor").is_none());

    // 두 쪽을 이으면 한 번에 받은 목록과 같다(겹치거나 빠지지 않는다).
    let whole = call(
        &engine,
        "node.list",
        json!({ "root": root, "path": path, "limit": 100 }),
    )
    .unwrap();
    let mut paged = names(&first, "children");
    assert_eq!(paged.len(), 4);
    paged.extend(names(&rest, "children"));
    assert_eq!(paged, names(&whole, "children"));

    // 커서가 가리키는 앞 항목이 달라졌으면(목록이 바뀌었으면) 이어 받지 않는다.
    for bad in ["4:someone-else", "4", "0:x", "99:x"] {
        let err = call(
            &engine,
            "node.list",
            json!({ "root": root, "path": path, "cursor": bad }),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{bad}");
    }
}

#[test]
fn get_expands_directories_to_the_requested_depth() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "", "depth": 3 }),
    )
    .unwrap();
    assert_eq!(out["truncated"], false);
    let item = &out["node"]["children"][0];
    assert_eq!(item["name"], "Item");
    assert_eq!(item["child_count"], 2);
    let image = &item["children"][1];
    assert_eq!(image["name"], "01000000.img");
    assert_eq!(image["kind"], "image");
    assert_eq!(image["children"][0]["name"], "info");
    // depth 3 의 마지막 단계는 값만 있고 더 펼치지 않는다.
    assert!(image["children"][0].get("children").is_none());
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
    assert_eq!(
        names(&out, "hits"),
        ["Item/canvas.img", "Item/01000000.img", "Etc/canvas.img"]
    );
    assert_eq!(out["truncated"], true);

    // 결과가 차면 그 항목 안으로 들어가지 않는다(이미지를 파싱하지 않는다).
    let out = call(
        &engine,
        "node.search",
        json!({ "root": root, "path": "Item", "name": "canvas.img", "limit": 1 }),
    )
    .unwrap();
    assert_eq!(names(&out, "hits"), ["Item/canvas.img"]);
    assert_eq!(out["images_scanned"], 0);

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
fn search_bounds_are_validated() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    for max_images in [0, 5001] {
        let err = call(
            &engine,
            "node.search",
            json!({ "root": root, "name": "x", "max_images": max_images }),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }
}

#[cfg(unix)]
#[test]
fn search_does_not_loop_through_folder_links() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    std::os::unix::fs::symlink(&root, root.join("Item").join("again")).unwrap();
    // 가리키는 곳이 없는 링크는 목록에서 빠진다.
    std::os::unix::fs::symlink(dir.path().join("gone"), root.join("dangling")).unwrap();
    let engine = Engine::default();
    let out = call(
        &engine,
        "node.search",
        json!({ "root": root, "name": "incSTR" }),
    )
    .unwrap();
    assert_eq!(
        names(&out, "hits"),
        [
            "Item/01000000.img/info/incSTR",
            "Etc/01000000.img/info/incSTR"
        ]
    );
    let out = call(&engine, "node.list", json!({ "root": root })).unwrap();
    assert!(!names(&out, "children").contains(&"dangling".to_owned()));
}

#[cfg(unix)]
#[test]
fn search_keeps_archives_merged_into_a_linked_folder() {
    // `B` 는 빈 폴더 `A` 를 가리키는 링크이고, `B.wz` 가 그 디렉터리에 합쳐진다.
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data");
    std::fs::create_dir_all(data.join("A")).unwrap();
    std::os::unix::fs::symlink(data.join("A"), data.join("B")).unwrap();
    std::fs::write(data.join("B.wz"), corpus_builder::props_pkg1()).unwrap();
    let out = call(
        &Engine::default(),
        "node.search",
        json!({ "root": data, "name": "incSTR" }),
    )
    .unwrap();
    assert_eq!(names(&out, "hits"), ["B/01000000.img/info/incSTR"]);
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
    assert_eq!(out["header"]["dir_start_position"], 60);
    assert_eq!(out["version"]["wz_version"], 777);
    assert_eq!(out["version"]["root_entry_count"], 2);
}

#[test]
fn detect_reports_unknown_headers_without_failing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("not-a-wz.bin");
    std::fs::write(&file, b"hello, not a wz file").unwrap();
    let out = call(
        &Engine::default(),
        "archive.detect",
        json!({ "path": file }),
    )
    .unwrap();
    assert_eq!(out["file_size"], 20);
    assert!(out.get("header").is_none());
    assert!(!out["header_error"].as_str().unwrap().is_empty());
    assert!(out.get("version").is_none());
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

/// 원본 `Wz_Structure.LoadImg`(#104): 이미지 본문만 있는 `.img` 파일도 이미지로 연다.
#[test]
fn standalone_img_files_open_as_images() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Dump");
    std::fs::create_dir_all(data.join("Sub")).unwrap();
    std::fs::write(data.join("canvas.img"), corpus_builder::canvas_img_body()).unwrap();
    std::fs::write(
        data.join("Sub").join("canvas.img"),
        corpus_builder::canvas_img_body(),
    )
    .unwrap();
    // 이름만 `.img` 인 다른 파일은 폴더 목록을 막지 않고 빠진다.
    std::fs::write(data.join("junk.img"), b"not an image at all").unwrap();
    // 같은 이미지가 WZ 팩 안에 있을 때와 비교한다.
    let pack = dir.path().join("props.wz");
    std::fs::write(&pack, corpus_builder::props_pkg1()).unwrap();
    let engine = Engine::default();

    let out = call(&engine, "node.list", json!({ "root": data })).unwrap();
    assert_eq!(names(&out, "children"), ["Sub", "canvas.img"]);
    assert_eq!(out["children"][1]["kind"], "image");

    let get = |root: &Path, path: &str| {
        call(
            &engine,
            "node.get",
            json!({ "root": root, "path": path, "depth": 3 }),
        )
        .unwrap()["node"]
            .clone()
    };
    let expected = get(&pack, "canvas.img");
    assert_eq!(get(&data, "canvas.img"), expected);
    assert_eq!(get(&data, "Sub/canvas.img"), expected);
    assert_eq!(get(&data, "canvas.img")["children"][0]["value"], 1);

    // 픽셀도 같다(캔버스 오프셋은 파일 처음부터다).
    let png = |root: &Path| {
        call(
            &engine,
            "canvas.export_png",
            json!({ "root": root, "path": "canvas.img/canvas" }),
        )
        .unwrap()["png"]
            .clone()
    };
    assert_eq!(png(&data), png(&pack));

    // `.img` 파일 하나를 루트로 열면 그 이미지 하나가 있다(원본은 파일 노드 아래 이미지 노드).
    let file = data.join("canvas.img");
    let out = call(&engine, "node.list", json!({ "root": file })).unwrap();
    assert_eq!(names(&out, "children"), ["canvas.img"]);
    assert_eq!(get(&file, "canvas.img"), expected);

    // 이미지가 아닌 `.img` 를 직접 열면 오류다.
    let err = call(
        &engine,
        "node.list",
        json!({ "root": data.join("junk.img") }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::CorruptData, "{err:?}");
}
