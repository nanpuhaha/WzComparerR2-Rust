//! RGBA bitmap tooltip renderers for Skill, Mob, Map, Morph, SetItem, Recipe, and Familiar.
//!
//! Each renderer converts its pure text/model representation into a Maple-styled
//! dark-bordered RGBA8 bitmap via [`crate::loader::render_tooltip_bitmap`].

use std::path::Path;

use crate::familiar_tooltip::FamiliarTooltip;
use crate::loader::render_tooltip_bitmap;
use crate::map_model::MapTooltipText;
use crate::mob_tooltip::MobTooltip;
use crate::morph_tooltip::MorphTooltip;
use crate::recipe_tooltip::RecipeTooltip;
use crate::set_item_tooltip::SetItemTooltip;

/// Renders a Skill tooltip RGBA bitmap (`(width, height, rgba)`).
pub fn render_skill_tooltip(
    data_root: &Path,
    title: &str,
    lines: &[String],
    icon: Option<(u32, u32, Vec<u8>)>,
) -> Option<(u32, u32, Vec<u8>)> {
    render_tooltip_bitmap(data_root, title, lines, icon)
}

/// Mob tooltip title and lines as drawn by [`render_mob_tooltip`].
pub fn mob_tooltip_lines(tooltip: &MobTooltip) -> (String, Vec<String>) {
    let title = match &tooltip.id_text {
        Some(id) => format!("{} (ID: {id})", tooltip.name),
        None => tooltip.name.clone(),
    };
    let mut lines = Vec::new();
    for block in &tooltip.blocks {
        for sub in block.lines() {
            if !sub.is_empty() {
                lines.push(sub.to_string());
            }
        }
    }
    if !tooltip.locations.is_empty() {
        lines.push("출현 위치:".to_string());
        lines.extend(tooltip.locations.iter().cloned());
    }
    (title, lines)
}

/// Renders a Mob tooltip RGBA bitmap (`(width, height, rgba)`).
pub fn render_mob_tooltip(
    data_root: &Path,
    tooltip: &MobTooltip,
    icon: Option<(u32, u32, Vec<u8>)>,
) -> Option<(u32, u32, Vec<u8>)> {
    let (title, lines) = mob_tooltip_lines(tooltip);
    render_tooltip_bitmap(data_root, &title, &lines, icon)
}

/// Map tooltip title and lines as drawn by [`render_map_tooltip`].
pub fn map_tooltip_lines(map_text: &MapTooltipText) -> (String, Vec<String>) {
    let title = format!(
        "{} - {} ({})",
        map_text.street, map_text.map_name, map_text.id_text
    );
    let mut lines = Vec::new();
    if let Some(desc) = &map_text.desc {
        for l in desc.lines() {
            lines.push(l.to_string());
        }
    }
    if let Some(bgm) = &map_text.bgm {
        lines.push(format!("BGM: {bgm}"));
    }
    if !map_text.mobs.is_empty() {
        let names: Vec<&str> = map_text.mobs.iter().map(|(_, n)| n.as_str()).collect();
        lines.push(format!(
            "몬스터 ({}): {}",
            map_text.mobs.len(),
            names.join(", ")
        ));
    }
    if !map_text.npcs.is_empty() {
        let names: Vec<&str> = map_text.npcs.iter().map(|(_, n)| n.as_str()).collect();
        lines.push(format!(
            "NPC ({}): {}",
            map_text.npcs.len(),
            names.join(", ")
        ));
    }
    (title, lines)
}

/// Renders a Map tooltip RGBA bitmap (`(width, height, rgba)`).
pub fn render_map_tooltip(
    data_root: &Path,
    map_text: &MapTooltipText,
    minimap: Option<(u32, u32, Vec<u8>)>,
) -> Option<(u32, u32, Vec<u8>)> {
    let (title, lines) = map_tooltip_lines(map_text);
    render_tooltip_bitmap(data_root, &title, &lines, minimap)
}

/// Renders a Morph tooltip RGBA bitmap (`(width, height, rgba)`).
pub fn render_morph_tooltip(
    data_root: &Path,
    morph: &MorphTooltip,
    icon: Option<(u32, u32, Vec<u8>)>,
) -> Option<(u32, u32, Vec<u8>)> {
    let title = format!("변신 ID: {}", morph.object_id_label);
    let lines = vec![format!("크기: {}x{}", morph.width, morph.height)];
    render_tooltip_bitmap(data_root, &title, &lines, icon)
}

/// Renders a SetItem tooltip RGBA bitmap (`(width, height, rgba)`).
pub fn render_set_item_tooltip(
    data_root: &Path,
    set: &SetItemTooltip,
) -> Option<(u32, u32, Vec<u8>)> {
    let title = format!("{} ({})", set.title, set.count_label);
    let mut lines = Vec::new();
    for part in &set.parts {
        let mark = if part.enabled { "●" } else { "○" };
        lines.push(format!("{mark} {}: {}", part.item_name, part.type_name));
    }
    for eff in &set.effects {
        lines.push(format!("[{}]", eff.title));
        lines.extend(eff.lines.iter().cloned());
    }
    render_tooltip_bitmap(data_root, &title, &lines, None)
}

/// Renders a Recipe tooltip RGBA bitmap (`(width, height, rgba)`).
pub fn render_recipe_tooltip(
    data_root: &Path,
    recipe: &RecipeTooltip,
    icon: Option<(u32, u32, Vec<u8>)>,
) -> Option<(u32, u32, Vec<u8>)> {
    let mut lines = Vec::new();
    lines.push(recipe.target_label.clone());
    for l in &recipe.target_lines {
        if l.prob.is_empty() {
            lines.push(format!("  {}", l.text));
        } else {
            lines.push(format!("  {} ({})", l.text, l.prob));
        }
    }
    lines.push(recipe.material_label.clone());
    for l in &recipe.material_lines {
        lines.push(format!("  {l}"));
    }
    render_tooltip_bitmap(data_root, &recipe.title, &lines, icon)
}

/// Renders a Familiar tooltip RGBA bitmap (`(width, height, rgba)`).
pub fn render_familiar_tooltip(
    data_root: &Path,
    fam: &FamiliarTooltip,
    icon: Option<(u32, u32, Vec<u8>)>,
) -> Option<(u32, u32, Vec<u8>)> {
    let title = format!("{} ({})", fam.display_name, fam.object_id);
    let mut lines = Vec::new();
    if let Some(skill) = &fam.skill_name {
        lines.push(format!("스킬: {skill}"));
    }
    render_tooltip_bitmap(data_root, &title, &lines, icon)
}
