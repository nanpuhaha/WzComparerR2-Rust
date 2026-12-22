//! `unity.*` 연산을 합성 Classic World 폴더로 확인한다(#151). 실제 게임 자산은 쓰지 않는다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn call(engine: &Engine, op: &str, input: Value) -> Result<Value, wz_app::AppError> {
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir().join("wz-app-unity-ops")),
    );
    Registry::builtin().dispatch(engine, op, input, &cx)
}

fn sample() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir
        .path()
        .join("Maple_Data")
        .join("StreamingAssets")
        .join("aa");
    wz_unity::sample::write_classic_dir(&data.join("StandaloneWindows64")).unwrap();
    std::fs::write(
        dir.path().join("Maple_Data").join("app.info"),
        "Nexon\nMaple\n",
    )
    .unwrap();
    std::fs::write(data.join("settings.json"), r#"{"a":"catalog_1.2.3.hash"}"#).unwrap();
    let root = dir.path().join("Maple_Data").display().to_string();
    (dir, root)
}

#[test]
fn info_reports_client_and_index_sizes() {
    let (_dir, root) = sample();
    let engine = Engine::default();
    let out = call(&engine, "unity.info", json!({ "root": root })).unwrap();
    assert_eq!(out["client"]["display_name"], "Maple 1.2.3");
    assert_eq!(out["client"]["company_name"], "Nexon");
    assert_eq!(out["bundles"], 1);
    assert_eq!(out["images"], 3);
    assert_eq!(out["sound_groups"], 1);
    assert_eq!(out["sprite_sheets"], 1);
    assert!(out["bundle_dir"]
        .as_str()
        .unwrap()
        .ends_with("StandaloneWindows64"));
}

#[test]
fn list_walks_folders_then_wzjs_nodes() {
    let (_dir, root) = sample();
    let engine = Engine::default();
    let top = call(&engine, "unity.list", json!({ "root": root })).unwrap();
    let names: Vec<&str> = top["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Character", "Etc", "Sound"]);
    let chars = call(
        &engine,
        "unity.list",
        json!({ "root": root, "path": "Character" }),
    )
    .unwrap();
    assert_eq!(
        chars["items"],
        json!([
            { "name": "_SpriteSheet", "kind": "dir" },
            { "name": "00002000.img", "kind": "image", "class_id": 114 }
        ])
    );
    let nodes = call(
        &engine,
        "unity.list",
        json!({ "root": root, "path": "/Character/00002000.img/" }),
    )
    .unwrap();
    assert_eq!(nodes["path"], "Character/00002000.img");
    assert_eq!(
        nodes["items"],
        json!([
            { "name": "stand", "kind": "sub", "children": 1 },
            { "name": "walk", "kind": "sub", "children": 1 },
            { "name": "info", "kind": "int", "children": 0 }
        ])
    );
    let err = call(
        &engine,
        "unity.list",
        json!({ "root": root, "path": "Nope" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    let err = call(
        &engine,
        "unity.list",
        json!({ "root": root, "path": "Character/00002000.img/none" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn dump_gives_trees_and_text() {
    let (_dir, root) = sample();
    let engine = Engine::default();
    let out = call(
        &engine,
        "unity.dump",
        json!({ "root": root, "path": "Character/00002000.img" }),
    )
    .unwrap();
    assert_eq!(out["nodes"], 6);
    assert_eq!(out["truncated"], false);
    assert_eq!(
        out["tree"]["children"][2],
        json!({ "name": "info", "kind": "int", "value": 7 })
    );
    let shallow = call(
        &engine,
        "unity.dump",
        json!({ "root": root, "path": "Character/00002000.img", "max_depth": 0 }),
    )
    .unwrap();
    assert_eq!(shallow["truncated"], true);
    assert_eq!(shallow["nodes"], 1);
    let text = call(
        &engine,
        "unity.dump",
        json!({ "root": root, "path": "Etc/Data" }),
    )
    .unwrap();
    assert_eq!(text["text"], "{}");
    assert!(text.get("tree").is_none());
}

#[test]
fn image_cuts_frames_into_png_artifacts() {
    let (_dir, root) = sample();
    let engine = Engine::default();
    let out = call(
        &engine,
        "unity.image",
        json!({ "root": root, "path": "Character/00002000.img/stand/0" }),
    )
    .unwrap();
    assert_eq!(
        (out["width"].as_u64(), out["height"].as_u64()),
        (Some(1), Some(2))
    );
    assert_eq!(out["regions"], json!(["KR"]));
    assert_eq!(out["png"]["mime"], "image/png");
    assert_eq!(out["png"]["location"]["kind"], "inline");
    let err = call(
        &engine,
        "unity.image",
        json!({ "root": root, "path": "Character/00002000.img/info" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    let err = call(
        &engine,
        "unity.image",
        json!({ "root": root, "path": "Character/00002000.img/stand/0", "region": "JP" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn missing_folders_are_not_found_and_sources_are_cached() {
    let engine = Engine::default();
    let err = call(&engine, "unity.info", json!({ "root": "/no/such/unity" })).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    let (_dir, root) = sample();
    let a = engine.unity_source(std::path::Path::new(&root)).unwrap();
    let b = engine.unity_source(std::path::Path::new(&root)).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    engine.close_all();
    let c = engine.unity_source(std::path::Path::new(&root)).unwrap();
    assert!(!Arc::ptr_eq(&a, &c));
    // 번들을 제자리에서 덮어쓰면(크기가 바뀐다) 다시 연다.
    let bundle = std::path::Path::new(&root)
        .join("StreamingAssets/aa/StandaloneWindows64/spritesheet_kr.bundle");
    let mut bytes = std::fs::read(&bundle).unwrap();
    bytes.extend_from_slice(&[0; 16]);
    std::fs::write(&bundle, bytes).unwrap();
    let d = engine.unity_source(std::path::Path::new(&root)).unwrap();
    assert!(!Arc::ptr_eq(&c, &d));
}

#[test]
fn sound_groups_list_clips_and_export_ogg() {
    let (_dir, root) = sample();
    let engine = Engine::default();
    let list = call(
        &engine,
        "unity.list",
        json!({ "root": root, "path": "Sound/Bgm00.img" }),
    )
    .unwrap();
    assert_eq!(
        list["items"],
        json!([
            { "name": "Field/Wind", "kind": "sound", "class_id": 83 },
            { "name": "GoPicnic", "kind": "sound", "class_id": 83 }
        ])
    );
    let out = call(
        &engine,
        "unity.sound",
        json!({ "root": root, "path": "Sound/Bgm00.img/GoPicnic" }),
    )
    .unwrap();
    assert_eq!(out["channels"], 2);
    assert_eq!(out["frequency"], 44100);
    assert_eq!(out["duration_ms"], 1500);
    assert_eq!(out["ogg"]["mime"], "audio/ogg");
    let nested = call(
        &engine,
        "unity.sound",
        json!({ "root": root, "path": "Sound/Bgm00.img/Field/Wind" }),
    )
    .unwrap();
    assert_eq!(nested["path"], "Sound/Bgm00.img/Field/Wind");
    // 다른 AudioClip 을 골랐는지(GoPicnic 은 2채널 44.1kHz).
    assert_eq!(nested["channels"], 1);
    assert_eq!(nested["frequency"], 22050);
    assert_eq!(nested["duration_ms"], 500);
    assert_eq!(nested["ogg"]["mime"], "audio/ogg");
    let err = call(
        &engine,
        "unity.sound",
        json!({ "root": root, "path": "Sound/Bgm00.img/Nope" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn compare_reports_image_changes() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    write_sample(&a, &SampleSpec::default()).unwrap();
    write_sample(
        &b,
        &SampleSpec {
            info: 9,
            with_text: false,
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let engine = Engine::default();
    let out = call(
        &engine,
        "unity.compare",
        json!({ "old": a.display().to_string(), "new": b.display().to_string() }),
    )
    .unwrap();
    assert_eq!(
        (
            out["added"].as_u64(),
            out["removed"].as_u64(),
            out["changed"].as_u64()
        ),
        (Some(0), Some(1), Some(1))
    );
    assert_eq!(
        out["changes"][0],
        json!({
            "path": "Character/00002000.img",
            "kind": "changed",
            "content": "wzjs",
            "nodes": [{ "path": "info", "kind": "changed", "old": "7", "new": "9" }],
            "truncated": false
        })
    );
    assert_eq!(out["changes"][1]["kind"], "removed");
    assert_eq!(out["truncated"], false);
}

/// #170: 원본 `WzjsNodeBuilder` 의 `_Prefab`·`_SpriteSheet` 마디.
#[test]
fn prefab_and_sheet_nodes_list_and_render() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let dir = tempfile::tempdir().unwrap();
    write_sample(
        dir.path(),
        &SampleSpec {
            prefab: true,
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let root = dir.path().display().to_string();
    let engine = Engine::default();
    let list = |path: &str| {
        call(&engine, "unity.list", json!({ "root": root, "path": path })).unwrap()["items"].clone()
    };
    let names = |items: &Value| -> Vec<(String, String)> {
        items
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["name"].as_str().unwrap().to_string(),
                    i["kind"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let top = names(&list(""));
    assert!(top.contains(&("_Prefab".into(), "dir".into())), "{top:?}");
    assert_eq!(
        names(&list("_Prefab/UI")),
        [("UIMiniMap.prefab".to_string(), "prefab".to_string())]
    );
    let root_go = list("_Prefab/UI/UIMiniMap.prefab");
    assert_eq!(root_go[0]["kind"], "info");
    assert_eq!(root_go[0]["fields"][0], "Type: GameObject");
    let comps = names(&list("_Prefab/UI/UIMiniMap.prefab/UIMiniMap/_Components/1"));
    assert_eq!(comps, [("mark".to_string(), "canvas".to_string())]);

    let mark = call(
        &engine,
        "unity.image",
        json!({ "root": root, "path": "_Prefab/UI/UIMiniMap.prefab/UIMiniMap/_Components/1/mark" }),
    )
    .unwrap();
    assert_eq!(
        (mark["width"].as_u64(), mark["height"].as_u64()),
        (Some(1), Some(2))
    );

    let sheet = call(
        &engine,
        "unity.image",
        json!({ "root": root, "path": "Character/_SpriteSheet/00002000.img" }),
    )
    .unwrap();
    assert_eq!(sheet["regions"], json!(["KR/0"]));
    assert_eq!(
        (sheet["width"].as_u64(), sheet["height"].as_u64()),
        (Some(2), Some(2))
    );

    let err = call(
        &engine,
        "unity.list",
        json!({ "root": root, "path": "_Prefab/Nope" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

/// #171: 가상 경로 연산(`node.*`·`canvas.export_png`)이 Classic World 폴더를 데이터 루트로 받는다.
#[test]
fn workspace_ops_walk_unity_data_like_wz() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let dir = tempfile::tempdir().unwrap();
    write_sample(
        dir.path(),
        &SampleSpec {
            prefab: true,
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let root = dir.path().display().to_string();
    let engine = Engine::default();
    let list = |path: &str| {
        let out = call(&engine, "node.list", json!({ "root": root, "path": path })).unwrap();
        out["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                format!(
                    "{}:{}:{}",
                    c["name"].as_str().unwrap(),
                    c["kind"].as_str().unwrap(),
                    c["value_type"].as_str().unwrap_or("-")
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        list(""),
        [
            "Character:directory:-",
            "Etc:directory:-",
            "Sound:directory:-",
            "_Prefab:directory:-",
        ]
    );
    assert_eq!(
        list("Character"),
        ["_SpriteSheet:directory:-", "00002000.img:image:-"]
    );
    assert_eq!(
        list("Character/00002000.img"),
        [
            "stand:property:Property",
            "walk:property:Property",
            "info:property:Int",
        ]
    );
    assert_eq!(list("Character/00002000.img/info"), Vec::<String>::new());

    let info = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "Character/00002000.img/info" }),
    )
    .unwrap();
    assert_eq!(info["node"]["value"], 7);
    assert_eq!(info["node"]["value_type"], "Int");
    let image = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "Character/00002000.img", "depth": 2 }),
    )
    .unwrap();
    assert_eq!(image["node"]["kind"], "image");
    assert_eq!(
        image["node"]["children"][0]["children"][0]["value_type"],
        "Canvas"
    );
    let go = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "_Prefab/UI/UIMiniMap.prefab/UIMiniMap", "depth": 0 }),
    )
    .unwrap();
    assert_eq!(go["node"]["value"][0], "Type: GameObject");

    for path in [
        "Character/00002000.img/stand/0",
        "_Prefab/UI/UIMiniMap.prefab/UIMiniMap/_Components/1/mark",
    ] {
        let png = call(
            &engine,
            "canvas.export_png",
            json!({ "root": root, "path": path }),
        )
        .unwrap();
        assert_eq!(
            (png["width"].as_u64(), png["height"].as_u64()),
            (Some(1), Some(2)),
            "{path}"
        );
    }

    let missing = call(
        &engine,
        "node.list",
        json!({ "root": root, "path": "Character/Nope.img" }),
    )
    .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
    let search = call(
        &engine,
        "node.search",
        json!({ "root": root, "name": "stand" }),
    )
    .unwrap_err();
    assert_eq!(search.code, ErrorCode::UnsupportedFormat);
}
