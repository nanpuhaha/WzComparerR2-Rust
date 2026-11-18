//! Skill domain entity and parser.

use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;

use crate::error::{ModelError, Result};
use crate::string_table::StringTable;
use crate::util::{value_as_i32, value_as_str, value_as_u32};

/// Per-level attributes of a skill (damage, mp cost, duration, targets, etc.).
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SkillLevelInfo {
    pub level: u32,
    pub mp_cost: i32,
    pub hp_cost: i32,
    pub damage: i32,
    pub attack_count: i32,
    pub mob_count: i32,
    pub time: i32,
    pub range: i32,
    /// Arbitrary numeric or formula properties (x, y, v, pad, subTime, etc.).
    #[cfg_attr(feature = "serde", serde(skip))]
    pub properties: HashMap<String, Value>,
}

/// MapleStory skill entity.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Skill {
    /// Unique skill ID (e.g. 1121008).
    pub id: u32,
    /// Skill name.
    pub name: Option<String>,
    /// Brief description.
    pub desc: Option<String>,
    /// Detailed tooltip description (h).
    pub h_desc: Option<String>,
    /// Maximum skill level.
    pub max_level: u32,
    /// Master level requirement.
    pub master_level: u32,
    /// Associated character action/animation name (e.g. "alert", "swingT1").
    pub action: Option<String>,
    /// Standard skill icon node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon: Option<NodeId>,
    /// Mouse-over icon node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon_mouse_over: Option<NodeId>,
    /// Disabled icon node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon_disabled: Option<NodeId>,
    /// Specific level stats (if precomputed or listed under `level` subproperty).
    pub levels: Vec<SkillLevelInfo>,
}

impl Skill {
    /// Parse a skill from a WZ property node (e.g. `Skill.wz/112.img/skill/1121008`).
    pub fn from_wz_node(
        tree: &Tree,
        skill_node: NodeId,
        string_table: Option<&StringTable>,
    ) -> Result<Self> {
        let node_name = &tree.get(skill_node).text;
        let id = node_name
            .trim_end_matches(".img")
            .parse::<u32>()
            .map_err(|_| ModelError::InvalidData {
                message: format!("Failed to parse skill ID from node name: {}", node_name),
            })?;

        let mut name = None;
        let mut desc = None;
        let mut h_desc = None;
        let mut max_level = 0;
        let mut master_level = 0;
        let mut action = None;
        let mut icon = None;
        let mut icon_mouse_over = None;
        let mut icon_disabled = None;
        let mut levels = Vec::new();

        // 1. String table lookup
        if let Some(st) = string_table {
            if let Some(entry) = st.get_skill(id) {
                name = entry.name.clone();
                desc = entry.desc.clone();
                h_desc = entry.h_desc.clone();
            }
        }

        // 2. Iterate through children of skill node
        for &child_id in &tree.get(skill_node).children {
            let child = tree.get(child_id);
            let child_name = child.text.as_str();
            let val_ref = child.value.as_ref();

            match child_name {
                "maxLevel" => {
                    if let Some(lvl) = val_ref.and_then(value_as_u32) {
                        max_level = lvl;
                    }
                }
                "masterLevel" => {
                    if let Some(lvl) = val_ref.and_then(value_as_u32) {
                        master_level = lvl;
                    }
                }
                "action" => {
                    action = val_ref.and_then(value_as_str).map(String::from);
                }
                "name" if name.is_none() => {
                    name = val_ref.and_then(value_as_str).map(String::from);
                }
                "desc" if desc.is_none() => {
                    desc = val_ref.and_then(value_as_str).map(String::from);
                }
                "h" if h_desc.is_none() => {
                    h_desc = val_ref.and_then(value_as_str).map(String::from);
                }
                "icon" => icon = Some(child_id),
                "iconMouseOver" => icon_mouse_over = Some(child_id),
                "iconDisabled" => icon_disabled = Some(child_id),
                "level" => {
                    // Skill stats enumerated per level
                    for &lvl_node_id in &child.children {
                        let lvl_node = tree.get(lvl_node_id);
                        if let Ok(lvl_num) = lvl_node.text.parse::<u32>() {
                            let mut info = SkillLevelInfo {
                                level: lvl_num,
                                ..Default::default()
                            };

                            for &stat_node_id in &lvl_node.children {
                                let stat_node = tree.get(stat_node_id);
                                let s_val = stat_node.value.as_ref();
                                match stat_node.text.as_str() {
                                    "mpCon" | "mpCost" => {
                                        info.mp_cost = s_val.and_then(value_as_i32).unwrap_or(0);
                                    }
                                    "hpCon" | "hpCost" => {
                                        info.hp_cost = s_val.and_then(value_as_i32).unwrap_or(0);
                                    }
                                    "damage" => {
                                        info.damage = s_val.and_then(value_as_i32).unwrap_or(0);
                                    }
                                    "attackCount" => {
                                        info.attack_count =
                                            s_val.and_then(value_as_i32).unwrap_or(1);
                                    }
                                    "mobCount" => {
                                        info.mob_count = s_val.and_then(value_as_i32).unwrap_or(1);
                                    }
                                    "time" => {
                                        info.time = s_val.and_then(value_as_i32).unwrap_or(0);
                                    }
                                    "range" => {
                                        info.range = s_val.and_then(value_as_i32).unwrap_or(0);
                                    }
                                    _ => {
                                        if let Some(v) = s_val {
                                            info.properties
                                                .insert(stat_node.text.clone(), v.clone());
                                        }
                                    }
                                }
                            }
                            levels.push(info);
                        }
                    }
                    levels.sort_by_key(|l| l.level);
                }
                _ => {}
            }
        }

        // If max_level wasn't explicitly set in info but we have level count
        if max_level == 0 && !levels.is_empty() {
            max_level = levels.len() as u32;
        }

        Ok(Skill {
            id,
            name,
            desc,
            h_desc,
            max_level,
            master_level,
            action,
            icon,
            icon_mouse_over,
            icon_disabled,
            levels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::node::Value;

    #[test]
    fn test_parse_skill_node() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");
        let skill_node = tree.add_child(root, "1121008");

        let max_lvl = tree.add_child(skill_node, "maxLevel");
        tree.get_mut(max_lvl).value = Some(Value::Int(30));
        let act = tree.add_child(skill_node, "action");
        tree.get_mut(act).value = Some(Value::Text("swingT1".to_string()));

        let level_dir = tree.add_child(skill_node, "level");
        let lvl1 = tree.add_child(level_dir, "1");
        let dmg = tree.add_child(lvl1, "damage");
        tree.get_mut(dmg).value = Some(Value::Int(150));
        let mp = tree.add_child(lvl1, "mpCon");
        tree.get_mut(mp).value = Some(Value::Int(25));

        let skill = Skill::from_wz_node(&tree, skill_node, None).unwrap();
        assert_eq!(skill.id, 1121008);
        assert_eq!(skill.max_level, 30);
        assert_eq!(skill.action, Some("swingT1".to_string()));
        assert_eq!(skill.levels.len(), 1);
        assert_eq!(skill.levels[0].damage, 150);
        assert_eq!(skill.levels[0].mp_cost, 25);
    }
}
