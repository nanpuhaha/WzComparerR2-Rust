//! `GearLevelInfo` / `Addition` / `Morph` 최소 조회 명령.
//!
//! 실데이터에 존재하는 모델만 노출한다 (`info/level` 300 이미지,
//! `info/addition` 183 이미지, `Morph` 289 이미지). `GearSealedInfo` 는
//! 실데이터 0건이라 CLI 명령을 두지 않는다 (`docs/parity-inventory.md`).

use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_avatar::chara_node::{child, BitmapOriginRef};
use wz_avatar::{
    gear_model_json, item_model_json, level_fix_flag, parse_additions_from_info, parse_level_node,
    Addition, Gear, GearDeps, GearLevelInfo, Item, Morph,
};
use wz_core::image::Node;
use wz_core::WzArchive;

struct LoadedArchive {
    archive: WzArchive,
    entries: Vec<(String, u64)>,
}

fn open_archive(path: &Path) -> Result<LoadedArchive, Box<dyn std::error::Error>> {
    let archive = WzArchive::open(path)?;
    let tree = archive.read_tree()?;
    let entries = tree
        .root
        .entries
        .iter()
        .filter_map(|entry| Some((entry.name.as_deref()?.to_string(), entry.offset?)))
        .collect();
    Ok(LoadedArchive { archive, entries })
}

fn image_names(loaded: &LoadedArchive, only: Option<&str>) -> Vec<String> {
    match only {
        Some(name) => vec![name.to_string()],
        None => loaded
            .entries
            .iter()
            .map(|(name, _)| name.clone())
            .collect(),
    }
}

fn load_image(loaded: &LoadedArchive, name: &str) -> Result<Node, Box<dyn std::error::Error>> {
    let offset = loaded
        .entries
        .iter()
        .find(|(entry, _)| entry == name)
        .map(|(_, offset)| *offset)
        .ok_or_else(|| format!("이미지를 찾을 수 없습니다: {name}"))?;
    let mut node = loaded.archive.parse_image_at(offset)?;
    node.name = Arc::from(name);
    Ok(node)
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

/// `wz gear-levels <wz> [--image NAME]`.
pub fn cmd_gear_levels(
    wz: &Path,
    image: Option<&str>,
    json_out: bool,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if rows.len() >= limit {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(info) = child(&node, "info") else {
            continue;
        };
        let Some(level_node) = child(info, "level") else {
            continue;
        };
        let levels = parse_level_node(level_node);
        rows.push(json!({
            "image": name,
            "fix_level": level_fix_flag(level_node),
            "levels": levels_json(&levels),
        }));
    }

    if json_out {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    for row in &rows {
        println!("{}", row["image"].as_str().unwrap_or(""));
        for level in row["levels"].as_array().into_iter().flatten() {
            let props = level["bonus_props"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|prop| {
                    format!(
                        "{} {}~{}",
                        prop["name"].as_str().unwrap_or("?"),
                        prop["min"],
                        prop["max"]
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let hs = level["hs"].as_str().unwrap_or("");
            println!(
                "  Lv{} exp={} prob={}/{} {}{}",
                level["level"],
                level["exp"],
                level["prob"],
                level["prob_total"],
                props,
                if hs.is_empty() {
                    String::new()
                } else {
                    format!(" hs={hs}")
                }
            );
        }
    }
    Ok(())
}

/// `wz additions <wz> [--image NAME]`.
pub fn cmd_additions(
    wz: &Path,
    image: Option<&str>,
    json_out: bool,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if rows.len() >= limit {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(info) = child(&node, "info") else {
            continue;
        };
        let Some((hide_desc, additions)) = parse_additions_from_info(info) else {
            continue;
        };
        rows.push(json!({
            "image": name,
            "hide_desc": hide_desc,
            "additions": additions.iter().map(addition_json).collect::<Vec<_>>(),
        }));
    }

    if json_out {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    for row in &rows {
        println!("{}", row["image"].as_str().unwrap_or(""));
        for addition in row["additions"].as_array().into_iter().flatten() {
            let props = addition["props"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|pair| format!("{}={}", pair[0].as_str().unwrap_or(""), pair[1]))
                .collect::<Vec<_>>()
                .join(" ");
            println!(
                "  {} [{}] {}{}",
                addition["type"].as_str().unwrap_or("?"),
                props,
                addition["con_string"].as_str().unwrap_or(""),
                addition["prop_string"].as_str().unwrap_or("")
            );
        }
    }
    Ok(())
}

/// `wz morphs <Morph_NNN.wz> [--image NAME]`.
pub fn cmd_morphs(
    wz: &Path,
    image: Option<&str>,
    json_out: bool,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if rows.len() >= limit {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(morph) = Morph::create_from_node(&node) else {
            continue;
        };
        rows.push(json!({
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

    if json_out {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    for row in &rows {
        let default = &row["default"];
        println!(
            "{} id={} speed={} jump={} swim={} fs={} png={}x{} origin=({},{})",
            row["image"].as_str().unwrap_or(""),
            row["id"],
            row["speed"],
            row["jump"],
            row["swim"],
            row["fs"],
            default["width"],
            default["height"],
            default["origin_x"],
            default["origin_y"],
        );
    }
    Ok(())
}

/// `Item.CreateFromNode` 후보 — 이미지가 단일 아이템(Pet)인지, 하위
/// 노드가 아이템들인지 판별한다. 반환값은 `(노드, UOL 기준 경로)`.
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

/// `wz items-model <wz> [--image NAME] [--limit N]` — `Item` 모델 JSON.
///
/// 이름이 비슷한 `wz item-tooltip`(문자열/속성 태그)과 달리 이 명령은
/// `Item.CreateFromNode` 의 **모델 필드 전부**를 낸다. 출력은 항상 JSON 이다.
pub fn cmd_items_model(
    wz: &Path,
    image: Option<&str>,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let mut remaining = limit;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if remaining == 0 {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let mut items = Vec::new();
        for (item_node, base) in item_candidates(&node, &name) {
            if remaining == 0 {
                break;
            }
            let Some(item) = Item::create_from_node(&node, &base, item_node) else {
                continue;
            };
            items.push(item_model_json(&item));
            remaining -= 1;
        }
        if !items.is_empty() {
            rows.push(json!({ "image": name, "items": items }));
        }
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

/// WZ 경로에서 위로 올라가 `Item`/`Etc` 가 있는 데이터 루트를 찾는다.
fn find_data_root(wz: &Path) -> Option<std::path::PathBuf> {
    wz.ancestors().skip(1).find_map(|dir| {
        (dir.join("Item").is_dir() && dir.join("Etc").is_dir()).then(|| dir.to_path_buf())
    })
}

/// `wz gear-model <wz> [--image NAME] [--limit N]` — `Gear` 모델 JSON.
///
/// `Gear.CreateFromNode` 의 **모델 필드 전부**를 낸다. `findNode` 로 찾던
/// `ItemOption.img`/`KarmaScissor_WZ2.img`/`0380.img` 는 WZ 경로의 데이터
/// 루트에서 자동으로 읽는다 (없으면 그 분기를 건너뛴다).
pub fn cmd_gear_model(
    wz: &Path,
    image: Option<&str>,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let data_root = find_data_root(wz);
    let deps = data_root.as_deref().map(GearDeps::load).unwrap_or_default();
    let destiny = data_root
        .as_deref()
        .map(wz_avatar::load_destiny_weapons)
        .unwrap_or_default();
    let astra = data_root
        .as_deref()
        .map(wz_avatar::load_astra_sub_weapons)
        .unwrap_or_default();
    let mut remaining = limit;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if remaining == 0 {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(gear) = Gear::create_from_node(&node, &[], &node, &deps) else {
            continue;
        };
        rows.push(json!({
            "image": name,
            "gear": gear_model_json(&gear, &destiny, &astra),
        }));
        remaining -= 1;
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

/// WZ 경로에서 위로 올라가 `Mob`/`Npc`/`Skill` 이 있는 데이터 루트를 찾는다.
fn find_chara_data_root(wz: &Path) -> Option<std::path::PathBuf> {
    wz.ancestors().skip(1).find_map(|dir| {
        (dir.join("Mob").is_dir() && dir.join("Npc").is_dir() && dir.join("Skill").is_dir())
            .then(|| dir.to_path_buf())
    })
}

/// `wz mob-model <wz> [--image NAME] [--limit N]` — `Mob` 모델 JSON.
pub fn cmd_mob_model(
    wz: &Path,
    image: Option<&str>,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let lookup = find_chara_data_root(wz).map(wz_avatar::DataRootLookup::new);
    let mut remaining = limit;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if remaining == 0 {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(mob) = wz_avatar::Mob::create_from_node(
            &node,
            &[],
            &node,
            lookup
                .as_ref()
                .map(|lookup| lookup as &dyn wz_avatar::WzLookup),
        ) else {
            continue;
        };
        rows.push(json!({
            "image": name,
            "mob": wz_avatar::mob_model_json(&mob),
        }));
        remaining -= 1;
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

/// `wz npc-model <wz> [--image NAME] [--limit N]` — `Npc` 모델 JSON.
pub fn cmd_npc_model(
    wz: &Path,
    image: Option<&str>,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let lookup = find_chara_data_root(wz).map(wz_avatar::DataRootLookup::new);
    let mut remaining = limit;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if remaining == 0 {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(npc) = wz_avatar::Npc::create_from_node(
            &node,
            &[],
            &node,
            lookup
                .as_ref()
                .map(|lookup| lookup as &dyn wz_avatar::WzLookup),
        ) else {
            continue;
        };
        rows.push(json!({
            "image": name,
            "npc": wz_avatar::npc_model_json(&npc),
        }));
        remaining -= 1;
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

/// `wz skill-model <wz> [--image NAME] [--limit N]` — `Skill` 모델 JSON.
///
/// WZ 이미지(`100.img` 등)의 `skill/<id>` 노드를 모두 낸다.
pub fn cmd_skill_model(
    wz: &Path,
    image: Option<&str>,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let mut remaining = limit;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if remaining == 0 {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(skill_root) = child(&node, "skill") else {
            continue;
        };
        let mut skills = Vec::new();
        for skill_node in skill_root.object_children() {
            if remaining == 0 {
                break;
            }
            let base = vec!["skill".to_string(), skill_node.name.to_string()];
            let Some(skill) = wz_avatar::Skill::create_from_node(&node, &base, skill_node) else {
                continue;
            };
            skills.push(wz_avatar::skill_model_json(&skill));
            remaining -= 1;
        }
        if !skills.is_empty() {
            rows.push(json!({ "image": name, "skills": skills }));
        }
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

/// `wz recipe-model <wz> [--image NAME] [--limit N]` — `Recipe` 모델 JSON.
pub fn cmd_recipe_model(
    wz: &Path,
    image: Option<&str>,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let mut remaining = limit;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if remaining == 0 {
            break;
        }
        let node = load_image(&loaded, &name)?;
        for recipe_node in node.object_children() {
            if remaining == 0 {
                break;
            }
            let Some(recipe) = wz_avatar::Recipe::create_from_node(recipe_node) else {
                continue;
            };
            rows.push(json!({
                "image": name,
                "recipe": wz_avatar::recipe_model_json(&recipe),
            }));
            remaining -= 1;
        }
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}
