//! `node.query`(#64)를 합성 코퍼스로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn call(engine: &Engine, input: Value) -> Result<Value, wz_app::AppError> {
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir()),
    );
    Registry::builtin().dispatch(engine, "node.query", input, &cx)
}

fn paths(out: &Value) -> Vec<String> {
    out["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["path"].as_str().unwrap().to_owned())
        .collect()
}

/// 예전 `wz query` 구현: 아카이브 전체를 `Arena::from_archive` 로 옮겨 질의한다.
fn old_query(wz: &Path, name: &str, props: &[&str]) -> Vec<(String, String)> {
    let archive = wz_core::WzArchive::open(wz).unwrap();
    let (arena, root) = wz_db::Arena::from_archive(&archive);
    let mut rule = wz_db::QueryRule::target(wz_db::StringComparisonMode::Contains, name);
    rule.search_descendants = true;
    rule.values = props
        .iter()
        .map(|p| wz_app::ops::parse_prop_filter(p).unwrap())
        .collect();
    wz_db::execute_query(&arena, root, &[rule], wz_db::DEFAULT_MAX_RESULTS)
        .results
        .into_iter()
        .map(|r| (r.path, r.value))
        .collect()
}

fn pairs(out: &Value) -> Vec<(String, String)> {
    out["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["path"].as_str().unwrap().to_owned(),
                r["value"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn single_file_matches_the_old_arena_query() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::default();
    for (file, bytes) in [
        ("Models.wz", corpus_builder::models_pkg1()),
        ("Props.wz", corpus_builder::props_pkg1()),
    ] {
        let wz = dir.path().join(file);
        std::fs::write(&wz, bytes).unwrap();
        for (name, props) in [
            ("", vec!["info/price>=5"]),
            ("0", vec!["info/slotMax=100", "info/price<10"]),
            ("incSTR", vec![]),
            ("", vec!["info/islot=Wp"]),
            ("life", vec![]),
        ] {
            let out = call(
                &engine,
                json!({ "root": wz, "name": name, "props": props, "limit": 5000, "max_images": 5000 }),
            )
            .unwrap();
            assert_eq!(
                pairs(&out),
                old_query(&wz, name, &props),
                "{file} name={name:?} props={props:?}"
            );
        }
    }
    // 하나는 실제로 무언가를 찾는다.
    let out = call(
        &engine,
        json!({ "root": dir.path().join("Models.wz"), "props": ["info/price>=5"] }),
    )
    .unwrap();
    assert_eq!(paths(&out), ["0200.img/02000000", "0200.img/02000001"]);
}

/// 같은 이름의 이미지가 둘인 아카이브: 두 이미지 모두 질의된다(예전 `Arena::from_archive` 와 같다).
#[test]
fn duplicate_image_names_keep_each_entry() {
    let body = |price: i32| {
        let mut b = corpus_builder::WzBuilder::new();
        let root = b.root_property_begin();
        let info = b.property_begin("info");
        b.value_int("price", price);
        b.property_end(info, 1);
        b.root_property_end(root, 1);
        b.into_vec()
    };
    let (first, second) = (body(5), body(7));
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Dup.wz");
    std::fs::write(
        &wz,
        corpus_builder::pkg1_with_images(&[("dup.img", &first), ("dup.img", &second)]),
    )
    .unwrap();
    let out = call(
        &Engine::default(),
        json!({ "root": wz, "props": ["info/price>=1"] }),
    )
    .unwrap();
    assert_eq!(pairs(&out), old_query(&wz, "", &["info/price>=1"]));
    let values: Vec<_> = pairs(&out).into_iter().map(|(_, v)| v).collect();
    assert_eq!(values, ["price: 5", "price: 7"]);
}

/// 원시 데이터·캔버스처럼 메타데이터 속성(`sub_property`)을 가진 노드도 그 자식을 질의한다
/// (`node.list` 가 보여 주는 자식과 같다).
#[test]
fn metadata_children_are_queried() {
    let mut b = corpus_builder::WzBuilder::new();
    let root = b.root_property_begin();
    b.raw_data_with_sub("blob", &[1, 2, 3, 4], 1, Some(("magic", 7)));
    b.root_property_end(root, 1);
    let body = b.into_vec();
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Raw.wz");
    std::fs::write(&wz, corpus_builder::pkg1_with_images(&[("raw.img", &body)])).unwrap();
    let engine = Engine::default();

    let out = call(&engine, json!({ "root": wz, "props": ["magic>=7"] })).unwrap();
    assert_eq!(paths(&out), ["raw.img/blob"]);
    // 그 노드를 범위로 잡으면 메타데이터 자식이 바로 아래 항목이다.
    let out = call(
        &engine,
        json!({ "root": wz, "path": "raw.img/blob", "name": "magic" }),
    )
    .unwrap();
    assert_eq!(paths(&out), ["magic"]);
}

/// `Data/Item/Consume/Consume_000.wz` 처럼 폴더로 나뉜 데이터 루트.
fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    let consume = data.join("Item").join("Consume");
    std::fs::create_dir_all(&consume).unwrap();
    std::fs::write(
        consume.join("Consume_000.wz"),
        corpus_builder::models_pkg1(),
    )
    .unwrap();
    std::fs::write(data.join("Etc.wz"), corpus_builder::props_pkg1()).unwrap();
    data
}

#[test]
fn data_root_paths_scope_and_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();

    let out = call(
        &engine,
        json!({ "root": root, "props": ["info/price>=10"] }),
    )
    .unwrap();
    // 나뉜 `Item/Consume` 폴더와 예전 배치 `Etc.wz` 둘 다 본다.
    assert_eq!(
        paths(&out),
        ["Item/Consume/0200.img/02000001", "Etc/01000000.img"]
    );
    assert_eq!(out["truncated"], false);

    // 범위를 좁히면 경로는 그 기준이다.
    let out = call(
        &engine,
        json!({ "root": root, "path": "Item/Consume/0200.img", "props": ["info/price>=1"] }),
    )
    .unwrap();
    assert_eq!(paths(&out), ["02000000", "02000001"]);

    // `name` 은 범위 바로 아래 항목 이름을 거른다(그 아래는 조건만 본다).
    let out = call(
        &engine,
        json!({ "root": root, "name": "Etc", "props": ["info/price>=1"] }),
    )
    .unwrap();
    assert_eq!(paths(&out), ["Etc/01000000.img"]);

    // limit 에 닿으면 truncated.
    let out = call(
        &engine,
        json!({ "root": root, "props": ["info/price>=1"], "limit": 1 }),
    )
    .unwrap();
    assert_eq!(paths(&out).len(), 1);
    assert_eq!(out["truncated"], true);

    // 이미지 상한도 truncated 로 알린다.
    let out = call(
        &engine,
        json!({ "root": root, "props": ["info/price>=1"], "max_images": 1 }),
    )
    .unwrap();
    assert_eq!(out["truncated"], true);

    // `all_images` 는 그 상한을 보지 않는다.
    let query = |extra: Value| {
        let mut input = json!({ "root": root, "props": ["info/price>=1"], "limit": 5000 });
        for (key, value) in extra.as_object().unwrap() {
            input[key] = value.clone();
        }
        call(&engine, input).unwrap()
    };
    let all = query(json!({ "max_images": 1, "all_images": true }));
    assert_eq!(all["truncated"], false);
    assert_eq!(all, query(json!({ "max_images": 5000 })));

    // 비교 기호가 없는 조건, 범위 밖 limit 은 invalid_input. 없는 경로는 not_found.
    for input in [
        json!({ "root": root, "props": ["info/price"] }),
        json!({ "root": root, "limit": 0 }),
        json!({ "root": root, "max_images": 6000 }),
        // 전체 모드에서도 준 상한은 스키마의 범위 안이어야 한다.
        json!({ "root": root, "max_images": 0, "all_images": true }),
    ] {
        let err = call(&engine, input.clone()).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}");
    }
    let err = call(&engine, json!({ "root": root, "path": "Nope" })).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[cfg(unix)]
#[test]
fn folder_links_do_not_loop() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    std::os::unix::fs::symlink(&root, root.join("Item").join("again")).unwrap();
    let out = call(
        &Engine::default(),
        json!({ "root": root, "props": ["info/price>=10"] }),
    )
    .unwrap();
    assert_eq!(
        paths(&out),
        ["Item/Consume/0200.img/02000001", "Etc/01000000.img"]
    );
}

#[test]
fn archive_tree_lists_raw_directory_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Props.wz");
    std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
    let engine = Engine::default();
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir()),
    );
    let tree = |input: Value| Registry::builtin().dispatch(&engine, "archive.tree", input, &cx);

    let out = tree(json!({ "path": wz })).unwrap();
    let root = out["root"].as_array().unwrap();
    let names: Vec<_> = root.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["canvas.img", "01000000.img"]);
    assert!(root
        .iter()
        .all(|e| e["type"] == "image" && e["offset"].is_u64()));
    assert_eq!(out["subdirs"], json!([]));

    // `wz-core` 가 읽은 값 그대로다.
    let archive = wz_core::WzArchive::open(&wz).unwrap();
    let raw = archive.read_tree().unwrap();
    for (entry, raw) in root.iter().zip(&raw.root.entries) {
        assert_eq!(entry["offset"], json!(raw.offset));
        assert_eq!(entry["len"], raw.data_len);
        assert_eq!(entry["cs32"], raw.cs32);
    }
    assert_eq!(
        tree(json!({ "path": wz, "shallow": true })).unwrap()["root"],
        out["root"]
    );

    // 폴더는 invalid_input, 없는 파일은 not_found.
    let err = tree(json!({ "path": dir.path() })).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
    let err = tree(json!({ "path": dir.path().join("none.wz") })).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");
}
