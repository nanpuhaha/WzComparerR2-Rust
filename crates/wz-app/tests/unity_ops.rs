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
            { "name": "info", "kind": "int", "children": 0, "fields": ["Value: 7"] }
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
    // 그 지역판에 프레임이 없으면 있는 지역판을 알려 준다(#195, GUI 지역판 고르기).
    assert_eq!(err.details, Some(json!({ "regions": ["KR"] })));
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
    // WZ 에서만 되는 연산은 경로를 풀기 전에 unsupported_format(없는 경로여도).
    for (op, input) in [
        (
            "spine.info",
            json!({ "root": root, "path": "_Prefab/UI/UIMiniMap.prefab" }),
        ),
        (
            "spine.info",
            json!({ "root": root, "path": "Nope/x.img/y" }),
        ),
        (
            "item.tooltip",
            json!({ "root": root, "path": "Character/00002000.img" }),
        ),
    ] {
        let err = call(&engine, op, input).unwrap_err();
        assert_eq!(err.code, ErrorCode::UnsupportedFormat, "{op}: {err:?}");
    }
}

#[test]
fn unity_root_paths_follow_the_listing() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let dir = tempfile::tempdir().unwrap();
    write_sample(
        dir.path(),
        &SampleSpec {
            duplicate_info: true,
            fractional_vector: true,
            ..SampleSpec::default()
        },
    )
    .unwrap();
    // 이름만 `.img` 인 폴더가 있어도 Unity 루트로 본다.
    std::fs::create_dir(dir.path().join("backup.img")).unwrap();
    let root = dir.path().display().to_string();
    let engine = Engine::default();
    let get = |path: &str| {
        call(
            &engine,
            "node.get",
            json!({ "root": root, "path": path, "depth": 1 }),
        )
    };

    // 이름에 `/` 가 든 소리 조각도 목록에 나온 경로 그대로 연다.
    let wind = get("Sound/Bgm00.img/Field/Wind").unwrap();
    assert_eq!(wind["node"]["value_type"], "Sound");
    assert_eq!(wind["node"]["value"]["channels"], 1);

    // TextAsset 이미지는 펼치지 않는 잎이다.
    let data = get("Etc/Data").unwrap();
    assert_eq!(data["node"]["kind"], "image");
    assert_eq!(data["node"]["child_count"], 0);
    assert_eq!(get("Etc/Data/x").unwrap_err().code, ErrorCode::NotFound);

    // 같은 이름의 형제는 첫 것으로(타입·값·자식이 같은 마디).
    let image = get("Character/00002000.img").unwrap();
    let names: Vec<&str> = image["node"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["stand", "walk", "info", "pos"]);
    // 벡터는 원본 `WzjsParser` 처럼 가운데를 짝수 쪽으로 반올림한 정수(검색·XML 과 같다).
    let pos = get("Character/00002000.img/pos").unwrap();
    assert_eq!(pos["node"]["value"], json!({ "x": 4, "y": -2 }));
    let found = call(
        &engine,
        "node.search",
        json!({ "root": root, "path": "Character", "name": "pos" }),
    )
    .unwrap();
    assert_eq!(
        found["hits"][0]["value"],
        json!({ "x": 4, "y": -2 }),
        "{found}"
    );
    // 검색도 경로로 닿는 첫 `info` 만 본다(가려진 문자열 `dup` 과 그 자식 `x` 는 나오지 않는다).
    for (name, value) in [("info", Some("dup")), ("x", None)] {
        let mut input = json!({ "root": root, "path": "Character", "name": name });
        if let Some(value) = value {
            input["value_contains"] = json!(value);
        }
        let hidden = call(&engine, "node.search", input).unwrap();
        assert_eq!(hidden["hits"], json!([]), "{name}: {hidden}");
    }
    // 질의도 같은 이름이면 첫 것(정수 7)으로 본다.
    let query = call(
        &engine,
        "node.query",
        json!({ "root": root, "path": "Character", "name": "00002000", "props": ["info=7"] }),
    )
    .unwrap();
    assert_eq!(query["results"].as_array().unwrap().len(), 1, "{query}");
    // 검색은 상한에 닿으면 남은 WZJS 이미지(여기서는 `Sound/Bgm00.img`)를 읽지 않는다.
    let two = tempfile::tempdir().unwrap();
    write_sample(
        two.path(),
        &SampleSpec {
            sound_json: true,
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let capped = call(
        &engine,
        "node.search",
        json!({ "root": two.path(), "name": "zzz", "max_images": 1 }),
    )
    .unwrap();
    assert_eq!(
        (
            capped["images_scanned"].as_u64(),
            capped["truncated"].as_bool()
        ),
        (Some(1), Some(true)),
        "{capped}"
    );
    let info = get("Character/00002000.img/info").unwrap();
    assert_eq!(
        (
            &info["node"]["value_type"],
            &info["node"]["value"],
            &info["node"]["child_count"]
        ),
        (&json!("Int"), &json!(7), &json!(0))
    );

    // 깊이 끝의 이미지는 열지 않고(자식 수 없음), 한 단계 더 펼치면 안이 보인다.
    let shallow = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "Character", "depth": 1 }),
    )
    .unwrap();
    let img = &shallow["node"]["children"][1];
    assert_eq!(img["name"], "00002000.img", "{shallow}");
    assert!(img.get("child_count").is_none(), "{shallow}");
    assert!(img.get("children").is_none(), "{shallow}");
    let deeper = call(
        &engine,
        "node.get",
        json!({ "root": root, "path": "Character", "depth": 2 }),
    )
    .unwrap();
    assert_eq!(
        deeper["node"]["children"][1]["children"][0]["name"], "stand",
        "{deeper}"
    );

    // 이미지·묶음 마디의 PNG 는 깊이 우선 첫 캔버스(시트 전체가 아니다).
    for path in ["Character/00002000.img", "Character/00002000.img/stand"] {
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
}

#[test]
fn search_query_and_exports_read_unity_data() {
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

    let search = call(
        &engine,
        "node.search",
        json!({ "root": root, "name": "stand" }),
    )
    .unwrap();
    assert_eq!(
        search["hits"][0]["path"], "Character/00002000.img/stand",
        "{search}"
    );
    assert_eq!(search["images_scanned"], 1, "{search}");
    let by_value = call(
        &engine,
        "node.search",
        json!({ "root": root, "path": "Character", "name": "info", "value_contains": "7" }),
    )
    .unwrap();
    assert_eq!(by_value["hits"][0]["value"], 7, "{by_value}");
    // 프리팹 마디도 이름으로 찾는다.
    let mark = call(
        &engine,
        "node.search",
        json!({ "root": root, "path": "_Prefab", "name": "mark" }),
    )
    .unwrap();
    assert_eq!(
        mark["hits"][0]["path"], "_Prefab/UI/UIMiniMap.prefab/UIMiniMap/_Components/1/mark",
        "{mark}"
    );

    let query = call(
        &engine,
        "node.query",
        json!({ "root": root, "path": "Character", "name": "00002000", "props": ["info=7"] }),
    )
    .unwrap();
    assert_eq!(query["results"].as_array().unwrap().len(), 1, "{query}");

    let xml = call(
        &engine,
        "node.export_xml",
        json!({ "root": root, "path": "Character/00002000.img" }),
    )
    .unwrap();
    let text = xml["xml"]["location"]["text"]
        .as_str()
        .or_else(|| xml["xml"]["location"]["base64"].as_str())
        .unwrap()
        .to_owned();
    assert!(xml["bytes"].as_u64().unwrap() > 0, "{xml}");
    let _ = text;
    let png = call(
        &engine,
        "node.export_xml",
        json!({ "root": root, "path": "Character/00002000.img", "include_png": true }),
    )
    .unwrap_err();
    assert_eq!(png.code, ErrorCode::UnsupportedFormat);

    let sound = call(
        &engine,
        "sound.export",
        json!({ "root": root, "path": "Sound/Bgm00.img/GoPicnic" }),
    )
    .unwrap();
    assert_eq!(
        (sound["codec"].as_str(), sound["extension"].as_str()),
        (Some("ogg"), Some("ogg"))
    );
    assert_eq!(sound["sound"]["mime"], "audio/ogg");
}

#[test]
fn cancelled_requests_stop_before_indexing_and_are_not_cached() {
    let (_dir, root) = sample();
    let engine = Engine::default();
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(true)),
        ArtifactPolicy::new(std::env::temp_dir().join("wz-app-unity-ops")),
    );
    let err = Registry::builtin()
        .dispatch(
            &engine,
            "node.list",
            json!({ "root": root, "path": "" }),
            &cx,
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    // 같은 엔진으로 다시 부르면 처음부터 연다.
    let out = call(&engine, "node.list", json!({ "root": root, "path": "" })).unwrap();
    assert_eq!(out["total"], 3, "{out}");
}

#[test]
fn very_deep_unity_paths_are_not_found_without_recursing() {
    let (_dir, root) = sample();
    let engine = Engine::default();
    // 마디마다 재귀하던 풀이는 이런 요청에서 스택을 다 썼다. 들어가기 전에 막는다.
    let path = format!("Character/{}", "a/".repeat(100_000));
    for op in ["node.get", "node.list"] {
        let err = call(&engine, op, json!({ "root": root, "path": path })).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound, "{op}");
    }
}

#[test]
fn easy_compare_writes_an_html_report_for_classic_folders() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    write_sample(old.path(), &SampleSpec::default()).unwrap();
    write_sample(
        new.path(),
        &SampleSpec {
            info: 8,
            corner: [9, 9, 9, 255],
            prefab: true,
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let engine = Engine::default();
    let out = call(
        &engine,
        "unity.easy_compare",
        json!({ "old": old.path(), "new": new.path() }),
    )
    .unwrap();
    let pages: Vec<(String, u64, u64, u64)> = out["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["kind"].as_str().unwrap().to_owned(),
                p["changed"].as_u64().unwrap(),
                p["added"].as_u64().unwrap(),
                p["removed"].as_u64().unwrap(),
            )
        })
        .collect();
    // `info` 7 → 8 로 캐릭터 이미지 하나가 바뀌고, 새 쪽에만 있는 프리팹 폴더·프리팹이 더해진다
    // (WZ 처럼 더해진 폴더와 그 안 이미지를 함께 센다).
    assert_eq!(
        pages,
        [
            ("Character".to_owned(), 1, 0, 0),
            ("Etc".to_owned(), 0, 0, 0),
            ("Sound".to_owned(), 0, 0, 0),
            ("_Prefab".to_owned(), 0, 2, 0),
        ],
        "{out}"
    );
    let names: Vec<&str> = out["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names[..3], ["index.html", "style.css", "Character.html"]);
    // 같은 보고서를 폴더에 써서 페이지 내용을 본다.
    let report = tempfile::tempdir().unwrap();
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir().join("wz-app-unity-ops")),
    );
    wz_app::ops::unity_easy_compare(
        &engine,
        old.path(),
        new.path(),
        report.path(),
        &wz_diff::FixedClock("2026-01-01 00:00:00".into()),
        &wz_app::ops::UnityEasyOptions::default(),
        &cx,
    )
    .unwrap();
    let html = std::fs::read_to_string(report.path().join("Character.html")).unwrap();
    assert!(html.contains("00002000.img"), "{html}");
    assert!(html.contains("info"), "{html}");
    // 같은 폴더에 다시 쓰면 새 쪽은 `Character_1.html` 이고, 새 인덱스는 그 쪽을 가리킨다.
    wz_app::ops::unity_easy_compare(
        &engine,
        old.path(),
        new.path(),
        report.path(),
        &wz_diff::FixedClock("2026-01-01 00:00:00".into()),
        &wz_app::ops::UnityEasyOptions::default(),
        &cx,
    )
    .unwrap();
    let index = std::fs::read_to_string(report.path().join("index.html")).unwrap();
    assert!(index.contains("href=\"Character_1.html#m_0\""), "{index}");
    assert!(!index.contains("href=\"Character.html"), "{index}");

    // 그림만 바뀌면 기본(지역판 목록)으로는 같고, 픽셀 비교에서만 바뀐 이미지로 나온다.
    let repainted = tempfile::tempdir().unwrap();
    write_sample(
        repainted.path(),
        &SampleSpec {
            corner: [9, 9, 9, 255],
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let changed = |pixels: bool| {
        call(
            &engine,
            "unity.easy_compare",
            json!({ "old": old.path(), "new": repainted.path(), "pixels": pixels }),
        )
        .unwrap()["pages"][0]["changed"]
            .as_u64()
    };
    assert_eq!((changed(false), changed(true)), (Some(0), Some(1)));
}

/// 두 표본을 `unity.easy_compare` 로 비교해 분류별 (바뀜, 더함, 뺌).
fn easy_pages(
    old: &wz_unity::sample::SampleSpec,
    new: &wz_unity::sample::SampleSpec,
    pixels: bool,
) -> Vec<(String, u64, u64, u64)> {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    wz_unity::sample::write_sample(a.path(), old).unwrap();
    wz_unity::sample::write_sample(b.path(), new).unwrap();
    let out = call(
        &Engine::default(),
        "unity.easy_compare",
        json!({ "old": a.path(), "new": b.path(), "pixels": pixels }),
    )
    .unwrap();
    out["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["kind"].as_str().unwrap().to_owned(),
                p["changed"].as_u64().unwrap(),
                p["added"].as_u64().unwrap(),
                p["removed"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn page_changed(pages: &[(String, u64, u64, u64)], kind: &str) -> u64 {
    pages.iter().find(|p| p.0 == kind).map_or(0, |p| p.1)
}

#[test]
fn easy_compare_matches_unity_compare_on_regions_sounds_and_duplicates() {
    use wz_unity::sample::SampleSpec;
    let base = SampleSpec::default();
    // 픽셀 비교에서도 지역판 목록과 모든 지역판을 본다.
    let with_jp = SampleSpec {
        extra_region: Some("JP"),
        ..SampleSpec::default()
    };
    for pixels in [false, true] {
        let pages = easy_pages(&base, &with_jp, pixels);
        assert_eq!(page_changed(&pages, "Character"), 1, "{pixels} {pages:?}");
    }
    // WZJS 와 같은 열쇠의 소리 묶음도 비교한다.
    let json = |clip_length| SampleSpec {
        sound_json: true,
        clip_length,
        ..SampleSpec::default()
    };
    let pages = easy_pages(&json(1.5), &json(2.5), false);
    assert_eq!(page_changed(&pages, "Sound"), 1, "{pages:?}");
    // 길이는 밀리초로 반올림하기 전 값으로 비교한다.
    let bare = |clip_length| SampleSpec {
        clip_length,
        ..SampleSpec::default()
    };
    let pages = easy_pages(&bare(1.5), &bare(1.5001), false);
    assert_eq!(page_changed(&pages, "Sound"), 1, "{pages:?}");
    let pages = easy_pages(&bare(1.5), &bare(1.5), false);
    assert_eq!(page_changed(&pages, "Sound"), 0, "{pages:?}");
    // 가려진 같은 이름 형제는 가상 경로처럼 보이지 않으니 바뀜으로 세지 않는다.
    let dup = SampleSpec {
        duplicate_info: true,
        ..SampleSpec::default()
    };
    let pages = easy_pages(&base, &dup, false);
    assert_eq!(page_changed(&pages, "Character"), 0, "{pages:?}");
    // UTF-8 이 아닌 TextAsset 은 바이트로 비교한다(둘 다 잃는 글자 하나로 보여도).
    let data = |data_text| SampleSpec {
        data_text,
        ..SampleSpec::default()
    };
    let pages = easy_pages(&data(b"\xff"), &data(b"\xfe"), false);
    assert_eq!(page_changed(&pages, "Etc"), 1, "{pages:?}");
    // 프리팹 Sprite 의 잘린 지역 밖 픽셀도 그 아래 Texture2D 마디로 본다.
    let prefab = |far_corner| SampleSpec {
        prefab: true,
        far_corner,
        ..SampleSpec::default()
    };
    let pages = easy_pages(&prefab([255, 255, 255, 255]), &prefab([9, 9, 9, 255]), true);
    assert_eq!(page_changed(&pages, "_Prefab"), 1, "{pages:?}");
}

/// 미니맵 한 장 분량을 담은 Classic World 폴더(#173). `icon` 은 프리팹 스프라이트 이름.
fn minimap_sample(icon: &'static str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    wz_unity::sample::write_sample(
        dir.path(),
        &wz_unity::sample::SampleSpec {
            prefab: true,
            prefab_icon: icon,
            minimap: true,
            ..wz_unity::sample::SampleSpec::default()
        },
    )
    .unwrap();
    let root = dir.path().display().to_string();
    (dir, root)
}

#[test]
fn minimap_renders_from_classic_folder_with_prefab_icons() {
    let engine = Engine::default();
    let (_dir, root) = minimap_sample("portal");
    let out = call(
        &engine,
        "map.minimap",
        json!({ "root": root, "path": "Map/Map/Map0/000000000.img" }),
    )
    .unwrap();
    // 캔버스·프레임은 WZJS 스프라이트시트에서, 포털 아이콘은 `Map/MapHelper.img` 가 없어
    // `UIMiniMap` 프리팹에서 읽는다.
    assert_eq!(out["canvas"], json!([1, 2]), "{out}");
    assert_eq!(out["icons"], 1, "{out}");
    assert_eq!(out["missing_icons"], 0, "{out}");

    // 프리팹에 그 열쇠의 스프라이트가 없으면 아이콘은 빠진 것으로 센다.
    let (_dir, root) = minimap_sample("mark");
    let out = call(
        &engine,
        "map.minimap",
        json!({ "root": root, "path": "Map/Map/Map0/000000000.img" }),
    )
    .unwrap();
    assert_eq!(
        (out["icons"].as_u64(), out["missing_icons"].as_u64()),
        (Some(0), Some(1))
    );
}

#[test]
fn map_render_reads_classic_folder_images() {
    let engine = Engine::default();
    let (_dir, root) = minimap_sample("portal");
    let out = call(
        &engine,
        "map.render",
        json!({ "root": root, "path": "Map/Map/Map0/000000000.img" }),
    )
    .unwrap();
    // 오브젝트 `acc/a/b/c/0` 은 `Map/Obj/acc.img` WZJS 와 그 스프라이트시트(1x2)에서 읽는다.
    assert_eq!(out["counts"]["objects"], 1, "{out}");
    assert_eq!(out["counts"]["missing"], 0, "{out}");
    assert_eq!(
        (out["width"].as_u64(), out["height"].as_u64()),
        (Some(1), Some(2))
    );
}

#[test]
fn image_models_see_unity_canvas_sizes() {
    let (_dir, root) = minimap_sample("mark");
    let engine = Engine::default();
    let out = call(
        &engine,
        "mob.model",
        json!({ "root": root, "path": "Mob/0100100.img" }),
    )
    .unwrap();
    let frame = &out["model"]["default"];
    // 1×1 `stand/0` 은 원본처럼 건너뛰고 `move/0` 의 실제 크기를 본다.
    assert_eq!(frame["has_png"], true, "{out:#}");
    assert_eq!((&frame["width"], &frame["height"]), (&json!(1), &json!(2)));
    // `info/link` 가 가리키는 몬스터의 액션도 같은 Classic World 폴더에서 찾는다.
    let out = call(
        &engine,
        "mob.model",
        json!({ "root": root, "path": "Mob/0100101.img" }),
    )
    .unwrap();
    let frame = &out["model"]["default"];
    assert_eq!(out["model"]["link"], 100_100, "{out:#}");
    assert_eq!(
        (&frame["width"], &frame["height"]),
        (&json!(1), &json!(2)),
        "{out:#}"
    );
    // 스프라이트가 없는 `stand/0` 은 그림 없는 마디로 보고 `move/0` 으로 넘어간다.
    let out = call(
        &engine,
        "mob.model",
        json!({ "root": root, "path": "Mob/0100102.img" }),
    )
    .unwrap();
    let frame = &out["model"]["default"];
    assert_eq!(frame["has_png"], true, "{out:#}");
    assert_eq!(
        (&frame["width"], &frame["height"]),
        (&json!(1), &json!(2)),
        "{out:#}"
    );
    // 맵 모델은 그림을 풀지 않고 정보만 읽는다.
    let out = call(
        &engine,
        "map.model",
        json!({ "root": root, "path": "Map/Map/Map0/000000000.img" }),
    )
    .unwrap();
    assert_eq!(out["path"], "Map/Map/Map0/000000000.img", "{out:#}");
}

/// `unity.easy_compare` 가 원본 `CollectUnityTooltipIDs` 처럼 펼친 이미지에서 툴팁 ID 를 모은다(#174).
#[test]
fn unity_easy_compare_collects_tooltip_ids() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_sample(old.path(), &SampleSpec::default()).unwrap();
    write_sample(
        new.path(),
        &SampleSpec {
            minimap: true,
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let engine = Engine::default();
    let run = |extra: serde_json::Value| {
        let mut input = json!({ "old": old.path(), "new": new.path() });
        for (k, v) in extra.as_object().unwrap() {
            input[k] = v.clone();
        }
        call(&engine, "unity.easy_compare", input).unwrap()
    };
    // 더해진 몬스터·맵 이미지를 펼치면 그 ID 를 모은다.
    let out = run(json!({ "output_added_img": true, "tooltips": ["mob", "map"] }));
    let ids = &out["tooltip_ids"];
    assert_eq!(ids["mob"], json!([100100, 100101, 100102]), "{out}");
    assert_eq!(ids["map"], json!([0]), "{out}");
    assert_eq!(ids["skill"], json!([]), "{out}");
    // 펼치지 않으면 원본처럼 이미지 안 행이 없어 모으지 않는다.
    let out = run(json!({ "tooltips": ["all"] }));
    assert_eq!(out["tooltip_ids"]["mob"], json!([]), "{out}");
    // 주지 않으면 출력에 없다.
    let out = run(json!({ "output_added_img": true }));
    assert!(out.get("tooltip_ids").is_none(), "{out}");
    // 모르는 종류는 입력 오류다.
    let err = call(
        &engine,
        "unity.easy_compare",
        json!({ "old": old.path(), "new": new.path(), "tooltips": ["pet"] }),
    )
    .unwrap_err();
    assert_eq!(err.code, wz_app::ErrorCode::InvalidInput, "{err:?}");
}

/// 원본 `WzjsNodeBuilder` 처럼 TextAsset 이미지는 `.img` 이름이 붙고 JSON 속성 트리로 비교된다.
/// `String/KR/Mob`(이름에 `.img` 가 없음)·`String/KR/Eqp.img` 의 이름만 바꿔도 몬스터·장비 ID 가 모인다.
#[test]
fn unity_easy_compare_reads_string_json_text_assets() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let spec = |texts: &'static [(&'static str, &'static [u8])]| SampleSpec {
        texts,
        ..SampleSpec::default()
    };
    write_sample(
        old.path(),
        &spec(&[
            ("String/KR/Mob", br#"{"100100": {"name": "Snail"}}"#),
            (
                "String/KR/Eqp.img",
                br#"{"Eqp": {"Weapon": {"1302000": {"name": "Sword"}}}}"#,
            ),
        ]),
    )
    .unwrap();
    write_sample(
        new.path(),
        &spec(&[
            ("String/KR/Mob", br#"{"100100": {"name": "Big Snail"}}"#),
            (
                "String/KR/Eqp.img",
                br#"// comment
{"Eqp": {"Weapon": {"1302000": {"name": "Long Sword"}}}}"#,
            ),
        ]),
    )
    .unwrap();
    let engine = Engine::default();
    let out = call(
        &engine,
        "unity.easy_compare",
        json!({ "old": old.path(), "new": new.path(), "tooltips": ["mob", "gear"] }),
    )
    .unwrap();
    let ids = &out["tooltip_ids"];
    assert_eq!(ids["mob"], json!([100100]), "{out}");
    assert_eq!(ids["gear"], json!([1302000]), "{out}");
    // HTML 행도 원본처럼 `Mob.img` 아래 JSON 속성이다.
    let report = tempfile::tempdir().unwrap();
    let cx = OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir().join("wz-app-unity-ops")),
    );
    wz_app::ops::unity_easy_compare(
        &engine,
        old.path(),
        new.path(),
        report.path(),
        &wz_diff::FixedClock("2026-01-01 00:00:00".into()),
        &wz_app::ops::UnityEasyOptions::default(),
        &cx,
    )
    .unwrap();
    let html = std::fs::read_to_string(report.path().join("String.html")).unwrap();
    assert!(html.contains(r"Mob.img\100100\name"), "{html}");
    assert!(html.contains(r"Eqp.img\Eqp\Weapon\1302000\name"), "{html}");
}

/// 한 객체에 같은 키가 둘이면 JSON 으로 읽지 않고 본문으로 비교해, 뒤쪽 값만 바뀌어도 바뀐
/// 이미지로 나온다(비교 트리는 같은 이름의 첫 마디만 보므로 JSON 으로 읽으면 숨는다).
#[test]
fn unity_easy_compare_keeps_changes_behind_duplicate_json_keys() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for (dir, body) in [
        (&old, br#"{"100100": {"name": "A", "name": "B"}}"#),
        (&new, br#"{"100100": {"name": "A", "name": "C"}}"#),
    ] {
        let texts: &'static [(&'static str, &'static [u8])] =
            Box::leak(Box::new([("String/KR/Mob", &body[..])]));
        write_sample(
            dir.path(),
            &SampleSpec {
                texts,
                ..SampleSpec::default()
            },
        )
        .unwrap();
    }
    let out = call(
        &Engine::default(),
        "unity.easy_compare",
        json!({ "old": old.path(), "new": new.path() }),
    )
    .unwrap();
    let string = out["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == "String")
        .unwrap();
    assert_eq!(string["changed"], 1, "{out}");
}

/// `String/KR/Mob` 과 `String/KR/Mob.img` 는 둘 다 `Mob.img` 로 보이지만, 같은 이름 형제를 차례로
/// 짝지어 뒤 항목만 바뀌어도 찾는다(원본은 이름순 두 목록을 나란히 걷는다).
#[test]
fn unity_easy_compare_finds_changes_in_both_catalog_keys_named_alike() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for (dir, second) in [
        (&old, &br#"{"100100": {"name": "B"}}"#[..]),
        (&new, &br#"{"100100": {"name": "C"}}"#[..]),
    ] {
        let texts: &'static [(&'static str, &'static [u8])] = Box::leak(Box::new([
            ("String/KR/Mob", &br#"{"100101": {"name": "A"}}"#[..]),
            ("String/KR/Mob.img", second),
        ]));
        write_sample(
            dir.path(),
            &SampleSpec {
                texts,
                ..SampleSpec::default()
            },
        )
        .unwrap();
    }
    let out = call(
        &Engine::default(),
        "unity.easy_compare",
        json!({ "old": old.path(), "new": new.path(), "tooltips": ["mob"] }),
    )
    .unwrap();
    let string = out["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == "String")
        .unwrap();
    assert_eq!(string["changed"], 1, "{out}");
    assert_eq!(out["tooltip_ids"]["mob"], json!([100100]), "{out}");
}

/// 옛 쪽의 `Mob`·`Mob.img` 중 `Mob` 만 빠졌으면 `Mob` 하나만 제거다. 표시 이름이 같아도 새 `Mob.img` 를
/// 옛 `Mob` 과 짝지어 변경으로 적으면 안 된다(#205 리뷰, 짝짓기는 카탈로그 열쇠로).
#[test]
fn unity_easy_compare_pairs_by_catalog_key_when_one_alike_key_goes() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let old_texts: &'static [(&'static str, &'static [u8])] = &[
        ("String/KR/Mob", br#"{"100101": {"name": "A"}}"#),
        ("String/KR/Mob.img", br#"{"100100": {"name": "B"}}"#),
    ];
    let new_texts: &'static [(&'static str, &'static [u8])] =
        &[("String/KR/Mob.img", br#"{"100100": {"name": "B"}}"#)];
    for (dir, texts) in [(&old, old_texts), (&new, new_texts)] {
        write_sample(
            dir.path(),
            &SampleSpec {
                texts,
                ..SampleSpec::default()
            },
        )
        .unwrap();
    }
    let out = call(
        &Engine::default(),
        "unity.easy_compare",
        json!({ "old": old.path(), "new": new.path() }),
    )
    .unwrap();
    let string = out["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == "String")
        .unwrap();
    assert_eq!(string["changed"], 0, "{out}");
    assert_eq!(string["removed"], 1, "{out}");
    assert_eq!(string["added"], 0, "{out}");
}
