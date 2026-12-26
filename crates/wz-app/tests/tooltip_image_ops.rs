//! `tooltip.image`(#108)을 합성 데이터 루트로 확인한다.
//!
//! 게임 폰트는 저장소에 없다(ADR-0004). 그리는 시험은 운영체제 기본 폰트를 `Etc/Etc_001.wz` 의
//! `Font.img/NotoSansMP-Medium` 에 담아 쓰고, 찾지 못하면 건너뛴다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx() -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(std::env::temp_dir()),
    )
}

fn call(input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(&Engine::default(), "tooltip.image", input, &cx())
}

/// `mob.tooltip` 등 문자열 연산 시험과 같은 데이터 루트. `font` 가 있으면 `Etc/Etc_001.wz` 도.
fn data_root(dir: &Path, font: Option<&[u8]>) -> PathBuf {
    let data = dir.join("World");
    let mut packs = vec![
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
        (
            "Character/Weapon/Weapon_000.wz",
            corpus_builder::models_pkg1(),
        ),
    ];
    if let Some(font) = font {
        packs.push(("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(font)));
    }
    for (rel, bytes) in packs {
        let path = data.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    data
}

/// 운영체제 기본 TrueType 폰트(Linux DejaVu, macOS·Windows Arial).
fn system_font() -> Option<Vec<u8>> {
    [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok())
}

#[test]
fn tooltip_image_draws_each_kind_with_the_text_ops_strings() {
    // 운영체제 기본 폰트가 없으면 건너뛴다.
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), Some(&font));
    let engine = Engine::default();
    for (kind, path, text_op) in [
        ("mob", "Mob/8800000.img", Some("mob.tooltip")),
        ("map", "Map/Map/Map1/100000000.img", Some("map.tooltip")),
        (
            "skill",
            "Skill/100.img/skill/1001003",
            Some("skill.tooltip"),
        ),
        ("quest", "Quest/QuestData/1000.img", Some("quest.tooltip")),
        ("gear", "Character/Weapon/01302000.img", None),
    ] {
        let out = call(json!({ "root": root, "kind": kind, "paths": [path] })).unwrap();
        let item = &out["items"][0];
        assert_eq!(item["path"], path);
        assert!(item.get("error").is_none(), "{kind}: {item}");
        assert_eq!(item["png"]["mime"], "image/png");
        assert!(item["width"].as_u64().unwrap() >= 160, "{kind}");
        assert!(item["height"].as_u64().unwrap() >= 60, "{kind}");
        let title = item["title"].as_str().unwrap();
        // 문자열 연산과 같은 이름을 쓴다.
        if let Some(op) = text_op {
            let text = Registry::builtin()
                .dispatch(&engine, op, json!({ "root": root, "path": path }), &cx())
                .unwrap();
            let name = text["tooltip"]
                .get("name")
                .or_else(|| text["tooltip"].get("map_name"))
                .and_then(Value::as_str)
                .unwrap();
            assert!(title.contains(name), "{kind}: {title} / {name}");
            // 스킬은 설명도 그리고, 이름을 줄에 다시 넣지 않는다.
            if kind == "skill" {
                let desc = text["tooltip"]["desc"].as_str().unwrap();
                let lines: Vec<&str> = item["lines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                assert!(lines.contains(&desc), "{lines:?}");
                assert_ne!(lines.first(), Some(&name), "{lines:?}");
            }
        }
    }
}

#[test]
fn tooltip_image_reports_failures_per_path_and_limits_the_list() {
    // 운영체제 기본 폰트가 없으면 건너뛴다.
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), Some(&font));
    let out = call(json!({
        "root": root,
        "kind": "skill",
        "paths": ["Skill/100.img/skill/1001003", "Skill/100.img/skill/9999999", "Skill/100.img"],
    }))
    .unwrap();
    let items = out["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert!(items[0].get("png").is_some());
    assert_eq!(items[1]["error"]["code"], "not_found");
    assert_eq!(items[2]["error"]["code"], "invalid_input");
    assert!(items[2].get("png").is_none());

    for paths in [json!([]), json!(vec!["Skill/100.img/skill/1001003"; 51])] {
        let err = call(json!({ "root": root, "kind": "skill", "paths": paths })).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }
}

#[test]
fn tooltip_image_without_game_font_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), None);
    let err =
        call(json!({ "root": root, "kind": "mob", "paths": ["Mob/8800000.img"] })).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    assert!(err.message.contains("Font.img"), "{}", err.message);
}

#[test]
fn tooltip_image_follows_uol_icons() {
    // 운영체제 기본 폰트가 없으면 건너뛴다.
    let Some(font) = system_font() else {
        return;
    };
    let draw = |valid: bool| {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("World");
        for (rel, bytes) in [
            ("String/String_000.wz", corpus_builder::world_strings_pkg1()),
            ("Skill/Skill_000.wz", corpus_builder::icon_uol_pkg1(valid)),
            (
                "Character/Weapon/Weapon_000.wz",
                corpus_builder::icon_uol_pkg1(valid),
            ),
            ("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(&font)),
        ] {
            let path = data.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        [
            ("skill", "Skill/100.img/skill/1001003"),
            ("gear", "Character/Weapon/01302000.img"),
        ]
        .map(|(kind, path)| {
            let out = call(json!({ "root": data, "kind": kind, "paths": [path] })).unwrap();
            let item = out["items"][0].clone();
            assert!(item.get("error").is_none(), "{kind}: {item}");
            item["png"].clone()
        })
    };
    let with_icon = draw(true);
    let without = draw(false);
    // UOL 을 따라간 아이콘이 그려져, 같은 툴팁이라도 그림이 다르다.
    assert_ne!(with_icon[0], without[0], "skill");
    assert_ne!(with_icon[1], without[1], "gear");
}

/// 팩 하나에 넣을 `(이미지 이름, 바이트)`.
type Images<'a> = Vec<(&'a str, &'a [u8])>;

/// 구형 `Quest/QuestInfo.img/<ID>` 퀘스트도 보상은 같은 데이터 루트의 `Quest/Act.img/<ID>/1` 에서
/// 찾아 적는다(#204 리뷰). 보상 줄(경험치·메소)이 붙고 그림이 더 높다(#209 리뷰).
#[test]
fn old_quest_info_draws_act_rewards() {
    use corpus_builder::{pkg1_with_images, WzBuilder};
    let Some(font) = system_font() else {
        return;
    };
    let info = {
        let mut b = WzBuilder::new();
        let root = b.root_property_begin();
        let quest = b.property_begin("1000");
        b.value_string("name", "Roger's Apple");
        b.property_end(quest, 1);
        b.root_property_end(root, 1);
        b.into_vec()
    };
    let act = {
        let mut b = WzBuilder::new();
        let root = b.root_property_begin();
        let quest = b.property_begin("1000");
        let end = b.property_begin("1");
        b.value_int("exp", 100);
        b.value_int("money", 50);
        b.property_end(end, 2);
        b.property_end(quest, 1);
        b.root_property_end(root, 1);
        b.into_vec()
    };
    let dir = tempfile::tempdir().unwrap();
    // `Quest/Quest_000.wz`(폴더 배치), 루트의 `Quest.wz`, 그리고 `Act.img` 만 따로 `Quest/Act.wz` 에
    // 든 배치(`Workspace` 는 `Quest/Act/` 폴더로 열어 데이터 루트 검색으로 찾는다, #209 리뷰).
    let layouts: [(&str, &str, &str); 3] = [
        ("folder", "Quest/Quest_000.wz", "Quest/Quest_000.wz"),
        ("root", "Quest.wz", "Quest.wz"),
        ("split", "Quest/Quest_000.wz", "Quest/Act.wz"),
    ];
    let draw = |with_act: bool, (tag, info_pack, act_pack): (&str, &str, &str)| {
        let data = dir.path().join(format!(
            "{}-{tag}",
            if with_act { "with" } else { "without" }
        ));
        let mut packs: Vec<(&str, Images<'_>)> = vec![(info_pack, vec![("QuestInfo.img", &info)])];
        if with_act {
            if act_pack == info_pack {
                packs[0].1.push(("Act.img", &act));
            } else {
                packs.push((act_pack, vec![("Act.img", &act)]));
            }
        }
        let mut files: Vec<(&str, Vec<u8>)> = packs
            .iter()
            .map(|(rel, images)| (*rel, pkg1_with_images(images)))
            .collect();
        files.push(("String/String_000.wz", corpus_builder::world_strings_pkg1()));
        files.push(("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(&font)));
        for (rel, bytes) in files {
            let path = data.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let out =
            call(json!({ "root": data, "kind": "quest", "paths": ["Quest/QuestInfo.img/1000"] }))
                .unwrap();
        let item = out["items"][0].clone();
        assert!(item.get("error").is_none(), "{item}");
        item
    };
    for layout in layouts {
        let (with, without) = (draw(true, layout), draw(false, layout));
        assert_eq!(
            with["lines"],
            json!(["경험치 100", "메소 50"]),
            "{layout:?}"
        );
        assert!(without.get("lines").is_none(), "{layout:?}: {without}");
        assert!(
            with["height"].as_u64().unwrap() > without["height"].as_u64().unwrap(),
            "{layout:?}"
        );
    }
}

/// 특수 스킬 반지(#226): `tooltip.image` 장비 경로가 반지 종류 → 능력치 → 그룹 중복 경고 →
/// 종류별 중복 경고 순으로 그린다. 둘 다 있으면 액티브, 반지가 아니면 줄이 늘지 않는다.
#[test]
fn tooltip_image_draws_special_skill_ring_lines_in_order() {
    let Some(font) = system_font() else {
        return;
    };
    let ring = |flags: &[(&str, i32)]| {
        let mut b = corpus_builder::WzBuilder::new();
        let root = b.root_property_begin();
        let info = b.property_begin("info");
        b.value_int("incSTR", 5);
        for (name, value) in flags {
            b.value_int(name, *value);
        }
        b.property_end(info, 1 + flags.len());
        b.root_property_end(root, 1);
        b.into_vec()
    };
    let passive = ring(&[("passiveSkillRing", 1)]);
    let both = ring(&[("passiveSkillRing", 1), ("activeSkillRing", 1)]);
    let plain = ring(&[]);
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), Some(&font));
    let pack = root.join("Character/Ring/Ring_000.wz");
    std::fs::create_dir_all(pack.parent().unwrap()).unwrap();
    std::fs::write(
        &pack,
        corpus_builder::pkg1_with_images(&[
            ("01113000.img", &passive),
            ("01113001.img", &both),
            ("01113002.img", &plain),
        ]),
    )
    .unwrap();

    let lines = |id: &str| -> Vec<String> {
        let path = format!("Character/Ring/{id}.img");
        let out = call(json!({ "root": root, "kind": "gear", "paths": [path] })).unwrap();
        let item = &out["items"][0];
        assert!(item.get("error").is_none(), "{id}: {item}");
        item["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| line.as_str().unwrap().to_string())
            .collect()
    };
    let stat = lines("01113002");
    assert_eq!(stat.len(), 1, "{stat:?}");
    assert!(stat[0].contains("STR"), "{stat:?}");
    let ring_lines = |kind: &str| {
        vec![
            format!("반지 종류 : {kind} 특수 스킬 반지"),
            stat[0].clone(),
            "아이템 그룹 내 중복 장착 불가 (특수 스킬 반지)".to_string(),
            format!("{kind} 특수 스킬 반지 중복 장착 불가"),
        ]
    };
    assert_eq!(lines("01113000"), ring_lines("패시브"));
    assert_eq!(lines("01113001"), ring_lines("액티브"));
}
