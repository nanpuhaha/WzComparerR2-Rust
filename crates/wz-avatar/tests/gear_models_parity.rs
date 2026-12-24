//! `Gear` 모델(`Gear.cs`)을 실제 C# 실행 결과와 전 필드 대조한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `gearfx` / `gearhelpers` 모드로
//! 캡처했다.
//!
//! - `gear_models_expected.json`: `Character` 22개 카테고리 전체 41,120개
//!   장비의 파일별 수/SHA-256, 카테고리별 1개 이미지, 기능 커버리지 샘플 46종
//! - `gear_helpers_expected.json`: `GetGearType`/`GetGender`/`GetCosmeticGender`
//!   0..2,000,000 해시 + enum/starData/AstraSubweaponTable
//!
//! # 아이콘
//!
//! 원본 `Gear.Icon/IconRaw/Sample/ToolTIpPreview/IllusionRingPreview` 는 GDI
//! `BitmapOrigin` 이다. macOS 에서는 픽셀을 만들 수 없으므로 하네스가 아이콘
//! 노드 값을 잠시 비워 `BitmapOrigin.CreateFromNode` 만 건너뛰고, UOL 해석 후
//! PNG 존재/크기/origin 을 따로 덤프한다. Rust 쪽도 같은 값만 비교한다
//! (의도된 차이, `docs/parity-inventory.md`).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use wz_avatar::{
    gear_model_json, get_astra_index, get_cosmetic_gender, get_gear_type, get_gender,
    load_astra_sub_weapons, load_destiny_weapons, Addition, AlienStoneGrade, Gear, GearDeps,
    GearGrade, GearState,
};
use wz_core::image::Node;
use wz_core::WzArchive;
use wz_db::gear_prop::GearPropType;

fn data_root() -> Option<PathBuf> {
    std::env::var_os("WZ_DATA_ROOT").map(PathBuf::from)
}

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("fixture 를 읽을 수 없습니다: {}", path.display()));
    serde_json::from_str(&text).expect("fixture JSON 파싱 실패")
}

struct ArchiveEntry {
    archive: WzArchive,
    offsets: HashMap<String, u64>,
    order: Vec<String>,
}

/// `Character/**/*_NNN.wz` 를 상대 경로로 인덱싱한다 (C# `GearFiles` 와 같은 규칙).
fn gear_wz_index(root: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    fn walk(root: &Path, dir: &Path, out: &mut HashMap<String, PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) != Some("_Canvas") {
                    walk(root, &path, out);
                }
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let is_split = name.len() > 8
                    && name.ends_with(".wz")
                    && name.as_bytes()[name.len() - 7] == b'_'
                    && name[name.len() - 6..name.len() - 4]
                        .bytes()
                        .all(|b| b.is_ascii_digit());
                if is_split {
                    let relative = path
                        .strip_prefix(root)
                        .expect("root 하위")
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.insert(relative, path);
                }
            }
        }
    }
    walk(root, &root.join("Character"), &mut out);
    out
}

fn load_image(
    cache: &mut HashMap<PathBuf, ArchiveEntry>,
    index: &HashMap<String, PathBuf>,
    file: &str,
    image: &str,
) -> Node {
    let path = index
        .get(file)
        .unwrap_or_else(|| panic!("{file} 을 찾을 수 없습니다"));
    let entry = cache.entry(path.clone()).or_insert_with(|| {
        let archive = WzArchive::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let tree = archive.read_tree().unwrap();
        let mut offsets = HashMap::new();
        let mut order = Vec::new();
        for e in &tree.root.entries {
            let Some(name) = e.name.as_deref() else {
                continue;
            };
            let Some(offset) = e.offset else { continue };
            offsets.insert(name.to_string(), offset);
            order.push(name.to_string());
        }
        ArchiveEntry {
            archive,
            offsets,
            order,
        }
    });
    let offset = *entry
        .offsets
        .get(image)
        .unwrap_or_else(|| panic!("{file} 에 {image} 이 없습니다"));
    let mut node = entry.archive.parse_image_at(offset).unwrap();
    node.name = Arc::from(image);
    node
}

fn parse_gear(image: &Node, deps: &GearDeps) -> Option<Gear> {
    Gear::create_from_node(image, &[], image, deps)
}

fn push_field(out: &mut String, text: &str) {
    out.push_str(
        &text
            .replace('\\', "\\\\")
            .replace('\u{1e}', "\\e")
            .replace('\u{1f}', "\\f"),
    );
    out.push('\u{1f}');
}

fn push_value(out: &mut String, value: i64) {
    out.push_str(&value.to_string());
    out.push('\u{1f}');
}

fn push_origin(out: &mut String, frame: &wz_avatar::BitmapOriginRef) {
    let (w, h) = frame
        .png
        .as_ref()
        .map(|png| (png.width, png.height))
        .unwrap_or((0, 0));
    push_value(out, i64::from(frame.png.is_some()));
    push_value(out, i64::from(w));
    push_value(out, i64::from(h));
    push_value(out, i64::from(frame.origin.0));
    push_value(out, i64::from(frame.origin.1));
}

fn push_addition(out: &mut String, addition: &Addition) {
    push_field(out, addition.addition_type.map(|t| t.name()).unwrap_or(""));
    push_value(
        out,
        i64::from(addition.con_type.map(|p| p.value()).unwrap_or(0)),
    );
    push_value(out, addition.con_value.len() as i64);
    for value in &addition.con_value {
        push_value(out, i64::from(*value));
    }
    out.push('\u{1e}');
    for (key, value) in &addition.props {
        push_field(out, key);
        push_field(out, value);
    }
    out.push('\u{1e}');
}

/// C# `GearModelReference.Signature` 와 같은 순서/구분자.
fn signature(
    gear: &Gear,
    destiny: &BTreeMap<i32, Vec<i32>>,
    astra: &BTreeMap<i32, wz_avatar::AstraSubWeaponInfo>,
) -> String {
    let mut out = String::new();
    push_value(&mut out, i64::from(gear.item_id));
    push_value(&mut out, i64::from(gear.gear_type));
    push_value(&mut out, i64::from(get_gender(gear.item_id)));
    push_value(&mut out, i64::from(get_cosmetic_gender(gear.item_id)));
    push_value(&mut out, i64::from(gear.grade.code()));
    push_value(&mut out, i64::from(gear.addition_grade.code()));
    push_value(&mut out, i64::from(gear.state.code()));
    for option in &gear.options {
        push_value(&mut out, i64::from(option.is_some()));
        if let Some(option) = option {
            push_value(&mut out, i64::from(option.code));
            push_value(&mut out, i64::from(option.option_type));
            push_value(&mut out, i64::from(option.req_level));
            push_value(&mut out, i64::from(option.weight));
            push_field(&mut out, option.summary.as_deref().unwrap_or("\u{1}null"));
        }
    }
    for option in &gear.additional_options {
        push_value(&mut out, i64::from(option.is_some()));
    }
    push_value(
        &mut out,
        i64::from(
            gear.alien_stone_slot
                .as_ref()
                .map(|stone| stone.grade.code())
                .unwrap_or(-1),
        ),
    );
    push_field(&mut out, &gear.limited_label.tooltip_name);
    push_value(&mut out, i64::from(gear.limited_label.tooltip_name_color));
    push_value(&mut out, i64::from(gear.limited_label.icon_label_num));
    push_field(
        &mut out,
        gear.limited_label
            .grade_tooltip
            .as_deref()
            .unwrap_or("\u{1}null"),
    );
    push_value(&mut out, i64::from(gear.star));
    push_value(&mut out, i64::from(gear.scroll_up));
    push_value(&mut out, i64::from(gear.hammer));
    push_value(&mut out, i64::from(gear.has_tuc));
    push_value(&mut out, i64::from(gear.platinum_hammer));
    push_value(&mut out, i64::from(gear.can_potential));
    push_field(&mut out, gear.epic_hs.as_deref().unwrap_or("\u{1}null"));
    push_field(
        &mut out,
        gear.specific_target_desc.as_deref().unwrap_or("\u{1}null"),
    );
    push_value(&mut out, i64::from(gear.fix_level));
    match &gear.levels {
        None => out.push_str("null"),
        Some(levels) => {
            push_value(&mut out, levels.len() as i64);
            for level in levels {
                push_value(&mut out, i64::from(level.level));
                push_value(&mut out, i64::from(level.exp));
                push_value(&mut out, i64::from(level.point));
                push_value(&mut out, i64::from(level.dec_point));
                for (prop, range) in &level.bonus_props {
                    push_value(&mut out, i64::from(prop.value()));
                    push_value(&mut out, i64::from(range.min));
                    push_value(&mut out, i64::from(range.max));
                }
                out.push('\u{1e}');
                push_field(&mut out, level.hs.as_deref().unwrap_or("\u{1}null"));
                push_value(&mut out, i64::from(level.prob));
                push_value(&mut out, i64::from(level.prob_total));
                for (id, value) in &level.skills {
                    push_value(&mut out, i64::from(*id));
                    push_value(&mut out, i64::from(*value));
                }
                out.push('\u{1e}');
                for (id, value) in &level.equipment_skills {
                    push_value(&mut out, i64::from(*id));
                    push_value(&mut out, i64::from(*value));
                }
                out.push('\u{1e}');
            }
        }
    }
    out.push('\u{1e}');
    match &gear.seals {
        None => out.push_str("null"),
        Some(seals) => {
            push_value(&mut out, seals.len() as i64);
            for seal in seals {
                push_value(&mut out, i64::from(seal.level));
                push_value(&mut out, i64::from(seal.exp));
                push_value(&mut out, i64::from(seal.has_icon));
                for (prop, value) in &seal.bonus_props {
                    push_value(&mut out, i64::from(prop.value()));
                    push_value(&mut out, i64::from(*value));
                }
                out.push('\u{1e}');
            }
        }
    }
    out.push('\u{1e}');
    push_value(&mut out, gear.additions.len() as i64);
    for addition in &gear.additions {
        push_addition(&mut out, addition);
    }
    push_value(&mut out, i64::from(gear.addition_hide_desc));
    for (prop, value) in &gear.props {
        push_value(&mut out, i64::from(prop.value()));
        push_value(&mut out, i64::from(*value));
    }
    out.push('\u{1e}');
    for (prop, value) in &gear.variable_stat {
        push_value(&mut out, i64::from(prop.value()));
        push_field(&mut out, &format!("{value}"));
    }
    out.push('\u{1e}');
    for (prop, value) in &gear.ability_time_limited {
        push_value(&mut out, i64::from(prop.value()));
        push_value(&mut out, i64::from(*value));
    }
    out.push('\u{1e}');
    for job in &gear.req_spec_jobs {
        push_value(&mut out, i64::from(*job));
    }
    out.push('\u{1e}');
    match &gear.standard_props {
        None => out.push_str("null"),
        Some(props) => {
            for (prop, value) in props {
                push_value(&mut out, i64::from(prop.value()));
                push_value(&mut out, i64::from(*value));
            }
        }
    }
    out.push('\u{1e}');
    push_value(&mut out, i64::from(gear.diff()));
    push_value(&mut out, i64::from(gear.cash()));
    push_value(&mut out, i64::from(gear.time_limited()));
    push_value(&mut out, i64::from(gear.epic()));
    push_value(&mut out, i64::from(gear.is_genesis_weapon()));
    push_value(&mut out, i64::from(gear.get_max_star(destiny, astra)));
    for skill in gear.get_genesis_skill_list(destiny) {
        push_value(&mut out, i64::from(skill));
    }
    out.push('\u{1e}');
    push_origin(&mut out, &gear.icon);
    push_origin(&mut out, &gear.icon_raw);
    push_origin(&mut out, &gear.sample);
    match &gear.tool_tip_preview {
        Some(frame) => push_origin(&mut out, frame),
        None => {
            for _ in 0..5 {
                push_value(&mut out, 0);
            }
        }
    }
    match &gear.illusion_ring_preview {
        Some(frame) => push_origin(&mut out, frame),
        None => {
            for _ in 0..5 {
                push_value(&mut out, 0);
            }
        }
    }
    out
}

fn data_helpers(
    root: &Path,
) -> (
    BTreeMap<i32, Vec<i32>>,
    BTreeMap<i32, wz_avatar::AstraSubWeaponInfo>,
) {
    (load_destiny_weapons(root), load_astra_sub_weapons(root))
}

#[test]
fn gear_model_rows_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("gear_models_expected.json");
    let deps = GearDeps::load(&root);
    let (destiny, astra) = data_helpers(&root);
    let index = gear_wz_index(&root);
    assert!(!index.is_empty(), "Character WZ 파일을 찾지 못했습니다");
    let mut cache = HashMap::new();

    let images = expected["images"].as_array().unwrap();
    assert_eq!(images.len(), 22, "카테고리별 1개 이미지");
    let mut total = 0usize;
    for want in images {
        let file = want["file"].as_str().unwrap();
        let image_name = want["image"].as_str().unwrap();
        let image = load_image(&mut cache, &index, file, image_name);
        let gear = parse_gear(&image, &deps).unwrap_or_else(|| panic!("{file}/{image_name}"));
        let row = gear_model_json(&gear, &destiny, &astra);
        assert_eq!(row, want["rows"][0], "{file}/{image_name}");
        total += 1;
    }
    assert_eq!(total, 22);

    let features = expected["features"].as_array().unwrap();
    assert!(features.len() >= 40, "기능 샘플이 너무 적다");
    for want in features {
        let feature = want["feature"].as_str().unwrap();
        let file = want["file"].as_str().unwrap();
        let image_name = want["image"].as_str().unwrap();
        let image = load_image(&mut cache, &index, file, image_name);
        let gear =
            parse_gear(&image, &deps).unwrap_or_else(|| panic!("{feature}: {file}/{image_name}"));
        let row = gear_model_json(&gear, &destiny, &astra);
        assert_eq!(row, want["row"], "{feature}: {file}/{image_name}");
    }
}

#[test]
fn gear_hashes_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("gear_models_expected.json");
    let deps = GearDeps::load(&root);
    let (destiny, astra) = data_helpers(&root);
    let index = gear_wz_index(&root);
    let mut cache = HashMap::new();
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 24, "Character 23개 dir - _Canvas");
    let mut total = 0usize;
    for want in rows {
        let file = want["file"].as_str().unwrap();
        let path = index
            .get(file)
            .unwrap_or_else(|| panic!("{file} 을 찾지 못했습니다"));
        let entry = cache.entry(path.clone()).or_insert_with(|| {
            let archive = WzArchive::open(path).unwrap();
            let tree = archive.read_tree().unwrap();
            let mut offsets = HashMap::new();
            let mut order = Vec::new();
            for e in &tree.root.entries {
                let Some(name) = e.name.as_deref() else {
                    continue;
                };
                let Some(offset) = e.offset else { continue };
                offsets.insert(name.to_string(), offset);
                order.push(name.to_string());
            }
            ArchiveEntry {
                archive,
                offsets,
                order,
            }
        });
        let order = entry.order.clone();
        let mut payload = String::new();
        let mut count = 0usize;
        for image_name in &order {
            let mut image = entry
                .archive
                .parse_image_at(entry.offsets[image_name])
                .unwrap();
            image.name = Arc::from(image_name.as_str());
            let Some(gear) = parse_gear(&image, &deps) else {
                continue;
            };
            payload.push_str(&signature(&gear, &destiny, &astra));
            payload.push('\u{1e}');
            count += 1;
        }
        let digest = Sha256::digest(payload.as_bytes());
        let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(count, want["count"].as_u64().unwrap() as usize, "{file} 수");
        assert_eq!(want["errors"].as_u64().unwrap(), 0, "{file} C# 파싱 오류");
        assert_eq!(hash, want["sha256"].as_str().unwrap(), "{file} 해시");
        total += count;
    }
    // 장비 수는 게임 패치마다 바뀌므로 C# 이 같은 데이터에서 센 값과 맞춘다(#222).
    assert_eq!(
        total,
        expected["total"].as_u64().unwrap() as usize,
        "전체 장비 수"
    );
}

#[test]
fn gear_helpers_match_csharp() {
    let expected = fixture("gear_helpers_expected.json");
    let max = expected["max"].as_u64().unwrap() as i32;
    assert_eq!(max, 2_000_000);
    let mut hasher = Sha256::new();
    let mut line = String::new();
    for code in 0..max {
        line.clear();
        line.push_str(&format!(
            "{code}:{}:{}:{}\n",
            get_gear_type(code),
            get_gender(code),
            get_cosmetic_gender(code)
        ));
        hasher.update(line.as_bytes());
    }
    let digest = hasher.finalize();
    let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(hash, expected["sha256"].as_str().unwrap());

    for sample in expected["samples"].as_array().unwrap() {
        let code = sample["code"].as_i64().unwrap() as i32;
        assert_eq!(
            json!({
                "code": code,
                "gear_type": get_gear_type(code),
                "gender": get_gender(code),
                "cosmetic_gender": get_cosmetic_gender(code),
            }),
            *sample
        );
    }

    let grades = [
        GearGrade::C,
        GearGrade::B,
        GearGrade::A,
        GearGrade::S,
        GearGrade::SS,
        GearGrade::Special,
    ];
    let want_grades = expected["grades"].as_array().unwrap();
    assert_eq!(grades.len(), want_grades.len());
    for (grade, want) in grades.iter().zip(want_grades) {
        assert_eq!(
            json!({ "name": grade.name(), "value": grade.code() }),
            *want
        );
    }

    let states = [GearState::ItemList, GearState::Enable, GearState::Disable];
    let want_states = expected["states"].as_array().unwrap();
    for (state, want) in states.iter().zip(want_states) {
        assert_eq!(
            json!({ "name": state.name(), "value": state.code() }),
            *want
        );
    }

    let alien = [
        AlienStoneGrade::Normal,
        AlienStoneGrade::Rare,
        AlienStoneGrade::Epic,
        AlienStoneGrade::Unique,
        AlienStoneGrade::Legendary,
    ];
    let want_alien = expected["alien_grades"].as_array().unwrap();
    for (grade, want) in alien.iter().zip(want_alien) {
        assert_eq!(
            json!({ "name": grade.name(), "value": grade.code() }),
            *want
        );
    }

    let star_data: Vec<Vec<i32>> = wz_avatar::STAR_DATA
        .iter()
        .map(|row| row.to_vec())
        .collect();
    assert_eq!(json!(star_data), expected["star_data"]);

    let astra_table: Vec<[i32; 2]> = wz_avatar::ASTRA_SUBWEAPON_TABLE
        .iter()
        .map(|(index, gear_type)| [*index, *gear_type])
        .collect();
    assert_eq!(json!(astra_table), expected["astra_table"]);

    // `GetAstraIndex` 는 표에 있는 id 만 인덱스를 돌려준다.
    let mut astra = BTreeMap::new();
    astra.insert(
        1_302_000,
        wz_avatar::AstraSubWeaponInfo {
            id: 1_302_000,
            index: 2,
            job: 112,
        },
    );
    assert_eq!(get_astra_index(&astra, 1_302_000), 2);
    assert_eq!(get_astra_index(&astra, 1_302_001), -1);
}

// `GearPropType` 값이 시그니처에서 쓰이는지 확인하는 작은 검증.
#[test]
fn gear_prop_type_ids_are_stable() {
    assert_eq!(GearPropType(200).name(), Some("tuc"));
    assert_eq!(GearPropType(1148).name(), Some("illusionGrade"));
}
