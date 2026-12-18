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
use wz_db::gear_prop::GearPropType;

pub(crate) struct LoadedArchive {
    archive: WzArchive,
    entries: Vec<(String, u64)>,
}

impl LoadedArchive {
    pub(crate) fn entries_slice(&self) -> &[(String, u64)] {
        &self.entries
    }
}

fn collect_block_images(
    block: &wz_core::dirtree::DirBlock,
    blocks: &[wz_core::dirtree::DirBlock],
    cursor: &mut usize,
    prefix: &str,
    out: &mut Vec<(String, u64)>,
) {
    for entry in &block.entries {
        let Some(name) = entry.name.as_deref() else {
            continue;
        };
        let full = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}/{name}")
        };
        if entry.node_type == wz_core::dirtree::node_type::DIRECTORY {
            if let Some(sub) = blocks.get(*cursor) {
                *cursor += 1;
                collect_block_images(sub, blocks, cursor, &full, out);
            }
        } else if let Some(offset) = entry.offset {
            out.push((full, offset));
        }
    }
}

pub(crate) fn open_archive(path: &Path) -> Result<LoadedArchive, Box<dyn std::error::Error>> {
    let archive = WzArchive::open(path)?;
    let tree = archive.read_tree()?;
    let mut entries = Vec::new();
    let mut cursor = 0usize;
    collect_block_images(&tree.root, &tree.blocks, &mut cursor, "", &mut entries);
    Ok(LoadedArchive { archive, entries })
}

pub(crate) fn image_names(loaded: &LoadedArchive, only: Option<&str>) -> Vec<String> {
    match only {
        Some(name) => vec![name.to_string()],
        None => loaded
            .entries
            .iter()
            .map(|(name, _)| name.clone())
            .collect(),
    }
}

pub(crate) fn load_image(
    loaded: &LoadedArchive,
    name: &str,
) -> Result<Node, Box<dyn std::error::Error>> {
    let offset = loaded
        .entries
        .iter()
        .find(|(entry, _)| entry == name || entry.rsplit('/').next() == Some(name))
        .map(|(_, offset)| *offset)
        .ok_or_else(|| format!("이미지를 찾을 수 없습니다: {name}"))?;
    let mut node = loaded.archive.parse_image_at(offset)?;
    node.name = Arc::from(name.rsplit('/').next().unwrap_or(name));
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

/// `wz gear-upgrade <wz> <scroll-wz> <scroll-image> <scroll-id>` —
/// 실제 스크롤을 적용한 `Gear.Upgrade` 결과.
///
/// `--combine` 을 주면 `Gear.CombineProperties` 결과도 함께 낸다. 스크롤의
/// `info` 노드는 `Gear.Upgrade` 가 그대로 순회하므로 여기서 UOL 만 해석한다.
#[allow(clippy::too_many_arguments)]
pub fn cmd_gear_upgrade(
    wz: &Path,
    scroll_wz: &Path,
    scroll_image: &str,
    scroll_id: i32,
    gear_image: Option<&str>,
    count: i32,
    combine: bool,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let rows = gear_upgrade_rows(
        wz,
        scroll_wz,
        scroll_image,
        scroll_id,
        gear_image,
        count,
        combine,
        limit,
    )?;
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn gear_upgrade_rows(
    wz: &Path,
    scroll_wz: &Path,
    scroll_image: &str,
    scroll_id: i32,
    gear_image: Option<&str>,
    count: i32,
    combine: bool,
    limit: usize,
) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let data_root = find_data_root(wz);
    let deps = data_root.as_deref().map(GearDeps::load).unwrap_or_default();

    // 스크롤 아이템 → `info` 노드 (UOL 해석).
    let scroll_loaded = open_archive(scroll_wz)?;
    let scroll_root = load_image(&scroll_loaded, scroll_image)?;
    let item = scroll_root
        .object_children()
        .iter()
        .find(|node| node.name.trim().parse::<i32>() == Ok(scroll_id))
        .ok_or_else(|| format!("{scroll_image} 에 {scroll_id} 가 없습니다"))?;
    let info = child(item, "info").ok_or_else(|| format!("{scroll_id} 에 info 가 없습니다"))?;
    let base = [
        scroll_image.to_string(),
        scroll_id.to_string(),
        "info".to_string(),
    ];
    let (scroll_info, _) = wz_avatar::chara_node::resolve_node_path(&scroll_root, &base, info)
        .ok_or_else(|| format!("{scroll_id}/info UOL 을 해석할 수 없습니다"))?;

    let mut remaining = limit;
    let mut rows = Vec::new();
    for name in image_names(&loaded, gear_image) {
        if remaining == 0 {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(mut gear) = Gear::create_from_node(&node, &[], &node, &deps) else {
            continue;
        };
        let standard = gear.standard_props.clone();
        gear.upgrade(scroll_info, count);
        let tuc = gear.props.get(&GearPropType(200)).copied();
        let mut row = json!({
            "image": name,
            "id": gear.item_id,
            "count": count,
            "scroll_up": gear.scroll_up,
            "tuc": tuc,
            "props": gear.props.iter()
                .map(|(prop, value)| json!([prop.name().unwrap_or(""), prop.value(), value]))
                .collect::<Vec<_>>(),
        });
        if combine {
            row["combined"] = json!(wz_avatar::combine_properties(&gear.props)
                .iter()
                .map(|(prop, value)| json!([prop.name().unwrap_or(""), prop.value(), value]))
                .collect::<Vec<_>>());
        }
        if standard.is_some() {
            row["standard_props_len"] = json!(standard.as_ref().map(|props| props.len()));
        }
        rows.push(row);
        remaining -= 1;
    }
    Ok(rows)
}

/// WZ 경로에서 위로 올라가 `Mob`/`Npc`/`Skill` 이 있는 데이터 루트를 찾는다.
pub(crate) fn find_chara_data_root(wz: &Path) -> Option<std::path::PathBuf> {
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

/// `wz quest-model <wz> [--image NAME] [--limit N]` — `Quest` 모델 JSON.
pub fn cmd_quest_model(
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
        let Some(quest) = wz_avatar::Quest::create_from_node(
            &node,
            &[],
            &node,
            lookup
                .as_ref()
                .map(|lookup| lookup as &dyn wz_avatar::WzLookup),
            None,
        ) else {
            continue;
        };
        rows.push(json!({
            "image": name,
            "quest": wz_avatar::quest_model_json(&quest),
        }));
        remaining -= 1;
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

/// `wz map-model <wz> [--image NAME] [--limit N]` — `Map` 모델 JSON.
pub fn cmd_map_model(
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
        let Some(map) = wz_avatar::MapModel::create_from_node(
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
            "map": wz_avatar::map_model_json(&map),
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

#[cfg(test)]
mod gear_upgrade_tests {
    use serde_json::Value;

    /// 실제 장비 + 실제 스크롤 스모크. 수치의 정본은
    /// `crates/wz-avatar/tests/gear_ops_parity.rs` 다.
    #[test]
    fn real_gear_upgrade_applies_scroll_and_tuc() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let gear_wz = root.join("Character/Accessory/Accessory_000.wz");
        let scroll_wz = root.join("Item/Consume/Consume_000.wz");
        if !gear_wz.exists() || !scroll_wz.exists() {
            return;
        }
        let rows = super::gear_upgrade_rows(
            &gear_wz,
            &scroll_wz,
            "0204.img",
            2040072,
            Some("01012020.img"),
            2,
            true,
            usize::MAX,
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["id"], 1_012_020, "이미지 id");
        assert_eq!(row["scroll_up"], 2);
        // 01012020 은 tuc 6 → 2회 적용 후 4.
        assert_eq!(row["tuc"], 4);
        let props: Vec<&Value> = row["props"].as_array().unwrap().iter().collect();
        let find = |name: &str| {
            props
                .iter()
                .find(|prop| prop[0] == name)
                .map(|prop| prop[2].as_i64().unwrap())
                .unwrap_or(0)
        };
        assert_eq!(find("incMHP"), 100);
        assert_eq!(find("incMMP"), 100);
        assert_eq!(find("incSTR"), 2);
        assert_eq!(find("incEVA"), 20);
        // `incMHP`+`incMMP` 가 같은 값이라 합성 키로 접힌다.
        let combined = row["combined"].as_array().unwrap();
        assert!(combined
            .iter()
            .any(|prop| prop[0] == "incMHP_incMMP" && prop[2] == 100));
        assert!(!combined.iter().any(|prop| prop[0] == "incMHP"));
    }
}
