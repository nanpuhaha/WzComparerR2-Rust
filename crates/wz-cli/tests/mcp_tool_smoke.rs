//! 도구별 MCP 스모크 골든(#64). 합성 코퍼스를 임시 폴더에 두고 `wz mcp` 를 그 폴더에서 띄워
//! 상대 경로로 도구를 부른다(골든에 임시 경로가 들어가지 않게). `WZ_UPDATE_GOLDEN=1` 이면 다시 만든다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": name, "arguments": arguments } })
}

fn session(dir: &std::path::Path, calls: &[Value]) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wz"))
        // 떠 있는 데몬과 상관없이 프로세스 안에서 답한다(골든이 데몬에 따라 바뀌지 않게).
        .env("WZ_DAEMON", "off")
        .args(["mcp", "--artifact-dir", "artifacts"])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut requests = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "wz-test", "version": "0" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    ];
    requests.extend_from_slice(calls);
    let mut responses = Vec::new();
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let Some(id) = request.get("id") else {
            continue;
        };
        loop {
            let message: Value =
                serde_json::from_str(&lines.next().expect("응답 없이 끝났다").unwrap()).unwrap();
            if message.get("id") == Some(id) {
                // initialize 응답(서버 버전)은 골든에 넣지 않는다.
                if id != 1 {
                    responses.push(message);
                }
                break;
            }
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    Value::Array(responses)
}

#[test]
fn export_tools_match_golden() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Props.wz"), corpus_builder::props_pkg1()).unwrap();
    std::fs::write(dir.path().join("Sound.wz"), corpus_builder::sounds_pkg1()).unwrap();
    let actual = session(
        dir.path(),
        &[
            call(
                2,
                "wz_node_export_xml",
                json!({ "root": "Props.wz", "path": "01000000.img" }),
            ),
            call(
                3,
                "wz_node_export_xml",
                json!({ "root": "Props.wz", "path": "canvas.img", "include_png": true }),
            ),
            call(
                4,
                "wz_sound_export",
                json!({ "root": "Sound.wz", "path": "Bgm.img/pcm" }),
            ),
            call(
                5,
                "wz_sound_export",
                json!({ "root": "Sound.wz", "path": "Bgm.img" }),
            ),
        ],
    );
    check_golden("export", &actual);
}

fn check_golden(name: &str, actual: &Value) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../golden/mcp_tools/{name}.json"));
    let text = serde_json::to_string_pretty(actual).unwrap() + "\n";
    if std::env::var_os("WZ_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{} 이 없다. WZ_UPDATE_GOLDEN=1 로 만든다", path.display()))
        .replace("\r\n", "\n");
    assert_eq!(
        text, expected,
        "MCP 도구 응답이 골든({name})과 다르다. 의도한 변경이면 WZ_UPDATE_GOLDEN=1 로 갱신"
    );
}

#[test]
fn model_tools_match_golden() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Models.wz"), corpus_builder::models_pkg1()).unwrap();
    let actual = session(
        dir.path(),
        &[
            call(
                2,
                "wz_mob_model",
                json!({ "root": "Models.wz", "path": "8800000.img" }),
            ),
            call(
                3,
                "wz_npc_model",
                json!({ "root": "Models.wz", "path": "1002000.img" }),
            ),
            call(
                4,
                "wz_map_model",
                json!({ "root": "Models.wz", "path": "100000000.img" }),
            ),
            call(
                5,
                "wz_skill_model",
                json!({ "root": "Models.wz", "path": "100.img", "id": "1001003" }),
            ),
            call(
                6,
                "wz_map_model",
                json!({ "root": "Models.wz", "path": "8800000.img" }),
            ),
            call(
                7,
                "wz_item_model",
                json!({ "root": "Models.wz", "path": "0200.img", "id": "02000000" }),
            ),
            call(
                8,
                "wz_gear_model",
                json!({ "root": "Models.wz", "path": "01302000.img" }),
            ),
        ],
    );
    check_golden("models", &actual);
}

#[test]
fn tooltip_tools_match_golden() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data");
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
    // 몬스터·맵 툴팁용 두 번째 데이터 루트(#64).
    let world = dir.path().join("World");
    for (rel, bytes) in [
        ("Mob/Mob_000.wz", corpus_builder::models_pkg1()),
        ("Npc/Npc_000.wz", corpus_builder::models_pkg1()),
        ("Map/Map/Map1/Map1_000.wz", corpus_builder::models_pkg1()),
        ("String/String_000.wz", corpus_builder::world_strings_pkg1()),
        ("Etc/Etc_000.wz", corpus_builder::mob_location_pkg1()),
        ("Skill/Skill_000.wz", corpus_builder::models_pkg1()),
        (
            "Quest/QuestData/QuestData_000.wz",
            corpus_builder::quests_pkg1(),
        ),
    ] {
        let path = world.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let actual = session(
        dir.path(),
        &[
            call(
                2,
                "wz_item_tooltip",
                json!({ "root": "Data", "path": "Item/Consume/0200.img/02000000" }),
            ),
            call(
                3,
                "wz_item_tooltip",
                json!({ "root": "Data", "path": "Item/Consume/0200.img" }),
            ),
            call(
                4,
                "wz_mob_tooltip",
                json!({ "root": "World", "path": "Mob/8800000.img" }),
            ),
            call(
                5,
                "wz_map_tooltip",
                json!({ "root": "World", "path": "Map/Map/Map1/100000000.img" }),
            ),
            call(
                6,
                "wz_map_tooltip",
                json!({ "root": "World", "path": "Map/Map/Map1/8800000.img" }),
            ),
            call(
                7,
                "wz_skill_tooltip",
                json!({ "root": "World", "path": "Skill/100.img/skill/1001003" }),
            ),
            call(
                8,
                "wz_quest_tooltip",
                json!({ "root": "World", "path": "Quest/QuestData/1000.img" }),
            ),
        ],
    );
    check_golden("tooltips", &actual);
}

#[test]
fn query_tool_matches_golden() {
    let dir = tempfile::tempdir().unwrap();
    let consume = dir.path().join("Data").join("Item").join("Consume");
    std::fs::create_dir_all(&consume).unwrap();
    std::fs::write(
        consume.join("Consume_000.wz"),
        corpus_builder::models_pkg1(),
    )
    .unwrap();
    let actual = session(
        dir.path(),
        &[
            call(
                2,
                "wz_node_query",
                json!({ "root": "Data", "props": ["info/price>=5"] }),
            ),
            call(
                3,
                "wz_node_query",
                json!({ "root": "Data", "path": "Item/Consume/0200.img", "props": ["info/price>=10"] }),
            ),
            call(
                4,
                "wz_node_query",
                json!({ "root": "Data", "props": ["info/price"] }),
            ),
        ],
    );
    check_golden("query", &actual);
}

#[test]
fn archive_tree_tool_matches_golden() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Props.wz"), corpus_builder::props_pkg1()).unwrap();
    let actual = session(
        dir.path(),
        &[
            call(2, "wz_archive_tree", json!({ "path": "Props.wz" })),
            call(3, "wz_archive_tree", json!({ "path": "." })),
        ],
    );
    check_golden("archive", &actual);
}

/// `archive.easy_compare`(#97). HTML 에 생성 시각이 들어가 성공 응답은 실행마다 다르므로 오류
/// 경로를 고정한다. 성공 경로는 `wz-app` 의 `easy_ops` 가 본다.
#[test]
fn easy_compare_tool_matches_golden() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Item_000.wz"),
        corpus_builder::models_pkg1(),
    )
    .unwrap();
    let actual = session(
        dir.path(),
        &[call(
            2,
            "wz_archive_easy_compare",
            json!({ "old": "Item_000.wz", "new": "missing.wz" }),
        )],
    );
    check_golden("easy_compare", &actual);
}

/// 렌더 도구(#97·#101). 아바타와 맵은 합성 캔버스로 성공 경로까지 고정한다. 게임 폰트는 저장소에 없으므로(ADR-0004) 폰트가 없을 때의 `not_found` 와
/// 아이템이 아닌 경로의 `invalid_input` 을 고정한다. 그리는 경로는 `wz-app` 의 `render_ops` 가
/// 운영체제 폰트로 확인한다.
#[test]
fn render_tools_match_golden() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data");
    std::fs::create_dir_all(data.join("String")).unwrap();
    std::fs::create_dir_all(data.join("Item").join("Consume")).unwrap();
    std::fs::write(
        data.join("String").join("String_000.wz"),
        corpus_builder::item_strings_pkg1(),
    )
    .unwrap();
    std::fs::write(
        data.join("Item").join("Consume").join("Consume_000.wz"),
        corpus_builder::item_tooltip_pkg1(),
    )
    .unwrap();
    let (body, cap) = corpus_builder::avatar_canvas_pkg1();
    for (rel, bytes) in [
        ("Character/_Canvas/_Canvas_000.wz", body),
        ("Character/Cap/_Canvas/_Canvas_000.wz", cap),
    ] {
        let path = data.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let (map, tile, obj, back) = corpus_builder::map_scene_pkg1();
    for (rel, bytes) in [
        ("Map/Map/Map1/Map1_000.wz", map),
        ("Map/Tile/Tile_000.wz", tile),
        ("Map/Obj/Obj_000.wz", obj),
        ("Map/Back/Back_000.wz", back),
    ] {
        let path = data.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let actual = session(
        dir.path(),
        &[
            call(
                2,
                "wz_item_tooltip_image",
                json!({ "root": "Data", "path": "Item/Consume/0200.img/02000000" }),
            ),
            call(
                3,
                "wz_item_tooltip_image",
                json!({ "root": "Data", "path": "Item/Consume/0200.img" }),
            ),
            call(
                4,
                "wz_avatar_render",
                json!({ "root": "Data", "items": [{ "id": 1002000 }] }),
            ),
            call(
                5,
                "wz_avatar_render",
                json!({ "root": "Data", "items": [{ "id": 9999999 }] }),
            ),
            call(
                6,
                "wz_map_render",
                json!({ "root": "Data", "path": "Map/Map/Map1/100000000.img" }),
            ),
            call(
                7,
                "wz_map_render",
                json!({ "root": "Data", "path": "Map/Map/Map1/100000000.img",
                        "rect": { "left": 0, "top": 0, "right": 0, "bottom": 1 } }),
            ),
            // 몬스터 이미지가 없으면 그 경로만 not_found, 빈 목록은 invalid_input.
            call(
                8,
                "wz_tooltip_image",
                json!({ "root": "Data", "kind": "mob", "paths": ["Mob/8800000.img"] }),
            ),
            call(
                9,
                "wz_tooltip_image",
                json!({ "root": "Data", "kind": "mob", "paths": [] }),
            ),
            // 미니맵 캔버스가 없는 맵은 not_found(#114).
            call(
                10,
                "wz_map_minimap",
                json!({ "root": "Data", "path": "Map/Map/Map1/100000000.img" }),
            ),
        ],
    );
    check_golden("render", &actual);
}
