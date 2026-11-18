//! Equipment domain entity and parser.

use wz_core::node::NodeId;
use wz_core::tree::Tree;

use crate::error::{ModelError, Result};
use crate::string_table::StringTable;
use crate::util::{value_as_bool, value_as_i32, value_as_str, value_as_u32};

/// MapleStory equipment category by item ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EquipCategory {
    Cap,
    Face,
    Eye,
    Earring,
    Top,
    Overall,
    Bottom,
    Shoes,
    Glove,
    Shield,
    Cape,
    Ring,
    Pendant,
    Belt,
    Medal,
    Shoulder,
    Pocket,
    Badge,
    Emblem,
    Weapon,
    SubWeapon,
    Android,
    Heart,
    Other,
}

impl EquipCategory {
    /// Classify equip item ID into its equipment slot / category.
    pub fn from_id(id: u32) -> Self {
        let prefix = id / 10000;
        match prefix {
            100 => EquipCategory::Cap,
            101 => EquipCategory::Face,
            102 => EquipCategory::Eye,
            103 => EquipCategory::Earring,
            104 => EquipCategory::Top,
            105 => EquipCategory::Overall,
            106 => EquipCategory::Bottom,
            107 => EquipCategory::Shoes,
            108 => EquipCategory::Glove,
            109 => EquipCategory::Shield,
            110 => EquipCategory::Cape,
            111 => EquipCategory::Ring,
            112 => EquipCategory::Pendant,
            113 => EquipCategory::Belt,
            114 => EquipCategory::Medal,
            115 => EquipCategory::Shoulder,
            116 => EquipCategory::Pocket,
            118 => EquipCategory::Badge,
            119 => EquipCategory::Emblem,
            135 => EquipCategory::SubWeapon,
            166 => EquipCategory::Android,
            167 => EquipCategory::Heart,
            121..=170 => EquipCategory::Weapon,
            _ => EquipCategory::Other,
        }
    }
}

/// Numerical stat bonuses and equipment requirements.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EquipStats {
    pub inc_str: i32,
    pub inc_dex: i32,
    pub inc_int: i32,
    pub inc_luk: i32,
    pub inc_mhp: i32,
    pub inc_mmp: i32,
    pub inc_pad: i32,
    pub inc_mad: i32,
    pub inc_pdd: i32,
    pub inc_mdd: i32,
    pub inc_acc: i32,
    pub inc_eva: i32,
    pub inc_speed: i32,
    pub inc_jump: i32,
    /// Total Upgrade Count (tuc).
    pub tuc: u8,
    /// Required level to equip.
    pub req_level: u16,
    /// Required job bitmask.
    pub req_job: u16,
    /// Required primary and secondary stats.
    pub req_str: u16,
    pub req_dex: u16,
    pub req_int: u16,
    pub req_luk: u16,
    pub req_pop: u16,
    /// Attack speed (smaller is faster, e.g. 6 = normal, 4 = fast).
    pub attack_speed: Option<i32>,
    /// Knockback chance / power.
    pub knockback: Option<i32>,
}

/// MapleStory equipment entity.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Equip {
    /// Unique item numerical ID.
    pub id: u32,
    /// Equip slot category.
    pub category: EquipCategory,
    /// Item name.
    pub name: Option<String>,
    /// Item description.
    pub desc: Option<String>,
    /// Numerical stats and requirements.
    pub stats: EquipStats,
    /// Cash equipment flag.
    pub is_cash: bool,
    /// Boss reward equipment flag.
    pub is_boss_reward: bool,
    /// Superior equipment flag (high star force bonuses).
    pub is_superior: bool,
    /// Untradable flag.
    pub is_trade_block: bool,
    /// Standard inventory icon node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon: Option<NodeId>,
    /// Raw unbordered icon node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon_raw: Option<NodeId>,
}

impl Equip {
    /// Parse an equipment item from a WZ property node (e.g. `Character.wz/Coat/01040000.img`).
    pub fn from_wz_node(
        tree: &Tree,
        equip_node: NodeId,
        string_table: Option<&StringTable>,
    ) -> Result<Self> {
        let node_name = &tree.get(equip_node).text;
        let id = node_name
            .trim_end_matches(".img")
            .parse::<u32>()
            .map_err(|_| ModelError::InvalidData {
                message: format!("Failed to parse equip ID from node name: {}", node_name),
            })?;

        let category = EquipCategory::from_id(id);

        let mut name = None;
        let mut desc = None;
        let mut stats = EquipStats::default();
        let mut is_cash = false;
        let mut is_boss_reward = false;
        let mut is_superior = false;
        let mut is_trade_block = false;
        let mut icon = None;
        let mut icon_raw = None;

        // 1. String table lookup
        if let Some(st) = string_table {
            if let Some(entry) = st.get_equip(id) {
                name = entry.name.clone();
                desc = entry.desc.clone();
            }
        }

        // 2. Parse `info` subproperty
        if let Some(info_id) = tree.child(equip_node, "info") {
            for &child_id in &tree.get(info_id).children {
                let child = tree.get(child_id);
                let text = child.text.as_str();
                let val_ref = child.value.as_ref();

                match text {
                    "incSTR" => stats.inc_str = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incDEX" => stats.inc_dex = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incINT" => stats.inc_int = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incLUK" => stats.inc_luk = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incMHP" => stats.inc_mhp = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incMMP" => stats.inc_mmp = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incPAD" => stats.inc_pad = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incMAD" => stats.inc_mad = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incPDD" => stats.inc_pdd = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incMDD" => stats.inc_mdd = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incACC" => stats.inc_acc = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incEVA" => stats.inc_eva = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incSpeed" => stats.inc_speed = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "incJump" => stats.inc_jump = val_ref.and_then(value_as_i32).unwrap_or(0),
                    "tuc" => stats.tuc = val_ref.and_then(value_as_u32).unwrap_or(0) as u8,
                    "reqLevel" => {
                        stats.req_level = val_ref.and_then(value_as_u32).unwrap_or(0) as u16
                    }
                    "reqJob" => stats.req_job = val_ref.and_then(value_as_u32).unwrap_or(0) as u16,
                    "reqSTR" => stats.req_str = val_ref.and_then(value_as_u32).unwrap_or(0) as u16,
                    "reqDEX" => stats.req_dex = val_ref.and_then(value_as_u32).unwrap_or(0) as u16,
                    "reqINT" => stats.req_int = val_ref.and_then(value_as_u32).unwrap_or(0) as u16,
                    "reqLUK" => stats.req_luk = val_ref.and_then(value_as_u32).unwrap_or(0) as u16,
                    "reqPOP" => stats.req_pop = val_ref.and_then(value_as_u32).unwrap_or(0) as u16,
                    "attackSpeed" => stats.attack_speed = val_ref.and_then(value_as_i32),
                    "knockback" => stats.knockback = val_ref.and_then(value_as_i32),
                    "cash" => is_cash = val_ref.and_then(value_as_bool).unwrap_or(false),
                    "bossReward" => {
                        is_boss_reward = val_ref.and_then(value_as_bool).unwrap_or(false)
                    }
                    "superiorEqp" => {
                        is_superior = val_ref.and_then(value_as_bool).unwrap_or(false)
                    }
                    "tradeBlock" => {
                        is_trade_block = val_ref.and_then(value_as_bool).unwrap_or(false)
                    }
                    "name" if name.is_none() => {
                        name = val_ref.and_then(value_as_str).map(String::from);
                    }
                    "desc" if desc.is_none() => {
                        desc = val_ref.and_then(value_as_str).map(String::from);
                    }
                    "icon" => icon = Some(child_id),
                    "iconRaw" => icon_raw = Some(child_id),
                    _ => {}
                }
            }
        }

        Ok(Equip {
            id,
            category,
            name,
            desc,
            stats,
            is_cash,
            is_boss_reward,
            is_superior,
            is_trade_block,
            icon,
            icon_raw,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::node::Value;

    #[test]
    fn test_parse_equip_node() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");
        let eqp_node = tree.add_child(root, "01040000.img");

        let info = tree.add_child(eqp_node, "info");
        let inc_str = tree.add_child(info, "incSTR");
        tree.get_mut(inc_str).value = Some(Value::Int(5));
        let inc_pad = tree.add_child(info, "incPAD");
        tree.get_mut(inc_pad).value = Some(Value::Int(2));
        let req_level = tree.add_child(info, "reqLevel");
        tree.get_mut(req_level).value = Some(Value::Int(30));
        let tuc = tree.add_child(info, "tuc");
        tree.get_mut(tuc).value = Some(Value::Int(7));
        let boss = tree.add_child(info, "bossReward");
        tree.get_mut(boss).value = Some(Value::Int(1));

        let equip = Equip::from_wz_node(&tree, eqp_node, None).unwrap();
        assert_eq!(equip.id, 1040000);
        assert_eq!(equip.category, EquipCategory::Top);
        assert_eq!(equip.stats.inc_str, 5);
        assert_eq!(equip.stats.inc_pad, 2);
        assert_eq!(equip.stats.req_level, 30);
        assert_eq!(equip.stats.tuc, 7);
        assert!(equip.is_boss_reward);
    }
}
