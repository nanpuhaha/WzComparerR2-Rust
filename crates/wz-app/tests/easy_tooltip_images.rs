//! `save_tooltip_images` 를 직접 불러 집계·찾기 규칙을 본다(#174). 보고서 비교는 `easy_ops.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use corpus_builder::{pkg1_with_images, WzBuilder};
use wz_app::ops::{
    save_tooltip_images, AssetLimits, EasyTooltipIds, EasyTooltipImages, TooltipBudget,
    TooltipRoots, TooltipSides,
};
use wz_app::{ArtifactPolicy, Engine, OpContext};

fn cx(dir: &Path) -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(dir.join("artifacts")),
    )
}

/// 운영체제 기본 TrueType 폰트. CI 에서는 꼭 있어야 한다(없으면 그림 시험이 조용히 빠진다).
fn system_font() -> Option<Vec<u8>> {
    let font = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok());
    assert!(
        font.is_some() || std::env::var_os("CI").is_none(),
        "CI 에 시험 폰트가 없다"
    );
    font
}

/// 이미지 하나: 루트 아래 `entries` 이름마다 `info { price }`.
fn items_image(entries: &[&str]) -> Vec<u8> {
    let mut b = WzBuilder::new();
    let root = b.root_property_begin();
    for name in entries {
        let one = b.property_begin(name);
        let info = b.property_begin("info");
        b.value_int("price", 7);
        b.property_end(info, 1);
        b.property_end(one, 1);
    }
    b.root_property_end(root, entries.len());
    b.into_vec()
}

/// `skill/1001003` 이 동작 `swingO1` 을 쓴다.
fn skill_image() -> Vec<u8> {
    let mut b = WzBuilder::new();
    let root = b.root_property_begin();
    let skills = b.property_begin("skill");
    let one = b.property_begin("1001003");
    let common = b.property_begin("common");
    b.value_int("maxLevel", 20);
    b.property_end(common, 1);
    let action = b.property_begin("action");
    b.value_string("0", "swingO1");
    b.property_end(action, 1);
    b.property_end(one, 2);
    b.property_end(skills, 1);
    b.root_property_end(root, 1);
    b.into_vec()
}

/// `00002000.img/swingO1` 프레임 두 개, 딜레이 `delay` 와 `-delay`(절댓값을 더한다).
fn action_image(delay: i32) -> Vec<u8> {
    let mut b = WzBuilder::new();
    let root = b.root_property_begin();
    let action = b.property_begin("swingO1");
    for (frame, value) in [("0", delay), ("1", -delay)] {
        let one = b.property_begin(frame);
        b.value_int("delay", value);
        b.property_end(one, 1);
    }
    b.property_end(action, 2);
    b.root_property_end(root, 1);
    b.into_vec()
}

/// `QuestInfo.img/1000`(구형 배치).
fn quest_info_image() -> Vec<u8> {
    let mut b = WzBuilder::new();
    let root = b.root_property_begin();
    let quest = b.property_begin("1000");
    b.value_string("name", "Roger's Apple");
    b.value_string("0", "Talk to Roger.");
    b.property_end(quest, 2);
    b.root_property_end(root, 1);
    b.into_vec()
}

/// 장비로 읽히지 않는 이미지(`info` 가 없다).
fn broken_gear_image() -> Vec<u8> {
    let mut b = WzBuilder::new();
    let root = b.root_property_begin();
    b.value_int("x", 1);
    b.root_property_end(root, 1);
    b.into_vec()
}

fn write(root: &Path, packs: Vec<(&str, Vec<u8>)>) {
    for (rel, bytes) in packs {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

/// 옛 쪽: 설치 아이템 네 자리 책, 끝 공백 이름, 옛 쪽에만 있는 소비 아이템, 구형 `QuestInfo.img`,
/// 딜레이 600. 새 쪽: 다섯 자리 책, 바른 이름, `QuestData`, 딜레이 900.
fn roots(dir: &Path, font: &[u8]) -> (PathBuf, PathBuf) {
    let (old, new) = (dir.join("old"), dir.join("new"));
    for (root, newer) in [(&old, false), (&new, true)] {
        let mut packs = vec![
            ("String/String_000.wz", corpus_builder::strings_pkg1()),
            ("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(font)),
            (
                "Skill/Skill_000.wz",
                pkg1_with_images(&[("100.img", &skill_image())]),
            ),
            (
                "Character/Character_000.wz",
                pkg1_with_images(&[("00002000.img", &action_image(if newer { 450 } else { 300 }))]),
            ),
            (
                "Character/Weapon/Weapon_000.wz",
                pkg1_with_images(&[("01302000.img", &broken_gear_image())]),
            ),
        ];
        if newer {
            packs.push((
                "Item/Install/Install_000.wz",
                pkg1_with_images(&[("03010.img", &items_image(&["03010000"]))]),
            ));
            packs.push((
                "Item/Consume/Consume_000.wz",
                pkg1_with_images(&[("0243.img", &items_image(&["02439339"]))]),
            ));
            packs.push((
                "Quest/QuestData/QuestData_000.wz",
                corpus_builder::quests_pkg1(),
            ));
        } else {
            packs.push((
                "Item/Install/Install_000.wz",
                pkg1_with_images(&[("0301.img", &items_image(&["03010000"]))]),
            ));
            packs.push((
                "Item/Consume/Consume_000.wz",
                pkg1_with_images(&[
                    ("0243.img", &items_image(&["02439339 "])),
                    ("0200.img", &items_image(&["02000000"])),
                ]),
            ));
            packs.push((
                "Quest/Quest_000.wz",
                pkg1_with_images(&[("QuestInfo.img", &quest_info_image())]),
            ));
        }
        write(root, packs);
    }
    (old, new)
}

fn ids() -> EasyTooltipIds {
    EasyTooltipIds {
        item: vec![3_010_000, 2_439_339, 2_000_000],
        quest: vec![1000],
        gear: vec![1_302_000],
        npc: vec![1_002_000],
        changed_actions: vec!["swingO1".into()],
        ..EasyTooltipIds::default()
    }
}

fn total(counts: &EasyTooltipImages) -> usize {
    counts.written + counts.missing + counts.unsupported + counts.skipped + counts.failed
}

fn sides(dir: &Path, font: &[u8]) -> TooltipSides {
    let (old, new) = roots(dir, font);
    TooltipSides::open(
        &Engine::default(),
        TooltipRoots {
            old: &old,
            new: &new,
        },
        &wz_diff::TooltipKinds::ALL,
        &cx(dir),
    )
    .unwrap()
}

fn png_size(path: &Path) -> (u32, u32, Vec<u8>) {
    wz_image::decode_png_rgba8(&std::fs::read(path).unwrap()).unwrap()
}

/// 배치가 다른 두 루트에서 같은 아이템·퀘스트를 찾고, 바뀐 동작의 스킬은 딜레이로 두 쪽이
/// 달라지며, 모든 ID 가 집계 한 칸에 든다.
#[test]
fn tooltip_images_find_old_layouts_and_count_every_id() {
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let sides = sides(dir.path(), &font);
    let out = dir.path().join("out");
    let counts = save_tooltip_images(
        &Engine::default(),
        &sides,
        &ids(),
        &out,
        &[],
        None,
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(counts.action_skills, [1_001_003]);
    assert_eq!(
        (
            counts.written,
            counts.missing,
            counts.unsupported,
            counts.skipped,
            counts.failed
        ),
        (5, 0, 1, 0, 1),
        "{counts:?}"
    );
    assert_eq!(total(&counts), 3 + 1 + 1 + 1 + 1);
    // 그리지 못한 장비는 두 쪽 오류를 다 적는다.
    assert_eq!(counts.failures.len(), 1);
    assert_eq!(counts.failures[0].id, 1_302_000);
    assert!(
        counts.failures[0].message.starts_with("새 쪽: ")
            && counts.failures[0].message.contains(" / 옛 쪽: "),
        "{}",
        counts.failures[0].message
    );
    let mut names: Vec<String> = walkdir(&out);
    names.sort();
    assert_eq!(
        names,
        [
            "스킬 툴팁/스킬_1001003[검사]_변경.png",
            "아이템 툴팁/아이템_2000000[소비]_삭제.png",
            "아이템 툴팁/아이템_2439339[소비]_변경.png",
            "아이템 툴팁/아이템_3010000[설치]_변경.png",
            "퀘스트 툴팁/퀘스트_1000_변경.png",
        ]
    );
    // 딜레이만 바뀐 스킬도 두 쪽 그림이 다르다(`[딜레이] swingO1: 600 ms` ↔ `900 ms`).
    let (w, h, rgba) = png_size(&out.join("스킬 툴팁/스킬_1001003[검사]_변경.png"));
    // 두 장은 크기가 같다(글자 수가 같다). 위 글자 띠는 왼쪽에만 글자가 있으니 아래 절반만 본다.
    assert_eq!(w % 2, 0);
    let half = w as usize / 2;
    let differs = (h as usize / 2..h as usize).any(|y| {
        let row = &rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
        row[..half * 4] != row[half * 4..]
    });
    assert!(differs, "옛·새 스킬 그림이 같다");
    // `삭제` 그림은 아이템 툴팁 한 장 위에 글자 띠를 더한다.
    let single = Engine::default();
    let alone = wz_app::Registry::builtin()
        .dispatch(
            &single,
            "item.tooltip_image",
            serde_json::json!({
                "root": dir.path().join("old"),
                "path": "Item/Consume/0200.img/02000000",
            }),
            &cx(dir.path()),
        )
        .unwrap();
    let (dw, dh, _) = png_size(&out.join("아이템 툴팁/아이템_2000000[소비]_삭제.png"));
    let (aw, ah) = (
        alone["width"].as_u64().unwrap() as u32,
        alone["height"].as_u64().unwrap() as u32,
    );
    assert_eq!(dw, aw);
    assert!(dh > ah, "글자 띠가 없다: {dh} <= {ah}");
}

/// 산출물 상한에 닿으면 그리지 않고 건너뜀으로 세고, 같은 ID 가 두 번 오면 두 번째는 건너뛴다.
#[test]
fn tooltip_images_skip_over_the_budget_and_duplicates() {
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let sides = sides(dir.path(), &font);
    let engine = Engine::default();
    let only_items = EasyTooltipIds {
        item: vec![2_000_000, 2_000_000, 3_010_000],
        ..EasyTooltipIds::default()
    };
    let counts = save_tooltip_images(
        &engine,
        &sides,
        &only_items,
        &dir.path().join("dup"),
        &[],
        None,
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!((counts.written, counts.skipped), (2, 1), "{counts:?}");
    assert_eq!(total(&counts), 3);
    // 이미 이미지·사운드가 바이트 상한을 채웠으면 하나도 그리지 않는다.
    let full = TooltipBudget {
        limits: AssetLimits {
            max_files: 1000,
            max_bytes: 10,
        },
        files: 3,
        bytes: 10,
    };
    let counts = save_tooltip_images(
        &engine,
        &sides,
        &only_items,
        &dir.path().join("full"),
        &[],
        Some(full),
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!((counts.written, counts.skipped), (0, 3), "{counts:?}");
    assert!(!dir.path().join("full").exists());
}

/// NPC·업적만 고르면 그릴 것이 없어 데이터 루트를 열지 않는다(루트가 없어도 된다).
#[test]
fn tooltip_sides_do_not_open_roots_when_nothing_can_be_drawn() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("nowhere");
    let kinds = wz_diff::TooltipKinds {
        npc: true,
        achievement: true,
        ..wz_diff::TooltipKinds::default()
    };
    let roots = TooltipRoots {
        old: &missing,
        new: &missing,
    };
    let sides = TooltipSides::open(&Engine::default(), roots, &kinds, &cx(dir.path())).unwrap();
    let counts = save_tooltip_images(
        &Engine::default(),
        &sides,
        &EasyTooltipIds {
            npc: vec![1],
            achievement: vec![2],
            ..EasyTooltipIds::default()
        },
        &dir.path().join("out"),
        &[],
        None,
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(counts.unsupported, 2);
    assert!(TooltipSides::open(
        &Engine::default(),
        roots,
        &wz_diff::TooltipKinds::ALL,
        &cx(dir.path())
    )
    .is_err());
}

/// `root` 아래 파일의 상대 경로(`/` 로 잇는다).
fn walkdir(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let rel = path.strip_prefix(root).unwrap();
                out.push(
                    rel.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    out
}

/// 읽을 수 없는 분류 팩이 정상 무기 앞(`AUnused`)이나 뒤(`ZUnused`)에 있어도, 다른 분류에서 찾은
/// 장비는 그린다(장비 ID 는 한 분류에만 있다). 끝까지 못 찾은 장비는 그 분류를 읽지 못했으니 "없음"
/// 이 아니라 실패다(#204·#209 리뷰).
#[test]
fn gear_found_beside_an_unreadable_category_is_drawn() {
    let Some(font) = system_font() else {
        return;
    };
    for broken in ["AUnused", "ZUnused"] {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        let pack = format!("Character/{broken}/{broken}_000.wz");
        for root in [&old, &new] {
            write(
                root,
                vec![
                    ("String/String_000.wz", corpus_builder::strings_pkg1()),
                    ("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(&font)),
                    (
                        "Character/Weapon/Weapon_000.wz",
                        corpus_builder::models_pkg1(),
                    ),
                    (pack.as_str(), b"not a wz file".to_vec()),
                ],
            );
        }
        let kinds = wz_diff::TooltipKinds {
            gear: true,
            ..wz_diff::TooltipKinds::default()
        };
        let sides = TooltipSides::open(
            &Engine::default(),
            TooltipRoots {
                old: &old,
                new: &new,
            },
            &kinds,
            &cx(dir.path()),
        )
        .unwrap();
        let counts = save_tooltip_images(
            &Engine::default(),
            &sides,
            &EasyTooltipIds {
                gear: vec![1_302_000, 1_302_001],
                ..EasyTooltipIds::default()
            },
            &dir.path().join("out"),
            // 출력 폴더 밖을 가리키는 페이지 이름은 링크를 달지 않고 경고로 남는다(#209 리뷰).
            &["../escape.html"],
            None,
            &cx(dir.path()),
        )
        .unwrap();
        assert_eq!(counts.warnings.len(), 1, "{broken}: {counts:?}");
        assert!(counts.warnings[0].contains("../escape.html"), "{counts:?}");
        assert_eq!(counts.written, 1, "{broken}: {counts:?}");
        assert_eq!(counts.failed, 1, "{broken}: {counts:?}");
        assert_eq!(counts.failures[0].id, 1_302_001, "{broken}: {counts:?}");
    }
}

/// 분할 팩(`Skill001`)에만 있는 스킬도 바뀐 동작으로 찾아 그린다(#204 리뷰).
#[test]
fn changed_actions_find_skills_in_split_skill_packs() {
    let Some(font) = system_font() else {
        return;
    };
    // 앞쪽 `Skill` 팩이 깨져 있어도 `Skill001` 에서 찾은 스킬을 그린다(#209 리뷰).
    for broken_skill in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        for (root, delay) in [(&old, 300), (&new, 450)] {
            let mut packs = vec![
                ("String/String_000.wz", corpus_builder::strings_pkg1()),
                ("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(&font)),
                (
                    "Skill001/Skill001_000.wz",
                    pkg1_with_images(&[("100.img", &skill_image())]),
                ),
                (
                    "Character/Character_000.wz",
                    pkg1_with_images(&[("00002000.img", &action_image(delay))]),
                ),
            ];
            if broken_skill {
                packs.push(("Skill/Skill_000.wz", b"not a wz file".to_vec()));
            }
            write(root, packs);
        }
        let kinds = wz_diff::TooltipKinds {
            skill: true,
            ..wz_diff::TooltipKinds::default()
        };
        let sides = TooltipSides::open(
            &Engine::default(),
            TooltipRoots {
                old: &old,
                new: &new,
            },
            &kinds,
            &cx(dir.path()),
        )
        .unwrap();
        let counts = save_tooltip_images(
            &Engine::default(),
            &sides,
            &EasyTooltipIds {
                changed_actions: vec!["swingO1".into()],
                ..EasyTooltipIds::default()
            },
            &dir.path().join("out"),
            &[],
            None,
            &cx(dir.path()),
        )
        .unwrap();
        assert_eq!(
            counts.action_skills,
            [1_001_003],
            "{broken_skill}: {counts:?}"
        );
        assert_eq!(counts.written, 1, "{broken_skill}: {counts:?}");
        assert_eq!(counts.failed, 0, "{broken_skill}: {counts:?}");
    }
}

/// 고르지 않은 종류의 ID 는 그리지도 세지도 않는다. 상한이 이미 찼으면 바뀐 동작 스캔도 하지
/// 않는다(#204 리뷰).
#[test]
fn ids_outside_the_opened_kinds_and_a_full_budget_do_nothing() {
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = roots(dir.path(), &font);
    let kinds = wz_diff::TooltipKinds {
        skill: true,
        ..wz_diff::TooltipKinds::default()
    };
    let sides = TooltipSides::open(
        &Engine::default(),
        TooltipRoots {
            old: &old,
            new: &new,
        },
        &kinds,
        &cx(dir.path()),
    )
    .unwrap();
    let ids = EasyTooltipIds {
        mob: vec![100_100],
        changed_actions: vec!["swingO1".into()],
        ..EasyTooltipIds::default()
    };
    let free = save_tooltip_images(
        &Engine::default(),
        &sides,
        &ids,
        &dir.path().join("free"),
        &[],
        None,
        &cx(dir.path()),
    )
    .unwrap();
    // 몬스터는 고르지 않았으니 어느 칸에도 없다. 스킬은 바뀐 동작으로 찾아 그린다.
    assert_eq!(total(&free), 1, "{free:?}");
    assert_eq!(free.action_skills, [1_001_003], "{free:?}");
    let full = save_tooltip_images(
        &Engine::default(),
        &sides,
        &ids,
        &dir.path().join("full"),
        &[],
        Some(TooltipBudget {
            limits: AssetLimits {
                max_files: 1,
                ..AssetLimits::ARTIFACTS
            },
            files: 1,
            bytes: 0,
        }),
        &cx(dir.path()),
    )
    .unwrap();
    assert!(full.action_skills.is_empty(), "{full:?}");
    assert_eq!(total(&full), 0, "{full:?}");
}

/// 뒤쪽 분할 팩(`Skill001`)을 읽지 못해도 `Skill` 에서 찾은 스킬은 그대로 더하고, 읽지 못한 것은
/// 경고로 남긴다(#209 리뷰).
#[test]
fn an_unreadable_split_skill_pack_keeps_skills_found_elsewhere() {
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = roots(dir.path(), &font);
    for root in [&old, &new] {
        write(
            root,
            vec![("Skill001/Skill001_000.wz", b"not a wz file".to_vec())],
        );
    }
    let kinds = wz_diff::TooltipKinds {
        skill: true,
        ..wz_diff::TooltipKinds::default()
    };
    let sides = TooltipSides::open(
        &Engine::default(),
        TooltipRoots {
            old: &old,
            new: &new,
        },
        &kinds,
        &cx(dir.path()),
    )
    .unwrap();
    let counts = save_tooltip_images(
        &Engine::default(),
        &sides,
        &EasyTooltipIds {
            changed_actions: vec!["swingO1".into()],
            ..EasyTooltipIds::default()
        },
        &dir.path().join("out"),
        &[],
        None,
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(counts.action_skills, [1_001_003], "{counts:?}");
    assert_eq!(counts.written, 1, "{counts:?}");
    assert_eq!(counts.warnings.len(), 2, "{counts:?}");
}
