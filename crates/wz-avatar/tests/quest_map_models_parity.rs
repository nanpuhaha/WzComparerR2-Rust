//! CharaSim `Quest`/`QuestReward`/`Map` 모델을 실제 C# 실행 결과와 대조한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `questmodels`/`mapmodels` 모드로
//! 캡처했다 (`Quest/QuestData/QuestData_000.wz` 18,964건, Map 17,469건).
//!
//! # 아이콘/프레임
//!
//! `Quest.Check0Npc` 는 원본에서 GDI `BitmapOrigin` 이다. macOS 하네스는 NPC
//! 이미지의 캔버스 값을 잠시 비워 픽셀 디코드만 건너뛰고 UOL/`_outlink`
//! 해석 후 PNG 존재/크기/origin 을 따로 덤프한다. Rust 쪽도 같은 값만
//! 비교한다 (의도된 차이, `docs/parity-inventory.md`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use sha2::{Digest, Sha256};
use wz_avatar::chara_node::BitmapOriginRef;
use wz_avatar::{DataRootLookup, MapModel, Quest, WzLookup};
use wz_core::image::Node;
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

// ── WZ 파일/이미지 순회 ─────────────────────────────────────────
fn is_split_wz(name: &str) -> bool {
    let bytes = name.as_bytes();
    name.ends_with(".wz")
        && bytes.len() > 7
        && bytes[bytes.len() - 7] == b'_'
        && bytes[bytes.len() - 6..bytes.len() - 3]
            .iter()
            .all(u8::is_ascii_digit)
        && bytes[bytes.len() - 3] == b'.'
        && bytes[bytes.len() - 2..] == *b"wz"
}

fn split_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_split_wz)
            {
                out.push(path);
            }
        }
    }
    walk(dir, &mut out);
    out.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    out
}

/// Map 분할 파일만 — `Map_000.wz`(비맵)와 `_Canvas` 는 제외한다.
fn map_split_files(root: &Path) -> Vec<PathBuf> {
    split_files(&root.join("Map/Map"))
        .into_iter()
        .filter(|path| {
            !in_canvas_dir(path) && path.file_name().and_then(|n| n.to_str()) != Some("Map_000.wz")
        })
        .collect()
}

/// 경로에 `_Canvas` 폴더가 있는지. 구분자(`/`·`\`)와 상관없이 경로 성분으로 본다(#223).
fn in_canvas_dir(path: &Path) -> bool {
    path.parent()
        .is_some_and(|dir| dir.components().any(|c| c.as_os_str() == "_Canvas"))
}

#[test]
fn canvas_filter_uses_path_components() {
    let root = Path::new("Data").join("Map").join("Map");
    assert!(in_canvas_dir(&root.join("_Canvas").join("_Canvas_000.wz")));
    assert!(in_canvas_dir(
        &root.join("Map1").join("_Canvas").join("x.wz")
    ));
    assert!(!in_canvas_dir(&root.join("Map1").join("Map1_000.wz")));
    // 파일 이름이 `_Canvas` 로 시작해도 폴더가 아니면 거르지 않는다(예전 문자열 검사와 같음).
    assert!(!in_canvas_dir(&root.join("_Canvas_000.wz")));
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .expect("root 하위")
        .to_string_lossy()
        .replace('\\', "/")
}

fn archive_images(path: &Path) -> Vec<(String, Node)> {
    let archive = WzArchive::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let tree = archive.read_tree().unwrap();
    let mut out = Vec::new();
    for entry in &tree.root.entries {
        let (Some(name), Some(offset)) = (entry.name.as_deref(), entry.offset) else {
            continue;
        };
        let mut node = archive.parse_image_at(offset).unwrap();
        node.name = Arc::from(name);
        out.push((name.to_string(), node));
    }
    out
}

// ── 서명 helpers (C# `CharaModelReference` 와 동일) ─────────────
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

fn push_nullable_text(out: &mut String, text: Option<&str>) {
    push_field(out, text.unwrap_or("\u{1}null"));
}

fn push_origin(out: &mut String, frame: &BitmapOriginRef) {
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

/// `NpcSignature` — `Quest.Check0Npc` 를 필드 하나로 접어 넣는다.
fn npc_signature(npc: &wz_avatar::Npc) -> String {
    let mut out = String::new();
    push_value(&mut out, i64::from(npc.id));
    push_value(&mut out, i64::from(npc.shop));
    push_value(&mut out, i64::from(npc.link.unwrap_or(-1)));
    push_value(&mut out, i64::from(npc.is_component_npc));
    push_origin(&mut out, &npc.default_frame);
    push_value(&mut out, i64::from(npc.illustration2_base.is_some()));
    let empty_base = BitmapOriginRef::default();
    push_origin(
        &mut out,
        npc.illustration2_base.as_ref().unwrap_or(&empty_base),
    );
    push_value(&mut out, i64::from(npc.illustration2_base_origin.0));
    push_value(&mut out, i64::from(npc.illustration2_base_origin.1));
    push_value(&mut out, npc.illustration2_bitmaps.len() as i64);
    for item in &npc.illustration2_bitmaps {
        push_origin(&mut out, &item.frame);
        push_value(&mut out, i64::from(item.draw_x));
        push_value(&mut out, i64::from(item.draw_y));
        push_value(&mut out, i64::from(item.combined));
    }
    push_value(&mut out, npc.illustration_index as i64);
    out
}

fn push_reward(out: &mut String, reward: &wz_avatar::QuestReward) {
    push_value(out, i64::from(reward.exp));
    push_value(out, i64::from(reward.meso));
    push_value(out, i64::from(reward.pop));
    push_value(out, i64::from(reward.pet_tameness));
    push_value(out, reward.attr_exps.len() as i64);
    for (key, value) in &reward.attr_exps {
        push_field(out, key);
        push_value(out, i64::from(*value));
    }
    push_value(out, reward.items.len() as i64);
    for item in &reward.items {
        push_value(out, i64::from(item.id));
        push_value(out, i64::from(item.count));
        push_value(out, i64::from(item.prob.unwrap_or(-1)));
        push_value(out, i64::from(item.job));
        push_value(out, i64::from(item.gender));
    }
    push_value(out, reward.sps.len() as i64);
    for sp in &reward.sps {
        push_value(out, i64::from(sp.sp));
        push_value(out, sp.jobs.len() as i64);
        for job in &sp.jobs {
            push_value(out, i64::from(*job));
        }
    }
}

fn quest_signature(quest: &Quest) -> String {
    let mut out = String::new();
    push_value(&mut out, i64::from(quest.id));
    push_value(&mut out, i64::from(quest.lvmin));
    push_value(&mut out, i64::from(quest.lvmax));
    push_value(&mut out, i64::from(quest.blocked));
    push_value(&mut out, i64::from(quest.lv_limit));
    push_value(&mut out, i64::from(quest.recommend_except));
    push_nullable_text(&mut out, quest.name.as_deref());
    push_nullable_text(&mut out, quest.demand_base.as_deref());
    push_nullable_text(&mut out, quest.demand_summary.as_deref());
    push_nullable_text(&mut out, quest.place_summary.as_deref());
    push_nullable_text(&mut out, quest.reward_summary.as_deref());
    push_nullable_text(&mut out, quest.summary.as_deref());
    for desc in &quest.desc {
        push_nullable_text(&mut out, desc.as_deref());
    }
    push_value(&mut out, i64::from(quest.check0_npc.is_some()));
    if let Some(npc) = &quest.check0_npc {
        push_field(&mut out, &npc_signature(npc));
    }
    push_value(&mut out, i64::from(quest.check1_npc_id));
    push_reward(&mut out, &quest.reward);
    push_reward(&mut out, &quest.act1_reward);
    push_value(&mut out, i64::from(quest.medal_category));
    push_value(&mut out, quest.category.len() as i64);
    for value in &quest.category {
        push_value(&mut out, i64::from(*value));
    }
    push_value(&mut out, quest.check1_items.len() as i64);
    for item in &quest.check1_items {
        push_field(&mut out, &item.key);
        push_value(&mut out, i64::from(item.id));
        push_value(&mut out, i64::from(item.count));
    }
    push_value(&mut out, quest.check1_infoex.len() as i64);
    for (key, value) in &quest.check1_infoex {
        push_field(&mut out, key);
        push_value(&mut out, i64::from(*value));
    }
    push_value(&mut out, i64::from(quest.state()));
    out
}

fn push_icons(out: &mut String, icons: &[wz_avatar::MiniMapIcon]) {
    push_value(out, icons.len() as i64);
    for icon in icons {
        push_value(out, i64::from(icon.x));
        push_value(out, i64::from(icon.y));
        push_value(out, i64::from(icon.icon_type));
    }
}

fn map_signature(map: &MapModel) -> String {
    let mut out = String::new();
    push_value(&mut out, i64::from(map.map_id));
    push_value(&mut out, i64::from(map.link.unwrap_or(-1)));
    push_value(&mut out, i64::from(map.barrier));
    push_value(&mut out, i64::from(map.barrier_arc));
    push_value(&mut out, i64::from(map.barrier_aut));
    push_value(&mut out, i64::from(map.has_mini_map));
    push_value(&mut out, i64::from(map.mini_map_width));
    push_value(&mut out, i64::from(map.mini_map_height));
    push_value(&mut out, i64::from(map.mini_map_center_x));
    push_value(&mut out, i64::from(map.mini_map_center_y));
    push_nullable_text(&mut out, map.map_mark.as_deref());
    push_nullable_text(&mut out, map.bgm.as_deref());
    push_value(&mut out, map.mobs.len() as i64);
    for id in &map.mobs {
        push_value(&mut out, i64::from(*id));
    }
    push_value(&mut out, map.npcs.len() as i64);
    for id in &map.npcs {
        push_value(&mut out, i64::from(*id));
    }
    push_icons(&mut out, &map.mini_map_npcs);
    push_icons(&mut out, &map.mini_map_mobs);
    push_icons(&mut out, &map.mini_map_portals);
    push_icons(&mut out, &map.mini_map_illuminant_clusters);
    out
}

fn bump(counters: &mut HashMap<String, usize>, key: &str) {
    *counters.entry(key.to_string()).or_insert(0) += 1;
}

fn hash_payload(payload: &str) -> String {
    let digest = Sha256::digest(payload.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

// ── 실데이터 스캔 ───────────────────────────────────────────────
#[test]
fn quest_models_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("quest_models_expected.json");
    let lookup = DataRootLookup::new(&root);
    let files = split_files(&root.join("Quest/QuestData"));
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(files.len(), rows.len(), "Quest WZ 파일 수");

    let mut total = 0usize;
    for (file, want) in files.iter().zip(rows) {
        let relative_file = relative(&root, file);
        assert_eq!(relative_file, want["file"].as_str().unwrap());
        let mut payload = String::new();
        let mut images_total = 0usize;
        let mut counters = HashMap::new();
        let mut count = 0usize;
        for (image_name, image) in archive_images(file) {
            images_total += 1;
            let Some(quest) =
                Quest::create_from_node(&image, &[], &image, Some(&lookup as &dyn WzLookup), None)
            else {
                panic!("{relative_file}/{image_name}: 퀘스트로 파싱되지 않음");
            };
            payload.push_str(&quest_signature(&quest));
            payload.push('\u{1e}');
            count += 1;
            total += 1;
            if quest.name.is_some() {
                bump(&mut counters, "with_name");
            }
            if quest.desc.iter().any(Option::is_some) {
                bump(&mut counters, "with_desc");
            }
            if quest.blocked {
                bump(&mut counters, "blocked");
            }
            if quest.lv_limit {
                bump(&mut counters, "lv_limit");
            }
            if quest.recommend_except {
                bump(&mut counters, "recommend_except");
            }
            if quest.demand_base.is_some() {
                bump(&mut counters, "demand_base");
            }
            if quest.demand_summary.is_some() {
                bump(&mut counters, "demand_summary");
            }
            if quest.place_summary.is_some() {
                bump(&mut counters, "place_summary");
            }
            if quest.reward_summary.is_some() {
                bump(&mut counters, "reward_summary");
            }
            if quest.summary.is_some() {
                bump(&mut counters, "summary");
            }
            if quest.check0_npc.is_some() {
                bump(&mut counters, "check0_npc");
            }
            if quest.check1_npc_id != 0 {
                bump(&mut counters, "check1_npc");
            }
            if !quest.check1_items.is_empty() {
                bump(&mut counters, "check1_items");
            }
            if !quest.check1_infoex.is_empty() {
                bump(&mut counters, "infoex");
            }
            if quest.reward.has_values() {
                bump(&mut counters, "reward_values");
            }
            if quest.act1_reward.has_values() {
                bump(&mut counters, "act1_values");
            }
            if !quest.category.is_empty() {
                bump(&mut counters, "category");
            }
            if quest.medal_category != 0 {
                bump(&mut counters, "medal_category");
            }
        }
        assert_eq!(
            want["images_total"].as_u64().unwrap() as usize,
            images_total,
            "{relative_file} 이미지 수"
        );
        assert_eq!(
            want["count"].as_u64().unwrap() as usize,
            count,
            "{relative_file} 수"
        );
        assert_eq!(want["errors"], 0, "{relative_file} C# 오류");
        assert_eq!(
            hash_payload(&payload),
            want["sha256"].as_str().unwrap(),
            "{relative_file} 해시"
        );
        for (key, value) in &counters {
            assert_eq!(
                want[key].as_u64().unwrap() as usize,
                *value,
                "{relative_file} {key}"
            );
        }
    }
    assert_eq!(total, expected["total"].as_u64().unwrap() as usize);
    assert_eq!(total, 18_964);
}

#[test]
fn map_models_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("map_models_expected.json");
    let lookup = DataRootLookup::new(&root);
    let files = map_split_files(&root);
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(files.len(), rows.len(), "Map WZ 파일 수");

    let mut total = 0usize;
    for (file, want) in files.iter().zip(rows) {
        let relative_file = relative(&root, file);
        assert_eq!(relative_file, want["file"].as_str().unwrap());
        let mut payload = String::new();
        let mut images_total = 0usize;
        let mut rejected_name = 0usize;
        let mut rejected_samples = Vec::new();
        let mut counters = HashMap::new();
        let mut count = 0usize;
        for (image_name, image) in archive_images(file) {
            images_total += 1;
            let Some(map) =
                MapModel::create_from_node(&image, &[], &image, Some(&lookup as &dyn WzLookup))
            else {
                rejected_name += 1;
                if rejected_samples.len() < 5 {
                    rejected_samples.push(image_name);
                }
                continue;
            };
            payload.push_str(&map_signature(&map));
            payload.push('\u{1e}');
            count += 1;
            total += 1;
            if map.link.is_some() {
                bump(&mut counters, "with_link");
            }
            if map.barrier != 0 {
                bump(&mut counters, "with_barrier");
            }
            if map.has_mini_map {
                bump(&mut counters, "with_mini_map");
            }
            if map.map_mark.is_some() {
                bump(&mut counters, "with_map_mark");
            }
            if map.bgm.is_some() {
                bump(&mut counters, "with_bgm");
            }
            if !map.mobs.is_empty() {
                bump(&mut counters, "with_mobs");
            }
            if !map.npcs.is_empty() {
                bump(&mut counters, "with_npcs");
            }
            if !map.mini_map_npcs.is_empty() {
                bump(&mut counters, "with_mini_map_npcs");
            }
            if !map.mini_map_mobs.is_empty() {
                bump(&mut counters, "with_mini_map_mobs");
            }
            if !map.mini_map_portals.is_empty() {
                bump(&mut counters, "with_mini_map_portals");
            }
            if !map.mini_map_illuminant_clusters.is_empty() {
                bump(&mut counters, "with_illuminant_clusters");
            }
        }
        assert_eq!(
            want["images_total"].as_u64().unwrap() as usize,
            images_total,
            "{relative_file} 이미지 수"
        );
        assert_eq!(
            want["count"].as_u64().unwrap() as usize,
            count,
            "{relative_file} 수"
        );
        assert_eq!(want["errors"], 0, "{relative_file} C# 오류");
        assert_eq!(
            want["rejected_name"].as_u64().unwrap() as usize,
            rejected_name
        );
        assert_eq!(
            want["rejected_samples"],
            serde_json::to_value(&rejected_samples).unwrap()
        );
        assert_eq!(
            hash_payload(&payload),
            want["sha256"].as_str().unwrap(),
            "{relative_file} 해시"
        );
        for (key, value) in &counters {
            assert_eq!(
                want[key].as_u64().unwrap() as usize,
                *value,
                "{relative_file} {key}"
            );
        }
    }
    assert_eq!(total, expected["total"].as_u64().unwrap() as usize);
    assert_eq!(total, 17_469);
}
