//! Monster (Mob.wz) domain entity and parser.

use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;

use crate::error::{ModelError, Result};
use crate::string_table::StringTable;
use crate::util::{value_as_i32, value_as_str, value_as_u32};

/// MapleStory monster (Mob) domain entity.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Mob {
    /// Monster unique ID (e.g. 100100 for Snail).
    pub id: u32,
    /// Monster localized name.
    pub name: Option<String>,
    /// Monster description or lore text.
    pub desc: Option<String>,
    /// Level requirement / level of monster.
    pub level: u32,
    /// Maximum HP.
    pub max_hp: u64,
    /// Maximum MP.
    pub max_mp: u32,
    /// Experience reward upon defeat.
    pub exp: u64,
    /// Physical Attack Damage (PADamage).
    pub pad: i32,
    /// Physical Defense Damage reduction (PDDamage).
    pub pdd: i32,
    /// Magic Attack Damage (MADamage).
    pub mad: i32,
    /// Magic Defense Damage reduction (MDDamage).
    pub mdd: i32,
    /// Accuracy (acc).
    pub acc: i32,
    /// Evasion (eva).
    pub eva: i32,
    /// Movement speed.
    pub speed: i32,
    /// Flying speed if monster can fly.
    pub fly_speed: Option<i32>,
    /// Whether the monster is undead.
    pub undead: bool,
    /// Whether the monster is a boss.
    pub boss: bool,
    /// Whether collision deals body attack damage.
    pub body_attack: bool,
    /// Whether monster aggressively attacks first.
    pub first_attack: bool,
    /// Elemental attributes string (e.g. "F2I3L1" for Fire/Ice/Lightning resistances).
    pub elem_attr: Option<String>,
    /// Linked monster ID (for shared animation resources).
    pub link: Option<u32>,
    /// Representative icon or stand frame canvas node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon: Option<NodeId>,
    /// Available animation / action names (e.g. "stand", "move", "hit1", "die1", "attack1").
    pub actions: Vec<String>,
    /// Additional raw attributes preserved from the `info` node.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub raw_info: HashMap<String, Value>,
}

impl Mob {
    /// Parse a monster entity from a WZ node (e.g. `Mob.wz/0100100.img`).
    pub fn from_wz_node(
        tree: &Tree,
        mob_node: NodeId,
        string_table: Option<&StringTable>,
    ) -> Result<Self> {
        let node_name = &tree.get(mob_node).text;
        let id = node_name
            .trim_end_matches(".img")
            .parse::<u32>()
            .map_err(|_| ModelError::InvalidData {
                message: format!("Failed to parse mob ID from node name: {node_name}"),
            })?;

        let mut level = 1;
        let mut max_hp: u64 = 1;
        let mut max_mp: u32 = 0;
        let mut exp: u64 = 0;
        let mut pad = 0;
        let mut pdd = 0;
        let mut mad = 0;
        let mut mdd = 0;
        let mut acc = 0;
        let mut eva = 0;
        let mut speed = 0;
        let mut fly_speed = None;
        let mut undead = false;
        let mut boss = false;
        let mut body_attack = false;
        let mut first_attack = false;
        let mut elem_attr = None;
        let mut link = None;
        let mut raw_info = HashMap::new();

        // 1. Parse `info` subproperty
        if let Some(info_id) = tree.child(mob_node, "info") {
            for &child_id in &tree.get(info_id).children {
                let child = tree.get(child_id);
                let key = child.text.as_str();

                if let Some(ref val) = child.value {
                    raw_info.insert(child.text.clone(), val.clone());

                    match key {
                        "level" => level = value_as_u32(val).unwrap_or(1),
                        "maxHP" => {
                            max_hp = match val {
                                Value::Int(n) => *n as u64,
                                Value::Long(n) => *n as u64,
                                Value::Text(s) => s.parse::<u64>().unwrap_or(1),
                                _ => 1,
                            }
                        }
                        "maxMP" => max_mp = value_as_u32(val).unwrap_or(0),
                        "exp" => {
                            exp = match val {
                                Value::Int(n) => *n as u64,
                                Value::Long(n) => *n as u64,
                                Value::Text(s) => s.parse::<u64>().unwrap_or(0),
                                _ => 0,
                            }
                        }
                        "PADamage" => pad = value_as_i32(val).unwrap_or(0),
                        "PDDamage" => pdd = value_as_i32(val).unwrap_or(0),
                        "MADamage" => mad = value_as_i32(val).unwrap_or(0),
                        "MDDamage" => mdd = value_as_i32(val).unwrap_or(0),
                        "acc" => acc = value_as_i32(val).unwrap_or(0),
                        "eva" => eva = value_as_i32(val).unwrap_or(0),
                        "speed" => speed = value_as_i32(val).unwrap_or(0),
                        "flySpeed" => fly_speed = value_as_i32(val),
                        "undead" => undead = value_as_i32(val).unwrap_or(0) != 0,
                        "boss" => boss = value_as_i32(val).unwrap_or(0) != 0,
                        "bodyAttack" => body_attack = value_as_i32(val).unwrap_or(0) != 0,
                        "firstAttack" => first_attack = value_as_i32(val).unwrap_or(0) != 0,
                        "elemAttr" => elem_attr = value_as_str(val).map(String::from),
                        "link" => link = value_as_u32(val),
                        _ => {}
                    }
                }
            }
        }

        // 2. Scan available actions and identify icon canvas
        let mut actions = Vec::new();
        let mut icon = None;

        for &child_id in &tree.get(mob_node).children {
            let child = tree.get(child_id);
            let action_name = child.text.as_str();

            if action_name == "info" {
                continue;
            }

            // If node contains canvas frames (0, 1, ...), collect it as an action
            if !child.children.is_empty() {
                actions.push(action_name.to_string());

                // Prioritize "stand/0", "move/0", or any first canvas for the representative icon
                if icon.is_none() || action_name == "stand" {
                    if let Some(frame0) = tree.child(child_id, "0") {
                        if matches!(tree.get(frame0).value, Some(Value::Canvas(_))) {
                            icon = Some(frame0);
                        }
                    }
                }
            }
        }

        // Check if `info/icon` exists
        if icon.is_none() {
            if let Some(info_id) = tree.child(mob_node, "info") {
                if let Some(icon_id) = tree.child(info_id, "icon") {
                    if matches!(tree.get(icon_id).value, Some(Value::Canvas(_))) {
                        icon = Some(icon_id);
                    }
                }
            }
        }

        // 3. Match names and descriptions from StringTable
        let mut name = None;
        let mut desc = None;

        if let Some(st) = string_table {
            if let Some(entry) = st.get_mob(id) {
                name = entry.name.clone();
                desc = entry.desc.clone();
            }
        }

        Ok(Self {
            id,
            name,
            desc,
            level,
            max_hp,
            max_mp,
            exp,
            pad,
            pdd,
            mad,
            mdd,
            acc,
            eva,
            speed,
            fly_speed,
            undead,
            boss,
            body_attack,
            first_attack,
            elem_attr,
            link,
            icon,
            actions,
            raw_info,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::png::{PngInfo, TextureFormat};

    #[test]
    fn test_parse_mob_node() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");

        let mob_node = tree.add_child(root, "0100100.img");
        let info = tree.add_child(mob_node, "info");

        let level_node = tree.add_child(info, "level");
        tree.get_mut(level_node).value = Some(Value::Int(1));

        let hp_node = tree.add_child(info, "maxHP");
        tree.get_mut(hp_node).value = Some(Value::Int(15));

        let exp_node = tree.add_child(info, "exp");
        tree.get_mut(exp_node).value = Some(Value::Int(3));

        let pad_node = tree.add_child(info, "PADamage");
        tree.get_mut(pad_node).value = Some(Value::Int(5));

        let boss_node = tree.add_child(info, "boss");
        tree.get_mut(boss_node).value = Some(Value::Int(0));

        let stand = tree.add_child(mob_node, "stand");
        let frame0 = tree.add_child(stand, "0");
        tree.get_mut(frame0).value = Some(Value::Canvas(PngInfo {
            width: 32,
            height: 32,
            data_len: 128,
            format: TextureFormat::Argb8888,
            scale: 0,
            pages: 0,
            unknown1: 0,
            offset: 0,
        }));

        let mob = Mob::from_wz_node(&tree, mob_node, None).unwrap();
        assert_eq!(mob.id, 100100);
        assert_eq!(mob.level, 1);
        assert_eq!(mob.max_hp, 15);
        assert_eq!(mob.exp, 3);
        assert_eq!(mob.pad, 5);
        assert!(!mob.boss);
        assert_eq!(mob.actions, vec!["stand".to_string()]);
        assert_eq!(mob.icon, Some(frame0));
    }
}
