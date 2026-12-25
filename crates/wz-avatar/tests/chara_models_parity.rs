//! CharaSim 모델(`GearLevelInfo` / `GearSealedInfo` / `Addition` / `Morph`)을
//! 실제 C# 실행 결과와 전 필드 대조한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 새 모드로 캡처했다.
//!
//! - `gear_levels_expected.json`: Character+Item 300 이미지 / 1,528 레벨
//! - `additions_expected.json`: 183 이미지의 모든 `Addition` + `GetPropString`/`GetConString`
//! - `morphs_expected.json`: `Morph_000.wz` 289 이미지
//! - `gear_prop_types_expected.json`: `GearPropType` 194개 이름/값
//! - `sealed_expected.json`: 합성 `info/sealed` (실데이터 0건)
//!
//! # 아이콘
//!
//! 원본 `GearSealedInfo.Icon` 은 GDI `BitmapOrigin` 이다. macOS 에서는 픽셀을
//! 만들 수 없으므로 UOL 해석 후 **Png 크기/원점**만 비교한다 (의도된 차이,
//! `docs/parity-inventory.md`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use wz_avatar::chara_node::{child, BitmapOriginRef};
use wz_avatar::{
    level_fix_flag, parse_additions_from_info, parse_level_node, parse_sealed_node, Addition,
    GearLevelInfo, Morph,
};
use wz_core::image::{ImageValue, Node, Vec2};
use wz_core::WzArchive;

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
}

/// `*_000.wz` 파일 이름 → 경로. Character/Item 하위만.
fn split_wz_index(root: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    fn walk(dir: &Path, out: &mut HashMap<String, PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) != Some("_Canvas") {
                    walk(&path, out);
                }
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.ends_with("_000.wz") {
                    out.insert(name.to_string(), path);
                }
            }
        }
    }
    for group in ["Character", "Item"] {
        let dir = root.join(group);
        if dir.exists() {
            walk(&dir, &mut out);
        }
    }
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
        let offsets = tree
            .root
            .entries
            .iter()
            .filter_map(|e| Some((e.name.as_deref()?.to_string(), e.offset?)))
            .collect();
        ArchiveEntry { archive, offsets }
    });
    let offset = *entry
        .offsets
        .get(image)
        .unwrap_or_else(|| panic!("{file} 에 {image} 이 없습니다"));
    let mut node = entry.archive.parse_image_at(offset).unwrap();
    node.name = Arc::from(image);
    node
}

fn levels_json(levels: &[GearLevelInfo]) -> Value {
    Value::Array(
        levels
            .iter()
            .map(|level| {
                json!({
                    "level": level.level,
                    "exp": level.exp,
                    "point": level.point,
                    "dec_point": level.dec_point,
                    "bonus_props": level.bonus_props.iter().map(|(prop, range)| json!({
                        "value": prop.value(),
                        "name": prop.name(),
                        "min": range.min,
                        "max": range.max,
                    })).collect::<Vec<_>>(),
                    "hs": level.hs,
                    "prob": level.prob,
                    "prob_total": level.prob_total,
                    "skills": level.skills.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
                    "equipment_skills": level.equipment_skills.iter()
                        .map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

fn origin_json(frame: &BitmapOriginRef) -> Value {
    let png = frame.png.as_ref();
    json!({
        "has_png": png.is_some(),
        "width": png.map(|p| p.width).unwrap_or(0),
        "height": png.map(|p| p.height).unwrap_or(0),
        "origin_x": frame.origin.0,
        "origin_y": frame.origin.1,
    })
}

#[test]
fn gear_prop_types_match_csharp() {
    let expected = fixture("gear_prop_types_expected.json");
    let actual: Vec<Value> = wz_db::GEAR_PROP_TYPES
        .iter()
        .map(|(name, value)| json!({"name": name, "value": value}))
        .collect();
    assert_eq!(Value::Array(actual), expected);
    assert_eq!(wz_db::GEAR_PROP_TYPES.len(), 194);
}

#[test]
fn gear_levels_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("gear_levels_expected.json");
    let index = split_wz_index(&root);
    assert!(!index.is_empty(), "split WZ 파일을 찾지 못했습니다");
    let mut cache = HashMap::new();
    let rows = expected["rows"].as_array().unwrap();
    // 이미지·노드 수는 게임 패치마다 바뀌므로 C# 이 같은 데이터에서 센 값과 맞춘다(#222).
    assert_eq!(
        rows.len() as u64,
        expected["count"].as_u64().unwrap(),
        "level 이미지 수"
    );
    let want_levels: usize = rows
        .iter()
        .map(|row| row["levels"].as_array().map_or(0, Vec::len))
        .sum();

    let mut level_total = 0usize;
    for want in rows {
        let file = want["file"].as_str().unwrap();
        let image_name = want["image"].as_str().unwrap();
        let image = load_image(&mut cache, &index, file, image_name);
        let info = child(&image, "info").unwrap();
        let level_node = child(info, "level").unwrap();
        let levels = parse_level_node(level_node);
        level_total += levels.len();
        let got = json!({
            "file": file,
            "image": image_name,
            "fix_level": level_fix_flag(level_node),
            "levels": levels_json(&levels),
        });
        assert_eq!(&got, want, "{file}/{image_name} 불일치");
    }
    assert_eq!(level_total, want_levels, "GearLevelInfo 노드 수");
}

#[test]
fn additions_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("additions_expected.json");
    let index = split_wz_index(&root);
    let mut cache = HashMap::new();
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 183, "addition 이미지 수");

    let mut addition_total = 0usize;
    for want in rows {
        let file = want["file"].as_str().unwrap();
        let image_name = want["image"].as_str().unwrap();
        let image = load_image(&mut cache, &index, file, image_name);
        let info = child(&image, "info").unwrap();
        let (hide_desc, additions) =
            parse_additions_from_info(info).expect("info/addition 이 있어야 한다");
        addition_total += additions.len();
        let got = json!({
            "file": file,
            "image": image_name,
            "hide_desc": hide_desc,
            "additions": additions.iter().map(addition_json).collect::<Vec<_>>(),
        });
        assert_eq!(&got, want, "{file}/{image_name} 불일치");
    }
    assert_eq!(addition_total, 295, "Addition 노드 수");
}

fn addition_json(addition: &Addition) -> Value {
    json!({
        "type": addition.addition_type.map(|t| t.name()),
        "type_value": addition.addition_type.map(|t| t as i32),
        "con_type": addition.con_type.map(|t| t.value()).unwrap_or(0),
        "con_type_name": addition.con_type.and_then(|t| t.name())
            .map(str::to_string)
            .unwrap_or_else(|| addition.con_type.map(|t| t.value().to_string())
                .unwrap_or_else(|| "0".to_string())),
        "con_value": addition.con_value,
        "props": addition.props.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        "prop_string": addition.get_prop_string(),
        "con_string": addition.get_con_string(),
    })
}

#[test]
fn morphs_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let path = root.join("Morph/Morph_000.wz");
    if !path.exists() {
        eprintln!("skip: {} 없음", path.display());
        return;
    }
    let expected = fixture("morphs_expected.json");
    let archive = WzArchive::open(&path).unwrap();
    let tree = archive.read_tree().unwrap();
    let want_rows = expected["rows"].as_array().unwrap();
    assert_eq!(
        want_rows.len() as u64,
        expected["count"].as_u64().unwrap(),
        "Morph 이미지 수"
    );

    let mut actual = Vec::new();
    for entry in &tree.root.entries {
        let Some(name) = entry.name.as_deref() else {
            continue;
        };
        let Some(offset) = entry.offset else { continue };
        let mut image = archive.parse_image_at(offset).unwrap();
        image.name = Arc::from(name);
        let Some(morph) = Morph::create_from_node(&image) else {
            continue;
        };
        actual.push(json!({
            "image": name,
            "id": morph.id,
            "speed": morph.speed,
            "jump": morph.jump,
            "swim": morph.swim,
            "fs": morph.fs,
            "morph_effect": morph.morph_effect,
            "no_cancel_damage": morph.no_cancel_damage,
            "no_cancel_mouse": morph.no_cancel_mouse,
            "superman": morph.superman,
            "kaiser": morph.kaiser,
            "default": origin_json(&morph.default),
        }));
    }
    assert_eq!(Value::Array(actual), Value::Array(want_rows.clone()));
}

fn node_from_json(value: &Value) -> Node {
    let mut node = Node::new(value["name"].as_str().unwrap());
    if let Some(v) = value.get("value") {
        node.value = Some(if let Some(s) = v.get("Str") {
            ImageValue::Str(s.as_str().unwrap().into())
        } else if let Some(i) = v.get("Int") {
            ImageValue::Int(i.as_i64().unwrap() as i32)
        } else if let Some(f) = v.get("Float") {
            ImageValue::Float(f.as_f64().unwrap() as f32)
        } else if let Some(u) = v.get("Uol") {
            ImageValue::Uol(u.as_str().unwrap().into())
        } else if let Some(png) = v.get("Png") {
            ImageValue::Png(wz_core::image::PngRef {
                width: png[0].as_i64().unwrap() as i32,
                height: png[1].as_i64().unwrap() as i32,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 0,
                offset: 0,
                sub_property: None,
            })
        } else if let Some(vec) = v.get("Vector") {
            ImageValue::Vector(Vec2 {
                x: vec[0].as_i64().unwrap() as i32,
                y: vec[1].as_i64().unwrap() as i32,
            })
        } else {
            panic!("지원하지 않는 fixture 값: {v}");
        });
    }
    if let Some(children) = value.get("children").and_then(Value::as_array) {
        for child in children {
            node.children.push(node_from_json(child));
        }
    }
    node
}

#[test]
fn sealed_synthetic_matches_csharp() {
    let input = fixture("sealed_input.json");
    let root = node_from_json(&input);
    let sealed = child(&root, "sealed").unwrap();
    let seals = parse_sealed_node(sealed, &root, &["sealed".to_string()]).unwrap();
    let info = child(sealed, "info").unwrap();
    let names: Vec<String> = info
        .object_children()
        .iter()
        .map(|n| n.name.to_string())
        .collect();
    let actual: Vec<Value> = seals
        .iter()
        .enumerate()
        .map(|(index, seal)| {
            json!({
                "name": names[index],
                "level": seal.level,
                "exp": seal.exp,
                "has_icon": seal.has_icon,
                "icon": seal.icon.as_ref().map(origin_json),
                "icon_raw": seal.icon_raw.as_ref().map(origin_json),
                "bonus_props": seal.bonus_props.iter().map(|(prop, value)| json!({
                    "value": prop.value(),
                    "name": prop.name(),
                    "value_int": value,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    assert_eq!(Value::Array(actual), fixture("sealed_expected.json"));
}
