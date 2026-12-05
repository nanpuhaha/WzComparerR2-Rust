//! Item domain entity and parser.

use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;

use crate::error::{ModelError, Result};
use crate::string_table::StringTable;
use crate::util::{value_as_bool, value_as_f64, value_as_i32, value_as_str, value_as_u32};

/// MapleStory item classification by item ID prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ItemCategory {
    /// Equipment (1xxxxxx)
    Equip,
    /// Consume / Use items (2xxxxxx)
    Consume,
    /// Install / Setup items (3xxxxxx)
    Install,
    /// Etc items (4xxxxxx)
    Etc,
    /// Cash items (5xxxxxx)
    Cash,
    /// Unknown item category
    Unknown,
}

impl ItemCategory {
    /// Determine the item category from its numerical ID.
    pub fn from_id(id: u32) -> Self {
        match id / 1_000_000 {
            1 => ItemCategory::Equip,
            2 => ItemCategory::Consume,
            3 => ItemCategory::Install,
            4 => ItemCategory::Etc,
            5 => ItemCategory::Cash,
            _ => ItemCategory::Unknown,
        }
    }
}

/// MapleStory item entity (consumable, install, etc, or cash item).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Item {
    /// Unique item numerical ID.
    pub id: u32,
    /// Category classification.
    pub category: ItemCategory,
    /// Item name.
    pub name: Option<String>,
    /// Item description.
    pub desc: Option<String>,
    /// Maximum count per inventory slot (defaults to 100 or 1).
    pub slot_max: u32,
    /// Store selling price.
    pub price: i32,
    /// Unit recharge price (e.g. for throwing stars and bullets).
    pub unit_price: f64,
    /// Required level to use.
    pub req_level: u16,
    /// Untradable flag (tradeBlock).
    pub is_trade_block: bool,
    /// Cannot be sold to NPC store (notSale).
    pub is_not_sale: bool,
    /// Quest-only item flag (quest).
    pub is_quest: bool,
    /// Standard inventory icon node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon: Option<NodeId>,
    /// Raw unbordered icon node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon_raw: Option<NodeId>,
    /// Consumption or effect specifications (hp, mp, time, etc.).
    #[cfg_attr(feature = "serde", serde(skip))]
    pub spec: HashMap<String, Value>,
}

impl Item {
    /// Parse an item from a WZ item property node (e.g. `Item.wz/Consume/0200.img/02000000`).
    pub fn from_wz_node(
        tree: &Tree,
        item_node: NodeId,
        string_table: Option<&StringTable>,
    ) -> Result<Self> {
        let node_name = &tree.get(item_node).text;
        // Parse ID from node text (e.g. "02000000" -> 2000000)
        let id = node_name
            .trim_end_matches(".img")
            .parse::<u32>()
            .map_err(|_| ModelError::InvalidData {
                message: format!("Failed to parse item ID from node name: {}", node_name),
            })?;

        let category = ItemCategory::from_id(id);

        let mut name = None;
        let mut desc = None;
        let mut slot_max = if category == ItemCategory::Equip {
            1
        } else {
            100
        };
        let mut price = 0;
        let mut unit_price = 0.0;
        let mut req_level = 0;
        let mut is_trade_block = false;
        let mut is_not_sale = false;
        let mut is_quest = false;
        let mut icon = None;
        let mut icon_raw = None;
        let mut spec = HashMap::new();

        // 1. Check if name/desc exist in string_table
        if let Some(st) = string_table {
            if let Some(entry) = st.get_item(id) {
                name = entry.name.clone();
                desc = entry.desc.clone();
            }
        }

        // 2. Parse `info` subproperty
        if let Some(info_id) = tree.child(item_node, "info") {
            for &child_id in &tree.get(info_id).children {
                let child = tree.get(child_id);
                match child.text.as_str() {
                    "slotMax" => {
                        if let Some(val) = child.value.as_ref().and_then(value_as_u32) {
                            slot_max = val;
                        }
                    }
                    "price" => {
                        if let Some(val) = child.value.as_ref().and_then(value_as_i32) {
                            price = val;
                        }
                    }
                    "unitPrice" => {
                        if let Some(val) = child.value.as_ref().and_then(value_as_f64) {
                            unit_price = val;
                        }
                    }
                    "reqLevel" => {
                        if let Some(val) = child.value.as_ref().and_then(value_as_u32) {
                            req_level = val as u16;
                        }
                    }
                    "tradeBlock" => {
                        if let Some(val) = child.value.as_ref().and_then(value_as_bool) {
                            is_trade_block = val;
                        }
                    }
                    "notSale" => {
                        if let Some(val) = child.value.as_ref().and_then(value_as_bool) {
                            is_not_sale = val;
                        }
                    }
                    "quest" => {
                        if let Some(val) = child.value.as_ref().and_then(value_as_bool) {
                            is_quest = val;
                        }
                    }
                    "name" if name.is_none() => {
                        name = child
                            .value
                            .as_ref()
                            .and_then(value_as_str)
                            .map(String::from);
                    }
                    "desc" if desc.is_none() => {
                        desc = child
                            .value
                            .as_ref()
                            .and_then(value_as_str)
                            .map(String::from);
                    }
                    "icon" => {
                        icon = Some(child_id);
                    }
                    "iconRaw" => {
                        icon_raw = Some(child_id);
                    }
                    _ => {}
                }
            }
        }

        // 3. Parse `spec` subproperty if present
        if let Some(spec_id) = tree.child(item_node, "spec") {
            for &child_id in &tree.get(spec_id).children {
                let child = tree.get(child_id);
                if let Some(val) = &child.value {
                    spec.insert(child.text.clone(), val.clone());
                }
            }
        }

        Ok(Item {
            id,
            category,
            name,
            desc,
            slot_max,
            price,
            unit_price,
            req_level,
            is_trade_block,
            is_not_sale,
            is_quest,
            icon,
            icon_raw,
            spec,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::node::Value;

    #[test]
    fn test_parse_item_node() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");
        let item_node = tree.add_child(root, "02000000");

        let info = tree.add_child(item_node, "info");
        let price = tree.add_child(info, "price");
        tree.get_mut(price).value = Some(Value::Int(10));
        let slot_max = tree.add_child(info, "slotMax");
        tree.get_mut(slot_max).value = Some(Value::Int(200));
        let trade_block = tree.add_child(info, "tradeBlock");
        tree.get_mut(trade_block).value = Some(Value::Int(1));

        let spec = tree.add_child(item_node, "spec");
        let hp = tree.add_child(spec, "hp");
        tree.get_mut(hp).value = Some(Value::Int(50));

        let item = Item::from_wz_node(&tree, item_node, None).unwrap();
        assert_eq!(item.id, 2000000);
        assert_eq!(item.category, ItemCategory::Consume);
        assert_eq!(item.price, 10);
        assert_eq!(item.slot_max, 200);
        assert!(item.is_trade_block);
        assert_eq!(item.spec.get("hp"), Some(&Value::Int(50)));
    }
}
