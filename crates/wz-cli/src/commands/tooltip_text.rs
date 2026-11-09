//! CharaSim 툴팁 **텍스트** 조회 명령.
//!
//! GDI/비트맵 없이 macOS 에서 검증 가능한 구간만 노출한다.
//!
//! - `skill-force` — `Skill.CreateFromNode` 의 `forceCon` 오버레이 경로/존재
//! - `mob-tooltip` — `MobTooltipRenderer` 의 이름/스탯/속성/등장 위치 문자열

use std::path::{Path, PathBuf};

use serde_json::json;
use wz_avatar::chara_node::get_value_i32;
use wz_avatar::skill_force::{force_con_source, force_icon_exists, force_overlay_outcome};
use wz_avatar::{mob_tooltip, DataRootLookup, Mob, MobLocationEntry, Skill, WzLookup};
use wz_db::{Arena, StringLinker};

use super::chara_models::{image_names, load_image, open_archive};

/// `String/String_000.wz` 가 있는 데이터 루트를 찾는다.
fn data_root_with_string(wz: &Path) -> Option<PathBuf> {
    wz.ancestors().skip(1).find_map(|dir| {
        (dir.join("String/String_000.wz").is_file() && dir.join("Etc").is_dir())
            .then(|| dir.to_path_buf())
    })
}

/// `String/<...>/String_000.wz` 전체 문자열 테이블.
fn load_string_linker(root: &Path) -> Result<StringLinker, Box<dyn std::error::Error>> {
    let path = root.join("String/String_000.wz");
    let archive = wz_core::WzArchive::open(&path)?;
    let (arena, node) = Arena::from_archive(&archive);
    let mut linker = StringLinker::new();
    if !linker.load_string_wz(&arena, node) {
        return Err(format!("StringLinker 로드 실패: {}", path.display()).into());
    }
    Ok(linker)
}

/// `wz skill-force <wz> [--image NAME] [--limit N] [--data DIR]`.
pub fn cmd_skill_force(
    wz: &Path,
    image: Option<&str>,
    limit: usize,
    data: Option<&Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = open_archive(wz)?;
    let data_root = data
        .map(Path::to_path_buf)
        .or_else(|| data_root_with_string(wz));
    let lookup = data_root.as_deref().map(DataRootLookup::new);

    let mut remaining = limit;
    let mut rows = Vec::new();
    for name in image_names(&loaded, image) {
        if remaining == 0 {
            break;
        }
        let node = load_image(&loaded, &name)?;
        let Some(skill_root) = wz_avatar::chara_node::child(&node, "skill") else {
            continue;
        };
        for skill_node in skill_root.object_children() {
            if remaining == 0 {
                break;
            }
            let base = vec!["skill".to_string(), skill_node.name.to_string()];
            let Some(skill) = Skill::create_from_node(&node, &base, skill_node) else {
                continue;
            };
            rows.push(skill_force_json(&skill, lookup.as_ref()));
            remaining -= 1;
        }
    }
    println!("{}", serde_json::to_string_pretty(&rows)?);
    Ok(())
}

fn skill_force_json(skill: &Skill, lookup: Option<&DataRootLookup>) -> serde_json::Value {
    let source = force_con_source(skill);
    let (source_name, source_value) = match &source {
        wz_avatar::ForceConSource::Absent => ("Absent", None),
        wz_avatar::ForceConSource::Common(value) => ("Common", Some(*value)),
        wz_avatar::ForceConSource::LevelCommonOnly(value) => ("LevelCommonOnly", Some(*value)),
    };
    let outcome = force_overlay_outcome(skill);
    let (path, exists, outcome_name) = match &outcome {
        wz_avatar::ForceOverlayOutcome::Ready(overlay) => {
            let exists = lookup.map(|lookup| force_icon_exists(overlay, lookup));
            (
                Some(overlay.path.clone()),
                exists,
                match exists {
                    Some(true) => "Overlay",
                    Some(false) => "MissingIcon",
                    None => "Ready",
                },
            )
        }
        wz_avatar::ForceOverlayOutcome::NotApplicable => (None, None, "NotApplicable"),
        wz_avatar::ForceOverlayOutcome::NoPath => (None, None, "NoPath"),
        wz_avatar::ForceOverlayOutcome::LevelCommonOnly(_) => (None, None, "LevelCommonOnly"),
        wz_avatar::ForceOverlayOutcome::InvalidNumber(_) => (None, None, "InvalidNumber"),
    };

    json!({
        "skill_id": skill.skill_id,
        "hyper": skill.hyper().map(|hyper| hyper.name()),
        "force_con_source": source_name,
        "force_con": source_value,
        "path": path,
        "exists": exists,
        "outcome": outcome_name,
    })
}

/// `wz mob-tooltip <wz> --id <mobID> [--data DIR]`.
///
/// `MobTooltipRenderer` 의 텍스트 블록. 이름/맵 이름은 실제 `StringLinker`,
/// 등장 위치는 실제 `Etc/MobLocation.img` 를 쓴다.
pub fn cmd_mob_tooltip(
    wz: &Path,
    id: i32,
    data: Option<&Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let root = data
        .map(Path::to_path_buf)
        .or_else(|| data_root_with_string(wz))
        .ok_or("데이터 루트를 찾을 수 없습니다. --data DIR 를 지정하세요")?;
    let linker = load_string_linker(&root)?;
    let lookup = DataRootLookup::new(&root);

    let loaded = open_archive(wz)?;
    let image_name = format!("{id:07}.img");
    let node = load_image(&loaded, &image_name)?;
    let mob = Mob::create_from_node(&node, &[], &node, Some(&lookup))
        .ok_or_else(|| format!("Mob.CreateFromNode 실패: {image_name}"))?;

    let mut locations: Vec<MobLocationEntry> = Vec::new();
    if let Some(loc_node) = lookup.find_node(&format!("Etc/MobLocation.img/{id}")) {
        for child in loc_node.object_children() {
            let map_id = get_value_i32(Some(child), -1);
            locations.push((child.name.to_string(), (map_id >= 0).then_some(map_id)));
        }
    }

    let mob_name = |mob_id: i32| linker.string_mob.get(&mob_id).map(|sr| sr.name.clone());
    let map_name = |map_id: i32| linker.string_map.get(&map_id).map(|sr| sr.name.clone());
    let tooltip = mob_tooltip(&mob, &mob_name, &locations, &map_name);

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "id": mob.id,
            "name": tooltip.name,
            "id_text": tooltip.id_text,
            "blocks": tooltip.blocks,
            "locations": tooltip.locations,
        }))?
    );
    Ok(())
}
