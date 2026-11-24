//! Non-Playable Character (Npc.wz) domain entity and parser.

use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;

use crate::error::{ModelError, Result};
use crate::string_table::StringTable;
use crate::util::{value_as_i32, value_as_str, value_as_u32};

/// MapleStory NPC (Npc.wz) domain entity.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Npc {
    /// Unique NPC ID (e.g. 2000 for Roger, 9010000 for Maple Administrator).
    pub id: u32,
    /// Localized NPC name.
    pub name: Option<String>,
    /// Function title or role (e.g. "창고지기", "잡화상인").
    pub func: Option<String>,
    /// Narrative description or dialogue preview.
    pub desc: Option<String>,
    /// Associated dialog script name (e.g. "q2000s").
    pub script: Option<String>,
    /// Linked NPC ID for shared animation resources.
    pub link: Option<u32>,
    /// Storage vault transaction fee (trunkPut).
    pub trunk_put: Option<i32>,
    /// Representative icon or stand frame canvas node handle.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon: Option<NodeId>,
    /// Available animation / action names (e.g. "stand", "say", "move", "eye").
    pub actions: Vec<String>,
    /// Additional raw attributes preserved from the `info` node.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub raw_info: HashMap<String, Value>,
}

impl Npc {
    /// Parse an NPC entity from a WZ node (e.g. `Npc.wz/9010000.img`).
    pub fn from_wz_node(
        tree: &Tree,
        npc_node: NodeId,
        string_table: Option<&StringTable>,
    ) -> Result<Self> {
        let node_name = &tree.get(npc_node).text;
        let id = node_name
            .trim_end_matches(".img")
            .parse::<u32>()
            .map_err(|_| ModelError::InvalidData {
                message: format!("Failed to parse NPC ID from node name: {node_name}"),
            })?;

        let mut script = None;
        let mut link = None;
        let mut trunk_put = None;
        let mut raw_info = HashMap::new();

        // 1. Parse `info` subproperty
        if let Some(info_id) = tree.child(npc_node, "info") {
            for &child_id in &tree.get(info_id).children {
                let child = tree.get(child_id);
                let key = child.text.as_str();

                if let Some(ref val) = child.value {
                    raw_info.insert(child.text.clone(), val.clone());

                    match key {
                        "script" => script = value_as_str(val).map(String::from),
                        "link" => link = value_as_u32(val),
                        "trunkPut" => trunk_put = value_as_i32(val),
                        _ => {}
                    }
                } else if key == "script" {
                    // Check if script is a subproperty containing script entries
                    for &script_child in &tree.get(child_id).children {
                        if let Some(script_name_id) = tree.child(script_child, "script") {
                            if let Some(ref val) = tree.get(script_name_id).value {
                                if let Some(s) = value_as_str(val) {
                                    script = Some(s.to_string());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Scan available actions and identify icon canvas
        let mut actions = Vec::new();
        let mut icon = None;

        for &child_id in &tree.get(npc_node).children {
            let child = tree.get(child_id);
            let action_name = child.text.as_str();

            if action_name == "info" {
                continue;
            }

            if !child.children.is_empty() {
                actions.push(action_name.to_string());

                if icon.is_none() || action_name == "stand" || action_name == "default" {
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
            if let Some(info_id) = tree.child(npc_node, "info") {
                if let Some(icon_id) = tree.child(info_id, "icon") {
                    if matches!(tree.get(icon_id).value, Some(Value::Canvas(_))) {
                        icon = Some(icon_id);
                    }
                }
            }
        }

        // 3. Match metadata from StringTable
        let mut name = None;
        let mut func = None;
        let mut desc = None;

        if let Some(st) = string_table {
            if let Some(entry) = st.get_npc(id) {
                name = entry.name.clone();
                desc = entry.desc.clone();
                // If func is stored in desc or specialized field
                func = entry.map_name.clone();
            }
        }

        Ok(Self {
            id,
            name,
            func,
            desc,
            script,
            link,
            trunk_put,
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
    fn test_parse_npc_node() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");

        let npc_node = tree.add_child(root, "9010000.img");
        let info = tree.add_child(npc_node, "info");

        let script_node = tree.add_child(info, "script");
        tree.get_mut(script_node).value = Some(Value::Text("admin_dialog".to_string()));

        let stand = tree.add_child(npc_node, "stand");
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

        let say = tree.add_child(npc_node, "say");
        let _say_frame = tree.add_child(say, "0");

        let npc = Npc::from_wz_node(&tree, npc_node, None).unwrap();
        assert_eq!(npc.id, 9010000);
        assert_eq!(npc.script.as_deref(), Some("admin_dialog"));
        assert!(npc.actions.contains(&"stand".to_string()));
        assert!(npc.actions.contains(&"say".to_string()));
        assert_eq!(npc.icon, Some(frame0));
    }
}
