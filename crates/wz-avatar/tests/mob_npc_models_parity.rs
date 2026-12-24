//! CharaSim `Mob`/`Npc`/`Skill`/`Recipe` 모델을 실제 C# 실행 결과와 대조한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `mobmodels`/`npcmodels`/`skillmodels`/
//! `mobfixture`/`skillfixture`/`recipemodels` 모드로 캡처했다.
//!
//! # 아이콘/프레임
//!
//! 원본은 GDI `BitmapOrigin` 이다. macOS 하네스는 프레임/아이콘 노드 값을
//! 잠시 비워 픽셀 디코드만 건너뛰고 UOL/`_outlink` 해석 후 PNG
//! 존재/크기/origin 을 따로 덤프한다. Rust 쪽도 같은 값만 비교한다
//! (의도된 차이, `docs/parity-inventory.md`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use sha2::{Digest, Sha256};
use wz_avatar::chara_node::{child, BitmapOriginRef};
use wz_avatar::{
    mob_model_json, npc_model_json, recipe_model_json, skill_model_json, DataRootLookup, Mob, Npc,
    Recipe, Skill, WzLookup,
};
use wz_core::image::{ImageValue, Node, PngRef, Vec2};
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

// ── 서명 helpers ───────────────────────────────────────────────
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

fn mob_signature(mob: &Mob) -> String {
    let mut out = String::new();
    push_value(&mut out, i64::from(mob.id));
    push_value(&mut out, i64::from(mob.level));
    push_nullable_text(&mut out, mob.default_hp.as_deref());
    push_nullable_text(&mut out, mob.default_mp.as_deref());
    push_nullable_text(&mut out, mob.final_max_hp.as_deref());
    push_nullable_text(&mut out, mob.final_max_mp.as_deref());
    push_value(&mut out, mob.max_hp);
    push_value(&mut out, mob.max_mp);
    push_value(&mut out, i64::from(mob.hp_recovery));
    push_value(&mut out, i64::from(mob.mp_recovery));
    push_value(&mut out, i64::from(mob.speed.unwrap_or(-1)));
    push_value(&mut out, i64::from(mob.fly_speed.unwrap_or(-1)));
    push_value(&mut out, i64::from(mob.pa_damage));
    push_value(&mut out, i64::from(mob.ma_damage));
    push_value(&mut out, i64::from(mob.pd_damage));
    push_value(&mut out, i64::from(mob.md_damage));
    push_value(&mut out, i64::from(mob.pd_rate));
    push_value(&mut out, i64::from(mob.md_rate));
    push_value(&mut out, i64::from(mob.acc));
    push_value(&mut out, i64::from(mob.eva));
    push_value(&mut out, i64::from(mob.pushed));
    push_value(&mut out, i64::from(mob.exp));
    push_value(&mut out, i64::from(mob.boss));
    push_value(&mut out, i64::from(mob.undead));
    push_value(&mut out, i64::from(mob.category));
    push_value(&mut out, i64::from(mob.first_attack));
    push_value(&mut out, i64::from(mob.body_attack));
    push_value(&mut out, i64::from(mob.remove_after));
    push_value(&mut out, i64::from(mob.damaged_by_mob));
    push_value(&mut out, i64::from(mob.invincible));
    push_value(&mut out, i64::from(mob.not_attack));
    push_value(&mut out, i64::from(mob.fixed_damage));
    push_nullable_text(&mut out, mob.elem_attr.string_value.as_deref());
    push_value(&mut out, i64::from(mob.elem_attr.i));
    push_value(&mut out, i64::from(mob.elem_attr.l));
    push_value(&mut out, i64::from(mob.elem_attr.f));
    push_value(&mut out, i64::from(mob.elem_attr.s));
    push_value(&mut out, i64::from(mob.elem_attr.h));
    push_value(&mut out, i64::from(mob.elem_attr.d));
    push_value(&mut out, i64::from(mob.elem_attr.p));
    push_value(&mut out, i64::from(mob.link.unwrap_or(-1)));
    push_value(&mut out, i64::from(mob.skeleton));
    push_value(&mut out, i64::from(mob.json_load));
    push_value(&mut out, mob.revive.len() as i64);
    for id in &mob.revive {
        push_value(&mut out, i64::from(*id));
    }
    push_value(&mut out, i64::from(mob.is_avatar_look));
    push_origin(&mut out, &mob.default_frame);
    out
}

fn npc_signature(npc: &Npc) -> String {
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

fn skill_signature(skill: &Skill) -> String {
    let mut out = String::new();
    push_value(&mut out, i64::from(skill.skill_id));
    push_value(&mut out, i64::from(skill.level));
    push_value(&mut out, i64::from(skill.comparison_level));
    push_value(&mut out, i64::from(skill.per_job_index));
    push_value(&mut out, i64::from(skill.hyper_value));
    push_value(&mut out, i64::from(skill.hyper_stat));
    push_value(&mut out, i64::from(skill.invisible));
    push_value(&mut out, i64::from(skill.combat_orders));
    push_value(&mut out, i64::from(skill.not_removed));
    push_value(&mut out, i64::from(skill.v_skill));
    push_value(&mut out, i64::from(skill.v_skill_value));
    push_value(&mut out, i64::from(skill.origin));
    push_value(&mut out, i64::from(skill.ascent));
    push_value(&mut out, i64::from(skill.time_limited));
    push_value(
        &mut out,
        if skill.relation_skill.is_some() {
            1
        } else {
            -1
        },
    );
    if let Some((id, period)) = skill.relation_skill {
        push_value(&mut out, i64::from(id));
        push_value(&mut out, i64::from(period));
    }
    push_value(&mut out, i64::from(skill.is_pet_auto_buff));
    push_value(&mut out, i64::from(skill.is_sequence_on));
    push_value(&mut out, i64::from(skill.disable_next_level_info));
    push_value(&mut out, i64::from(skill.master_level));
    push_value(&mut out, i64::from(skill.req_level));
    push_value(&mut out, i64::from(skill.req_amount));
    push_value(&mut out, i64::from(skill.add_attack_tooltip_desc_skill));
    push_value(&mut out, i64::from(skill.assist_skill_link));
    push_value(&mut out, i64::from(skill.vehicle_id));
    push_value(&mut out, i64::from(skill.block_in_boss_fieldset));
    push_value(&mut out, i64::from(skill.pre_bb_skill));
    push_value(&mut out, i64::from(skill.max_level()));
    for (key, value) in &skill.common {
        push_field(&mut out, key);
        push_field(&mut out, value);
    }
    out.push('\u{1e}');
    for (key, value) in &skill.pvp_common {
        push_field(&mut out, key);
        push_field(&mut out, value);
    }
    out.push('\u{1e}');
    push_value(&mut out, skill.level_common.len() as i64);
    for level in &skill.level_common {
        for (key, value) in level {
            push_field(&mut out, key);
            push_field(&mut out, value);
        }
        out.push('\u{1e}');
    }
    for (job, info) in &skill.per_job_attack_info {
        push_value(&mut out, i64::from(*job));
        for (key, value) in info {
            push_field(&mut out, key);
            push_field(&mut out, value);
        }
        out.push('\u{1e}');
    }
    for (key, value) in &skill.lt {
        push_field(&mut out, key);
        push_value(&mut out, i64::from(value.0));
        push_value(&mut out, i64::from(value.1));
    }
    out.push('\u{1e}');
    for (key, value) in &skill.rb {
        push_field(&mut out, key);
        push_value(&mut out, i64::from(value.0));
        push_value(&mut out, i64::from(value.1));
    }
    out.push('\u{1e}');
    for (id, level) in &skill.req_skill {
        push_value(&mut out, i64::from(*id));
        push_value(&mut out, i64::from(*level));
    }
    out.push('\u{1e}');
    for action in &skill.action {
        push_field(&mut out, action.as_deref().unwrap_or("\u{1}null"));
    }
    out.push('\u{1e}');
    push_origin(&mut out, &skill.icon);
    push_origin(&mut out, &skill.icon_mouse_over);
    push_origin(&mut out, &skill.icon_disabled);
    out
}

fn recipe_signature(recipe: &Recipe) -> String {
    let mut out = String::new();
    push_value(&mut out, i64::from(recipe.recipe_id));
    push_value(&mut out, i64::from(recipe.main_target_item_id()));
    push_value(&mut out, recipe.target_items.len() as i64);
    for item in &recipe.target_items {
        push_value(&mut out, i64::from(item.item_id));
        push_value(&mut out, i64::from(item.count));
        push_value(&mut out, i64::from(item.prob_weight));
    }
    push_value(&mut out, recipe.recipe_items.len() as i64);
    for item in &recipe.recipe_items {
        push_value(&mut out, i64::from(item.item_id));
        push_value(&mut out, i64::from(item.count));
    }
    for (prop, value) in &recipe.props {
        push_value(&mut out, i64::from(prop.code()));
        push_value(&mut out, i64::from(*value));
    }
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
fn mob_models_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("mob_models_expected.json");
    let lookup = DataRootLookup::new(&root);
    let files = split_files(&root.join("Mob"));
    let rows = expected["rows"].as_array().unwrap();
    // 경로 정렬 순서는 OS 마다 다르므로 행은 `file` 값으로 찾는다.
    let by_file: HashMap<&str, &Value> = rows
        .iter()
        .map(|row| (row["file"].as_str().unwrap(), row))
        .collect();
    assert_eq!(by_file.len(), rows.len(), "fixture 에 중복 file 키");
    assert_eq!(files.len(), by_file.len(), "Mob WZ 파일 수");

    let mut total = 0usize;
    for file in &files {
        let relative_file = relative(&root, file);
        let want = *by_file
            .get(relative_file.as_str())
            .unwrap_or_else(|| panic!("{relative_file}: fixture 에 없는 파일"));
        let mut payload = String::new();
        let mut images_total = 0usize;
        let mut rejected_name = 0usize;
        let mut rejected_samples = Vec::new();
        let mut counters = HashMap::new();
        let mut count = 0usize;
        for (image_name, image) in archive_images(file) {
            images_total += 1;
            let Some(mob) =
                Mob::create_from_node(&image, &[], &image, Some(&lookup as &dyn WzLookup))
            else {
                rejected_name += 1;
                if rejected_samples.len() < 5 {
                    rejected_samples.push(image_name);
                }
                continue;
            };
            payload.push_str(&mob_signature(&mob));
            payload.push('\u{1e}');
            count += 1;
            total += 1;
            if mob.level != 0 {
                bump(&mut counters, "with_level");
            }
            if mob.elem_attr.string_value.is_some() {
                bump(&mut counters, "with_elem_attr");
            }
            if !mob.revive.is_empty() {
                bump(&mut counters, "with_revive");
            }
            if mob.link.is_some() {
                bump(&mut counters, "with_link");
            }
            if mob.is_avatar_look {
                bump(&mut counters, "with_avatar_look");
            }
            if mob.speed.is_some() {
                bump(&mut counters, "with_speed");
            }
            if mob.fly_speed.is_some() {
                bump(&mut counters, "with_fly_speed");
            }
            if mob.boss {
                bump(&mut counters, "with_boss");
            }
            if mob.undead {
                bump(&mut counters, "with_undead");
            }
            if mob.default_frame.png.is_some() {
                bump(&mut counters, "with_default");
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
}

#[test]
fn npc_models_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("npc_models_expected.json");
    let lookup = DataRootLookup::new(&root);
    let files = split_files(&root.join("Npc"))
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("Npc_"))
        })
        .collect::<Vec<_>>();
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(files.len(), rows.len(), "Npc WZ 파일 수");

    let mut total = 0usize;
    for (file, want) in files.iter().zip(rows) {
        let relative_file = relative(&root, file);
        assert_eq!(relative_file, want["file"].as_str().unwrap());
        let mut payload = String::new();
        let mut images_total = 0usize;
        let mut rejected_name = 0usize;
        let mut counters = HashMap::new();
        let mut count = 0usize;
        for (image_name, image) in archive_images(file) {
            images_total += 1;
            let Some(npc) =
                Npc::create_from_node(&image, &[], &image, Some(&lookup as &dyn WzLookup))
            else {
                rejected_name += 1;
                let _ = image_name;
                continue;
            };
            payload.push_str(&npc_signature(&npc));
            payload.push('\u{1e}');
            count += 1;
            total += 1;
            if npc.shop {
                bump(&mut counters, "with_shop");
            }
            if npc.link.is_some() {
                bump(&mut counters, "with_link");
            }
            if npc.is_component_npc {
                bump(&mut counters, "with_component");
            }
            if npc.default_frame.png.is_some() {
                bump(&mut counters, "with_default");
            }
            let has_content = npc.illustration2_base.is_some()
                || npc
                    .illustration2_bitmaps
                    .iter()
                    .any(|item| item.frame.png.is_some());
            if has_content {
                bump(&mut counters, "with_illustration2");
            }
            if npc.illustration2_bitmaps.iter().any(|item| item.combined) {
                bump(&mut counters, "with_combined");
            }
            if npc.illustration2_bitmaps.len() > 1 {
                bump(&mut counters, "with_multi");
            }
        }
        assert_eq!(
            want["images_total"].as_u64().unwrap() as usize,
            images_total,
            "{relative_file} 이미지 수"
        );
        assert_eq!(want["count"].as_u64().unwrap() as usize, count);
        assert_eq!(want["errors"], 0);
        assert_eq!(
            want["rejected_name"].as_u64().unwrap() as usize,
            rejected_name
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
}

#[test]
fn skill_models_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("skill_models_expected.json");
    let files = split_files(&root.join("Skill"));
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(files.len(), rows.len(), "Skill WZ 파일 수");

    let mut total = 0usize;
    for (file, want) in files.iter().zip(rows) {
        let relative_file = relative(&root, file);
        assert_eq!(relative_file, want["file"].as_str().unwrap());
        let mut payload = String::new();
        let mut images_total = 0usize;
        let mut without_skill_root = 0usize;
        let mut counters = HashMap::new();
        let mut count = 0usize;
        for (_image_name, image) in archive_images(file) {
            images_total += 1;
            let Some(skill_root) = child(&image, "skill") else {
                without_skill_root += 1;
                continue;
            };
            for skill_node in skill_root.object_children() {
                let base = vec!["skill".to_string(), skill_node.name.to_string()];
                let Some(skill) = Skill::create_from_node(&image, &base, skill_node) else {
                    continue;
                };
                payload.push_str(&skill_signature(&skill));
                payload.push('\u{1e}');
                count += 1;
                total += 1;
                if !skill.common.is_empty() {
                    bump(&mut counters, "with_common");
                }
                if !skill.pvp_common.is_empty() {
                    bump(&mut counters, "with_pvp_common");
                }
                if !skill.level_common.is_empty() {
                    bump(&mut counters, "with_level");
                }
                if !skill.per_job_attack_info.is_empty() {
                    bump(&mut counters, "with_attack_info");
                }
                if !skill.lt.is_empty() {
                    bump(&mut counters, "with_lt");
                }
                if !skill.rb.is_empty() {
                    bump(&mut counters, "with_rb");
                }
                if !skill.req_skill.is_empty() {
                    bump(&mut counters, "with_req_skill");
                }
                if !skill.action.is_empty() {
                    bump(&mut counters, "with_action");
                }
                if skill.relation_skill.is_some() {
                    bump(&mut counters, "with_relation_skill");
                }
                if skill.hyper_value != 0 {
                    bump(&mut counters, "with_hyper");
                }
                if skill.v_skill {
                    bump(&mut counters, "with_v_skill");
                }
                if skill.master_level != 0 {
                    bump(&mut counters, "with_master_level");
                }
                if skill.icon.png.is_some() {
                    bump(&mut counters, "with_icon");
                }
                if skill.pre_bb_skill {
                    bump(&mut counters, "with_pre_bb");
                }
            }
        }
        assert_eq!(
            want["images_total"].as_u64().unwrap() as usize,
            images_total,
            "{relative_file} 이미지 수"
        );
        assert_eq!(
            want["without_skill_root"].as_u64().unwrap() as usize,
            without_skill_root
        );
        assert_eq!(want["count"].as_u64().unwrap() as usize, count);
        assert_eq!(want["errors"], 0);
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
}

// ── 합성 fixture (실데이터에 없는 분기) ─────────────────────────
fn build_node(value: &Value) -> Node {
    let mut node = Node::new(value["name"].as_str().unwrap());
    if let Some(spec) = value.get("value") {
        node.value = Some(if let Some(v) = spec.get("Int") {
            ImageValue::Int(v.as_i64().unwrap() as i32)
        } else if let Some(v) = spec.get("Long") {
            ImageValue::Long(v.as_i64().unwrap())
        } else if let Some(v) = spec.get("Bool") {
            ImageValue::Bool(v.as_bool().unwrap())
        } else if let Some(v) = spec.get("Str") {
            ImageValue::Str(Arc::from(v.as_str().unwrap()))
        } else if let Some(v) = spec.get("Vector") {
            ImageValue::Vector(Vec2 {
                x: v[0].as_i64().unwrap() as i32,
                y: v[1].as_i64().unwrap() as i32,
            })
        } else if let Some(v) = spec.get("Png") {
            ImageValue::Png(PngRef {
                width: v[0].as_i64().unwrap() as i32,
                height: v[1].as_i64().unwrap() as i32,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 1,
                offset: 0,
                sub_property: None,
            })
        } else {
            panic!("지원하지 않는 fixture 값: {spec}");
        });
    }
    if let Some(children) = value.get("children").and_then(Value::as_array) {
        node.children = children.iter().map(build_node).collect();
    }
    node
}

#[test]
fn mob_fixture_matches_csharp() {
    let input = fixture("mob_input.json");
    let expected = fixture("mob_fixture_expected.json");
    let mut payload = String::new();
    let rows = expected["rows"].as_array().unwrap();
    let input_nodes = input["nodes"].as_array().unwrap();
    let mut index = 0;
    for value in input_nodes {
        let node = build_node(value);
        let Some(mob) = Mob::create_from_node(&node, &[], &node, None) else {
            continue;
        };
        let want = &rows[index];
        assert_eq!(node.name.as_ref(), want["node"].as_str().unwrap());
        assert_eq!(mob_model_json(&mob), want["row"], "{}", node.name);
        assert_eq!(mob_signature(&mob), want["signature"].as_str().unwrap());
        payload.push_str(&mob_signature(&mob));
        payload.push('\u{1e}');
        index += 1;
    }
    assert_eq!(index, rows.len());
    assert_eq!(hash_payload(&payload), expected["sha256"].as_str().unwrap());
}

#[test]
fn skill_fixture_matches_csharp() {
    let input = fixture("skill_input.json");
    let expected = fixture("skill_fixture_expected.json");
    let mut payload = String::new();
    let rows = expected["rows"].as_array().unwrap();
    let mut index = 0;
    for value in input["nodes"].as_array().unwrap() {
        let node = build_node(value);
        let Some(skill) = Skill::create_from_node(&node, &[], &node) else {
            continue;
        };
        let want = &rows[index];
        assert_eq!(node.name.as_ref(), want["node"].as_str().unwrap());
        assert_eq!(skill_model_json(&skill), want["row"], "{}", node.name);
        assert_eq!(skill_signature(&skill), want["signature"].as_str().unwrap());
        payload.push_str(&skill_signature(&skill));
        payload.push('\u{1e}');
        index += 1;
    }
    assert_eq!(index, rows.len());
    assert_eq!(hash_payload(&payload), expected["sha256"].as_str().unwrap());
}

#[test]
fn recipe_fixture_matches_csharp() {
    let input = fixture("recipe_input.json");
    let expected = fixture("recipe_expected.json");
    let mut payload = String::new();
    let rows = expected["rows"].as_array().unwrap();
    let mut index = 0;
    for value in input["nodes"].as_array().unwrap() {
        let node = build_node(value);
        let Some(recipe) = Recipe::create_from_node(&node) else {
            continue;
        };
        let want = &rows[index];
        assert_eq!(node.name.as_ref(), want["node"].as_str().unwrap());
        assert_eq!(recipe_model_json(&recipe), want["row"], "{}", node.name);
        payload.push_str(&recipe_signature(&recipe));
        payload.push('\u{1e}');
        index += 1;
    }
    assert_eq!(index, rows.len());
    assert_eq!(hash_payload(&payload), expected["sha256"].as_str().unwrap());
}

fn load_image(root: &Path, file: &str, image_name: &str) -> Node {
    let path = root.join(file);
    archive_images(&path)
        .into_iter()
        .find(|(name, _)| name == image_name)
        .unwrap_or_else(|| panic!("{file}/{image_name} 을 찾지 못했습니다"))
        .1
}

#[test]
fn mob_model_rows_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("mob_models_expected.json");
    let lookup = DataRootLookup::new(&root);
    for image in expected["images"].as_array().unwrap() {
        let file = image["file"].as_str().unwrap();
        let name = image["image"].as_str().unwrap();
        let node = load_image(&root, file, name);
        let mob = Mob::create_from_node(&node, &[], &node, Some(&lookup as &dyn WzLookup))
            .unwrap_or_else(|| panic!("{file}/{name}"));
        assert_eq!(mob_model_json(&mob), image["rows"][0], "{file}/{name}");
    }
    for feature in expected["features"].as_array().unwrap() {
        let file = feature["file"].as_str().unwrap();
        let name = feature["image"].as_str().unwrap();
        let node = load_image(&root, file, name);
        let mob = Mob::create_from_node(&node, &[], &node, Some(&lookup as &dyn WzLookup))
            .unwrap_or_else(|| panic!("{file}/{name}"));
        assert_eq!(
            mob_model_json(&mob),
            feature["row"],
            "{}",
            feature["feature"]
        );
    }
}

#[test]
fn npc_model_rows_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("npc_models_expected.json");
    let lookup = DataRootLookup::new(&root);
    for image in expected["images"].as_array().unwrap() {
        let file = image["file"].as_str().unwrap();
        let name = image["image"].as_str().unwrap();
        let node = load_image(&root, file, name);
        let npc = Npc::create_from_node(&node, &[], &node, Some(&lookup as &dyn WzLookup))
            .unwrap_or_else(|| panic!("{file}/{name}"));
        assert_eq!(npc_model_json(&npc), image["rows"][0], "{file}/{name}");
    }
    for feature in expected["features"].as_array().unwrap() {
        let file = feature["file"].as_str().unwrap();
        let name = feature["image"].as_str().unwrap();
        let node = load_image(&root, file, name);
        let npc = Npc::create_from_node(&node, &[], &node, Some(&lookup as &dyn WzLookup))
            .unwrap_or_else(|| panic!("{file}/{name}"));
        assert_eq!(
            npc_model_json(&npc),
            feature["row"],
            "{}",
            feature["feature"]
        );
    }
}

fn skill_from_image(image: &Node, skill_id: &str) -> Option<Skill> {
    let skill_root = child(image, "skill")?;
    let target = skill_id.trim().parse::<i32>().ok()?;
    let node = skill_root
        .object_children()
        .iter()
        .find(|node| node.name.trim().parse::<i32>().ok() == Some(target))?;
    let base = vec!["skill".to_string(), node.name.to_string()];
    Skill::create_from_node(image, &base, node)
}

#[test]
fn skill_model_rows_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("skill_models_expected.json");
    for image in expected["images"].as_array().unwrap() {
        let file = image["file"].as_str().unwrap();
        let name = image["image"].as_str().unwrap();
        let node = load_image(&root, file, name);
        let rows = image["rows"].as_array().unwrap();
        for want in rows {
            let id = want["id"].as_i64().unwrap().to_string();
            let skill =
                skill_from_image(&node, &id).unwrap_or_else(|| panic!("{file}/{name}/{id}"));
            assert_eq!(skill_model_json(&skill), *want, "{file}/{name}/{id}");
        }
    }
    for feature in expected["features"].as_array().unwrap() {
        let file = feature["file"].as_str().unwrap();
        let name = feature["image"].as_str().unwrap();
        let id = feature["row"]["id"].as_i64().unwrap().to_string();
        let node = load_image(&root, file, name);
        let skill = skill_from_image(&node, &id)
            .unwrap_or_else(|| panic!("{}: {file}/{name}/{id}", feature["feature"]));
        assert_eq!(
            skill_model_json(&skill),
            feature["row"],
            "{}",
            feature["feature"]
        );
    }
}
