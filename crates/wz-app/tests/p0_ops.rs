//! `string.lookup`·`canvas.export_png`·`archive.diff` 를 합성 코퍼스로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn call(engine: &Engine, op: &str, input: Value) -> Result<Value, wz_app::AppError> {
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir().join("wz-app-p0-ops")),
    );
    Registry::builtin().dispatch(engine, op, input, &cx)
}

/// `Data/String/String_000.wz` 와 `Data/Item/Item_000.wz`.
fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    std::fs::create_dir_all(data.join("String")).unwrap();
    std::fs::create_dir_all(data.join("Item")).unwrap();
    std::fs::write(
        data.join("String").join("String_000.wz"),
        corpus_builder::strings_pkg1(),
    )
    .unwrap();
    std::fs::write(
        data.join("Item").join("Item_000.wz"),
        corpus_builder::props_pkg1(),
    )
    .unwrap();
    data
}

fn names(out: &Value) -> Vec<(String, i64, String)> {
    out["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["kind"].as_str().unwrap().to_owned(),
                m["id"].as_i64().unwrap(),
                m["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn string_lookup_by_id_name_and_kind() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();

    let out = call(
        &engine,
        "string.lookup",
        json!({ "root": root, "id": 1302000 }),
    )
    .unwrap();
    assert_eq!(names(&out), [("eqp".into(), 1302000, "Sword".into())]);
    assert_eq!(out["matches"][0]["desc"], "A plain sword.");
    assert_eq!(out["matches"][0]["full_path"], "Eqp.img/Eqp/Weapon/1302000");

    let out = call(
        &engine,
        "string.lookup",
        json!({ "root": root, "name_contains": "SNAIL" }),
    )
    .unwrap();
    assert_eq!(
        names(&out),
        [
            ("mob".into(), 100100, "Snail".into()),
            ("mob".into(), 100101, "Blue Snail".into())
        ]
    );
    assert_eq!(out["truncated"], false);

    let out = call(
        &engine,
        "string.lookup",
        json!({ "root": root, "name_contains": "snail", "limit": 1 }),
    )
    .unwrap();
    assert_eq!(names(&out).len(), 1);
    assert_eq!(out["truncated"], true);

    let out = call(
        &engine,
        "string.lookup",
        json!({ "root": root, "kind": "eqp", "name_contains": "snail" }),
    )
    .unwrap();
    assert!(names(&out).is_empty());

    // 종류만 주면 그 종류를 ID 순서로 모두 준다. 종류도 없으면 무엇을 찾을지 물어야 한다.
    let out = call(
        &engine,
        "string.lookup",
        json!({ "root": root, "kind": "mob" }),
    )
    .unwrap();
    let ids: Vec<_> = names(&out).into_iter().map(|(_, id, _)| id).collect();
    assert!(
        ids.starts_with(&[100100, 100101]) && ids.is_sorted(),
        "{ids:?}"
    );
    for input in [
        json!({ "root": root }),
        json!({ "root": root, "kind": "mob", "name_contains": "" }),
    ] {
        let err = call(&engine, "string.lookup", input).unwrap_err();
        assert_eq!(err.code, wz_app::ErrorCode::InvalidInput);
    }

    // 한 파일을 루트로 열면 path 는 "".
    let file = root.join("String").join("String_000.wz");
    let out = call(
        &engine,
        "string.lookup",
        json!({ "root": file, "path": "", "id": 100100 }),
    )
    .unwrap();
    assert_eq!(names(&out), [("mob".into(), 100100, "Snail".into())]);
}

#[test]
fn string_lookup_rejects_empty_queries_and_missing_tables() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let err = call(&engine, "string.lookup", json!({ "root": root })).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let err = call(
        &engine,
        "string.lookup",
        json!({ "root": root, "id": 1, "limit": 0 }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let err = call(
        &engine,
        "string.lookup",
        json!({ "root": root, "path": "Nope", "id": 1 }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn canvas_export_png_returns_a_png() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "canvas.export_png",
        json!({ "root": root, "path": "Item/canvas.img/canvas" }),
    )
    .unwrap();
    assert_eq!(out["width"], 4);
    assert_eq!(out["height"], 4);
    assert_eq!(out["png"]["mime"], "image/png");
    // 작은 PNG 는 응답 안에 Base64 로 온다. PNG 시그니처 89 50 4E 47 = "iVBORw".
    assert_eq!(out["png"]["location"]["kind"], "inline");
    assert!(out["png"]["location"]["base64"]
        .as_str()
        .unwrap()
        .starts_with("iVBORw"));

    // 이미지 루트를 주면 그 안 첫 캔버스.
    let out = call(
        &engine,
        "canvas.export_png",
        json!({ "root": root, "path": "Item/canvas.img" }),
    )
    .unwrap();
    assert_eq!(out["width"], 4);

    let err = call(
        &engine,
        "canvas.export_png",
        json!({ "root": root, "path": "Item/01000000.img/info" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

#[test]
fn archive_diff_lists_changes_and_pages() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let engine = Engine::default();
    let old = root.join("Item").join("Item_000.wz");
    let new = root.join("String").join("String_000.wz");

    let same = call(&engine, "archive.diff", json!({ "old": old, "new": old })).unwrap();
    assert_eq!(same["total"], 0);
    assert_eq!(same["truncated"], false);

    let whole = call(&engine, "archive.diff", json!({ "old": old, "new": new })).unwrap();
    let total = whole["total"].as_u64().unwrap();
    assert!(total >= 4, "{whole}");
    let kinds: Vec<&str> = whole["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert!(
        kinds.contains(&"append") && kinds.contains(&"delete"),
        "{kinds:?}"
    );

    let first = call(
        &engine,
        "archive.diff",
        json!({ "old": old, "new": new, "limit": 2 }),
    )
    .unwrap();
    assert_eq!(first["truncated"], true);
    let rest = call(
        &engine,
        "archive.diff",
        json!({ "old": old, "new": new, "limit": 5000, "cursor": first["next_cursor"] }),
    )
    .unwrap();
    let mut paged = first["items"].as_array().unwrap().clone();
    paged.extend(rest["items"].as_array().unwrap().iter().cloned());
    assert_eq!(&paged, whole["items"].as_array().unwrap());

    let err = call(
        &engine,
        "archive.diff",
        json!({ "old": old, "new": new, "png_comparison": "bogus" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

/// `all` 은 한 쪽 상한(5000)을 넘는 차이도 한 번에 돌려주고, 쪽으로 나눠 받은 것과 같다(#235).
#[test]
fn archive_diff_all_returns_more_than_one_page() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, count: usize| {
        let mut builder = corpus_builder::WzBuilder::new();
        let root = builder.root_property_begin();
        for i in 0..count {
            builder.value_int(&format!("p{i}"), 1);
        }
        builder.root_property_end(root, count);
        let path = dir.path().join(name);
        let body = builder.into_vec();
        let pack = corpus_builder::pkg1_with_images(&[("a.img", body.as_slice())]);
        std::fs::write(&path, pack).unwrap();
        path
    };
    let (old, new) = (write("old.wz", 1), write("new.wz", 6001));
    let engine = Engine::default();
    let diff = |extra: Value| {
        let mut input = json!({ "old": old, "new": new });
        for (key, value) in extra.as_object().unwrap() {
            input[key] = value.clone();
        }
        call(&engine, "archive.diff", input)
    };
    let all = diff(json!({ "all": true, "limit": 1 })).unwrap();
    let items = all["items"].as_array().unwrap();
    assert!(items.len() >= 6000, "{}", items.len());
    assert_eq!(all["total"], items.len());
    assert_eq!(all["truncated"], false);
    assert!(all.get("next_cursor").is_none());

    let first = diff(json!({ "limit": 5000 })).unwrap();
    let rest = diff(json!({ "limit": 5000, "cursor": first["next_cursor"] })).unwrap();
    let paged = [&first, &rest].map(|page| page["items"].as_array().unwrap().clone());
    assert_eq!(&paged.concat(), items);

    // 커서와는 함께 못 쓰고, 준 `limit` 은 `all` 이어도 스키마의 범위 안이어야 한다.
    for bad in [
        json!({ "cursor": first["next_cursor"] }),
        json!({ "limit": 0 }),
    ] {
        let mut input = bad.clone();
        input["all"] = true.into();
        assert_eq!(
            diff(input).unwrap_err().code,
            ErrorCode::InvalidInput,
            "{bad}"
        );
    }
}
