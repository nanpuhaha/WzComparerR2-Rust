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

/// 몬스터·맵 툴팁용 데이터 루트: `Mob`·`Npc`·`Map`(models_pkg1), `String`(world_strings_pkg1),
/// 예전 배치의 `Etc.wz`(MobLocation.img). 캐릭터 모델용 `Skill` 폴더는 일부러 두지 않는다(툴팁에는
/// 필요 없다). 나뉜 `Etc/Etc_000.wz` 배치는 CLI·MCP 골든 테스트가 쓴다.
fn world_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    let write = |rel: &[&str], bytes: Vec<u8>| {
        let mut path = data.clone();
        for part in rel {
            path.push(part);
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    write(&["Mob", "Mob_000.wz"], corpus_builder::models_pkg1());
    write(&["Npc", "Npc_000.wz"], corpus_builder::models_pkg1());
    write(
        &["Map", "Map", "Map1", "Map1_000.wz"],
        corpus_builder::models_pkg1(),
    );
    write(
        &["String", "String_000.wz"],
        corpus_builder::world_strings_pkg1(),
    );
    write(&["Etc.wz"], corpus_builder::mob_location_pkg1());
    data
}

fn world_linker(root: &Path) -> wz_db::StringLinker {
    let strings = wz_core::WzArchive::open(root.join("String").join("String_000.wz")).unwrap();
    let (arena, sroot) = wz_db::Arena::from_archive(&strings);
    let mut linker = wz_db::StringLinker::new();
    assert!(linker.load_string_wz(&arena, sroot));
    linker
}

fn named_image(wz: &Path, name: &str) -> wz_core::image::Node {
    let archive = wz_core::WzArchive::open(wz).unwrap();
    let mut image = archive
        .parse_image_at(archive.find_entry_offset(name).unwrap())
        .unwrap();
    image.name = name.into();
    image
}

#[test]
fn mob_tooltip_reads_names_and_locations() {
    let dir = tempfile::tempdir().unwrap();
    let root = world_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "mob.tooltip",
        json!({ "root": root, "path": "Mob/8800000.img" }),
    )
    .unwrap();
    assert_eq!(out["path"], "Mob/8800000.img");
    let tooltip = &out["tooltip"];
    assert_eq!(tooltip["id"], 8_800_000);
    assert_eq!(tooltip["name"], "Zakum");
    let locations = tooltip["locations"].as_array().unwrap();
    assert_eq!(locations.len(), 2, "{tooltip}");
    assert!(
        locations[0].as_str().unwrap().contains("Henesys"),
        "{tooltip}"
    );

    // 예전 CLI 처럼 직접 만든 결과와 같다.
    let image = named_image(&root.join("Mob").join("Mob_000.wz"), "8800000.img");
    let mob = wz_avatar::Mob::create_from_node(&image, &[], &image, None).unwrap();
    let linker = world_linker(&root);
    let expected = wz_avatar::mob_tooltip(
        &mob,
        &|id| linker.string_mob.get(&id).map(|sr| sr.name.clone()),
        &[
            ("0".into(), Some(100_000_000)),
            ("1".into(), Some(999_999_999)),
        ],
        &|id| linker.string_map.get(&id).map(|sr| sr.name.clone()),
    );
    assert_eq!(tooltip["blocks"], json!(expected.blocks));
    assert_eq!(tooltip["locations"], json!(expected.locations));
    assert_eq!(tooltip["id_text"], json!(expected.id_text));

    // 몬스터가 아닌 이미지(이름이 ID 가 아님)는 invalid_input.
    let err = call(
        &engine,
        "mob.tooltip",
        json!({ "root": root, "path": "Mob/0200.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
}

#[test]
fn map_tooltip_reads_names_life_and_bgm() {
    let dir = tempfile::tempdir().unwrap();
    let root = world_root(dir.path());
    let engine = Engine::default();
    let out = call(
        &engine,
        "map.tooltip",
        json!({ "root": root, "path": "Map/Map/Map1/100000000.img" }),
    )
    .unwrap();
    assert_eq!(out["path"], "Map/Map/Map1/100000000.img");
    let tooltip = &out["tooltip"];
    assert_eq!(tooltip["id"], 100_000_000);
    assert_eq!(tooltip["street"], "Victoria Road");
    assert_eq!(tooltip["map_name"], "Henesys");
    assert_eq!(tooltip["desc"], "A peaceful town.");
    assert_eq!(tooltip["bgm_text"], "Bgm00/GoPicnic");
    assert_eq!(tooltip["mobs"], json!([[8_800_000, "Zakum"]]));
    assert_eq!(tooltip["npcs"], json!([[1_002_000, "Phil"]]));

    // 맵이 아닌 이미지는 invalid_input.
    let err = call(
        &engine,
        "map.tooltip",
        json!({ "root": root, "path": "Map/Map/Map1/8800000.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
}

#[test]
fn skill_tooltip_matches_skill_tooltip_from_node() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Data");
    std::fs::create_dir_all(root.join("Skill")).unwrap();
    std::fs::create_dir_all(root.join("String")).unwrap();
    std::fs::write(
        root.join("Skill").join("Skill_000.wz"),
        corpus_builder::models_pkg1(),
    )
    .unwrap();
    std::fs::write(
        root.join("String").join("String_000.wz"),
        corpus_builder::world_strings_pkg1(),
    )
    .unwrap();
    let engine = Engine::default();
    let out = call(
        &engine,
        "skill.tooltip",
        json!({ "root": root, "path": "Skill/100.img/skill/1001003" }),
    )
    .unwrap();
    assert_eq!(out["path"], "Skill/100.img/skill/1001003");
    let tooltip = &out["tooltip"];
    assert_eq!(tooltip["name"], "Iron Body");
    assert_eq!(tooltip["max_level"], 20);
    assert_eq!(tooltip["desc"], "Raises your defense for a while.");

    // 예전 CLI 처럼 직접 만든 결과와 같다.
    let image = named_image(&root.join("Skill").join("Skill_000.wz"), "100.img");
    let skills = image
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "skill")
        .unwrap();
    let node = skills
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "1001003")
        .unwrap();
    let expected = wz_db::SkillTooltip::from_node(
        node,
        1_001_003,
        "Iron Body".into(),
        Some("Raises your defense for a while.".into()),
    );
    assert_eq!(tooltip["lines"], json!(expected.lines));
    assert_eq!(tooltip["req_skills"], json!(expected.req_skills));

    // 이름표가 없는 스킬은 `(null)`.
    let out = call(
        &engine,
        "skill.tooltip",
        json!({ "root": root, "path": "Skill/100.img/skill/1001004" }),
    )
    .unwrap();
    assert_eq!(out["tooltip"]["name"], "(null)");
    assert_eq!(out["tooltip"]["max_level"], 10);

    // 스킬 노드가 아닌 경로는 invalid_input. 이름이 숫자여도 `skill` 바로 아래가 아니면 안 된다.
    for path in ["Skill/100.img/skill", "Skill/100000000.img/life/0"] {
        let err = call(
            &engine,
            "skill.tooltip",
            json!({ "root": root, "path": path }),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{path}: {err:?}");
    }
}

#[test]
fn quest_tooltip_reads_info_checks_and_reward() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Data");
    std::fs::create_dir_all(root.join("Quest").join("QuestData")).unwrap();
    let wz = root
        .join("Quest")
        .join("QuestData")
        .join("QuestData_000.wz");
    std::fs::write(&wz, corpus_builder::quests_pkg1()).unwrap();
    let engine = Engine::default();
    let out = call(
        &engine,
        "quest.tooltip",
        json!({ "root": root, "path": "Quest/QuestData/1000.img" }),
    )
    .unwrap();
    assert_eq!(out["path"], "Quest/QuestData/1000.img");
    let tooltip = &out["tooltip"];
    assert_eq!(tooltip["id"], 1000);
    assert_eq!(tooltip["name"], "Roger's Apple");
    assert_eq!(tooltip["lvmin"], 1);
    assert_eq!(tooltip["check1_npc"], 2000);
    assert_eq!(tooltip["act1_reward"]["exp"], 10);
    assert_eq!(tooltip["act1_reward"]["meso"], 50);

    // 예전 CLI 처럼 직접 만든 결과와 같다.
    let image = named_image(&wz, "1000.img");
    let quest = wz_avatar::Quest::create_from_node(&image, &[], &image, None, None).unwrap();
    assert_eq!(tooltip["lines"], json!(quest.summary_lines()));
    assert_eq!(tooltip["check1_items"], json!(quest.check1_items));
    assert!(
        quest.summary_lines().iter().any(|l| l == "경험치 10"),
        "{:?}",
        quest.summary_lines()
    );

    // WZ 파일 하나를 루트로 줘도 된다. 숫자 ID 가 아닌 이미지는 invalid_input.
    let out = call(
        &engine,
        "quest.tooltip",
        json!({ "root": wz, "path": "1000.img" }),
    )
    .unwrap();
    assert_eq!(out["tooltip"]["name"], "Roger's Apple");
    std::fs::write(dir.path().join("Props.wz"), corpus_builder::props_pkg1()).unwrap();
    let err = call(
        &engine,
        "quest.tooltip",
        json!({ "root": dir.path().join("Props.wz"), "path": "canvas.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
}
