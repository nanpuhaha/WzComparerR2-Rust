//! `Item` 모델(`Item.cs` + `ItemBase.cs` + 세 enum)을 실제 C# 실행 결과와
//! 전 필드 대조한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `itemenums` / `itemmodels` /
//! `itemhash` 모드로 캡처했다.
//!
//! - `item_enums_expected.json`: `ItemPropType` 55 + `ItemSpecType` 8 +
//!   `ItemCoreSpecType` 17 이름/값
//! - `item_models_expected.json`: 그룹별 1개 이미지(모든 아이템 455개) +
//!   기능 커버리지용 개별 아이템 13개
//! - `item_models_hash.json`: 6개 그룹 WZ 전체 33,334 아이템의 파일별 SHA-256
//!
//! # 아이콘
//!
//! 원본 `Item.Icon/IconRaw/Sample` 은 GDI `BitmapOrigin` 이다. macOS 에서는
//! 픽셀을 만들 수 없으므로 하네스가 icon/iconRaw/sample 노드 값을 잠시
//! 비워 `BitmapOrigin.CreateFromNode` 만 건너뛰고, UOL 해석 후 Png 존재/크기/
//! origin 을 따로 덤프한다. Rust 쪽도 같은 값만 비교한다 (의도된 차이,
//! `docs/parity-inventory.md`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use wz_avatar::chara_node::{child, get_value_i32, get_value_i64, node_text};
use wz_avatar::{item_model_json, Item};
use wz_core::image::{ImageValue, Node};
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
    order: Vec<String>,
}

/// `WZ_DATA_ROOT` 아래 `Item/**/*_000.wz` 를 상대 경로로 인덱싱한다.
fn item_wz_index(root: &Path) -> HashMap<String, PathBuf> {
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
                if name.ends_with("_000.wz") {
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
    walk(root, &root.join("Item"), &mut out);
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

/// 하네스 `ItemCandidates` 와 같은 규칙.
fn item_candidates<'a>(image: &'a Node, image_name: &str) -> Vec<(&'a Node, Vec<String>)> {
    let single = image_name
        .strip_suffix(".img")
        .is_some_and(|id| id.parse::<i32>().is_ok())
        && child(image, "info").is_some();
    if single {
        vec![(image, Vec::new())]
    } else {
        image
            .object_children()
            .iter()
            .map(|node| (node, vec![node.name.to_string()]))
            .collect()
    }
}

fn image_rows(image: &Node, image_name: &str) -> Vec<Value> {
    item_candidates(image, image_name)
        .into_iter()
        .filter_map(|(node, base)| Item::create_from_node(image, &base, node))
        .map(|item| item_model_json(&item))
        .collect()
}

fn tables(csharp_names: &[&str], all: &[(&str, i32)]) -> Value {
    Value::Array(
        all.iter()
            .zip(csharp_names)
            .map(|((_, value), name)| json!({"name": name, "value": value}))
            .collect(),
    )
}

#[test]
fn item_enums_match_csharp() {
    let expected = fixture("item_enums_expected.json");
    assert_eq!(expected["props"].as_array().unwrap().len(), 55);
    assert_eq!(expected["specs"].as_array().unwrap().len(), 8);
    assert_eq!(expected["core_specs"].as_array().unwrap().len(), 17);
    assert_eq!(
        json!({
            "props": tables(wz_db::ITEM_PROP_NAMES, wz_db::ITEM_PROP_ALL),
            "specs": tables(wz_db::ITEM_SPEC_NAMES, wz_db::ITEM_SPEC_ALL),
            "core_specs": tables(wz_db::ITEM_CORE_SPEC_NAMES, wz_db::ITEM_CORE_SPEC_ALL),
        }),
        expected
    );
}

#[test]
fn item_models_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("item_models_expected.json");
    let index = item_wz_index(&root);
    assert!(!index.is_empty(), "split WZ 파일을 찾지 못했습니다");
    let mut cache = HashMap::new();
    let images = expected["images"].as_array().unwrap();
    assert_eq!(images.len(), 6, "그룹별 1개 이미지");
    let mut total = 0usize;
    for want in images {
        let file = want["path"].as_str().unwrap();
        let image_name = want["image"].as_str().unwrap();
        let image = load_image(&mut cache, &index, file, image_name);
        let rows = image_rows(&image, image_name);
        total += rows.len();
        let want_rows = want["rows"].as_array().unwrap();
        assert_eq!(
            rows.len(),
            want["count"].as_u64().unwrap() as usize,
            "{file}/{image_name} 수"
        );
        for (index, (got, want_row)) in rows.iter().zip(want_rows).enumerate() {
            assert_eq!(got, want_row, "{file}/{image_name} row {index} 불일치");
        }
    }
    assert_eq!(total, 455, "전 필드 대조 아이템 수");
}

#[test]
fn item_feature_rows_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("item_models_expected.json");
    let index = item_wz_index(&root);
    let mut cache = HashMap::new();
    let rows = expected["feature_rows"].as_array().unwrap();
    assert_eq!(rows.len(), 13, "기능 커버리지 아이템");
    for want in rows {
        let file = want["path"].as_str().unwrap();
        let image_name = want["image"].as_str().unwrap();
        let id = want["row"]["id"].as_i64().unwrap();
        let image = load_image(&mut cache, &index, file, image_name);
        let found = item_candidates(&image, image_name)
            .into_iter()
            .filter_map(|(node, base)| Item::create_from_node(&image, &base, node))
            .find(|item| i64::from(item.item_id) == id)
            .unwrap_or_else(|| panic!("{file}/{image_name} 에 {id} 가 없습니다"));
        assert_eq!(
            item_model_json(&found),
            want["row"],
            "{file}/{image_name}/{id} 불일치"
        );
    }
}

// ── 서명 (C# `ItemSignature` 와 같은 바이트열) ────────────────────────────

fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\u{1e}' => out.push_str("\\e"),
            '\u{1f}' => out.push_str("\\f"),
            _ => out.push(ch),
        }
    }
    out
}

fn push_field(out: &mut String, text: &str) {
    out.push_str(&esc(text));
    out.push('\u{1f}');
}

fn push_value(out: &mut String, value: i64) {
    out.push_str(&value.to_string());
    out.push('\u{1f}');
}

fn node_value(node: &Node) -> Option<i64> {
    match &node.value {
        None | Some(ImageValue::Null) | Some(ImageValue::Property(_)) => Some(0),
        Some(ImageValue::Int(v)) => Some(i64::from(*v)),
        Some(ImageValue::Short(v)) => Some(i64::from(*v)),
        Some(ImageValue::Uint(v)) => Some(i64::from(*v)),
        Some(ImageValue::Long(v)) => Some(*v),
        Some(ImageValue::Float(_)) | Some(ImageValue::Double(_)) => {
            Some(get_value_i64(Some(node), 0))
        }
        Some(ImageValue::Str(text)) | Some(ImageValue::Uol(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

fn signature(item: &Item) -> String {
    const NULL_MARK: &str = "\u{1}null";
    const NULL_I64: i64 = i64::MIN + 1;
    const NULL_I32: i32 = i32::MIN + 1;

    let mut out = String::new();
    push_value(&mut out, i64::from(item.item_id));
    push_value(&mut out, i64::from(item.item_type.code()));
    push_value(&mut out, i64::from(item.base_type()));
    push_value(&mut out, i64::from(item.level));
    push_value(&mut out, i64::from(item.damage_skin_id.unwrap_or(-1)));
    push_value(&mut out, i64::from(item.familiar_id.unwrap_or(-1)));
    push_value(&mut out, i64::from(item.grade));
    push_field(
        &mut out,
        item.consumable_from.as_deref().unwrap_or(NULL_MARK),
    );
    push_field(&mut out, item.end_use_date.as_deref().unwrap_or(NULL_MARK));
    push_field(&mut out, item.sample_path.as_deref().unwrap_or(NULL_MARK));

    for (prop, value) in &item.props {
        out.push('P');
        push_value(&mut out, i64::from(prop.value()));
        push_field(&mut out, prop.csharp_name().unwrap_or(NULL_MARK));
        push_value(&mut out, *value);
    }
    for (spec, value) in &item.specs {
        out.push('S');
        push_value(&mut out, i64::from(spec.value()));
        push_field(&mut out, spec.csharp_name().unwrap_or(NULL_MARK));
        push_value(&mut out, *value);
    }
    for (core, node) in &item.core_specs {
        out.push('C');
        push_value(&mut out, i64::from(core.value()));
        push_field(&mut out, core.csharp_name().unwrap_or(NULL_MARK));
        push_field(&mut out, &node.name);
        push_value(&mut out, node.value.unwrap_or(NULL_I64));
        push_field(&mut out, node.text.as_deref().unwrap_or(""));
        push_field(&mut out, &node.desc);
        push_value(&mut out, i64::from(node.mob_id));
        push_value(
            &mut out,
            i64::from(node.first_numeric_child.unwrap_or(NULL_I32)),
        );
        for (name, value) in &node.children {
            push_field(&mut out, name);
            push_value(&mut out, value.unwrap_or(NULL_I64));
        }
    }
    for tooltip in &item.add_tooltips {
        push_value(&mut out, i64::from(*tooltip));
    }
    out.push('\u{1e}');
    for recipe in &item.recipes {
        push_value(&mut out, i64::from(*recipe));
    }
    out.push('\u{1e}');
    match &item.levels {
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
                push_field(&mut out, level.hs.as_deref().unwrap_or(""));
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
    out.push(if item.cash() { '1' } else { '0' });
    out.push(if item.time_limited() { '1' } else { '0' });
    out.push(if item.show_cosmetic() { '1' } else { '0' });
    out.push(if item.is_pet() { '1' } else { '0' });
    out.push('\u{1e}');
    for frame in [&item.icon, &item.icon_raw, &item.sample] {
        push_value(&mut out, i64::from(frame.png.is_some()));
        let (w, h) = frame
            .png
            .as_ref()
            .map(|png| (png.width, png.height))
            .unwrap_or((0, 0));
        push_value(&mut out, i64::from(w));
        push_value(&mut out, i64::from(h));
        push_value(&mut out, i64::from(frame.origin.0));
        push_value(&mut out, i64::from(frame.origin.1));
    }
    out
}

#[test]
fn item_hashes_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("item_models_hash.json");
    let index = item_wz_index(&root);
    let mut cache = HashMap::new();
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 6, "Cash/Consume/Etc/Install/Pet/Special");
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
            for (node, base) in item_candidates(&image, image_name) {
                let Some(item) = Item::create_from_node(&image, &base, node) else {
                    continue;
                };
                payload.push_str(&signature(&item));
                payload.push('\u{1e}');
                count += 1;
            }
        }
        let digest = Sha256::digest(payload.as_bytes());
        let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(count, want["count"].as_u64().unwrap() as usize, "{file} 수");
        assert_eq!(hash, want["sha256"].as_str().unwrap(), "{file} 해시");
        total += count;
    }
    // 아이템 수는 게임 패치마다 바뀌므로 C# 이 같은 데이터에서 센 값과 맞춘다(#222).
    assert_eq!(
        total,
        expected["total"].as_u64().unwrap() as usize,
        "전체 아이템 수"
    );
}

// 컴파일러가 `get_value_i32` 를 실제로 쓰는지 확인하기 위한 작은 검증.
#[test]
fn core_spec_helpers_match_node_reads() {
    let mut node = Node::new("Ctrl_addMob");
    node.children.push({
        let mut child = Node::new("mobID");
        child.value = Some(ImageValue::Int(7));
        child
    });
    assert_eq!(get_value_i32(child(&node, "mobID"), 0), 7);
    assert_eq!(node_text(&node), Some(String::new()));
    assert_eq!(node_value(&node), Some(0));
}
