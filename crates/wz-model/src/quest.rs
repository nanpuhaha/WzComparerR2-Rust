//! Quest (Quest.wz) domain entity and parser.

use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;

use crate::error::{ModelError, Result};
use crate::string_table::StringTable;
use crate::util::{value_as_i32, value_as_str, value_as_u32};

/// Requirement conditions needed to start or complete a quest.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct QuestRequirement {
    /// Minimum character level.
    pub min_level: u32,
    /// Maximum character level if restricted.
    pub max_level: Option<u32>,
    /// Permitted Job IDs (empty if all jobs eligible).
    pub jobs: Vec<u32>,
    /// Prerequisite quest IDs.
    pub quests: Vec<u32>,
    /// Required items and quantities (itemId, count).
    pub items: Vec<(u32, i32)>,
    /// Required monsters to hunt (mobId, count).
    pub mobs: Vec<(u32, i32)>,
    /// NPC ID required to interact with.
    pub npc: Option<u32>,
}

/// Rewards granted upon starting or completing a quest.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct QuestReward {
    /// Experience reward.
    pub exp: i64,
    /// Meso currency reward.
    pub meso: i64,
    /// Fame (인기도) reward.
    pub fame: i32,
    /// Reward items and quantities (itemId, count).
    pub items: Vec<(u32, i32)>,
}

/// MapleStory quest (Quest.wz) domain entity.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Quest {
    /// Unique quest ID.
    pub id: u32,
    /// Localized quest title / name.
    pub name: Option<String>,
    /// Parent chapter or category name.
    pub parent: Option<String>,
    /// Area / region code.
    pub area: Option<u32>,
    /// Whether the quest starts automatically.
    pub auto_start: bool,
    /// Whether the quest can pre-complete automatically.
    pub auto_pre_complete: bool,
    /// Whether the quest completes automatically.
    pub auto_complete: bool,
    /// Time limit in seconds if timed.
    pub time_limit: Option<u32>,
    /// Level requirement.
    pub min_level: u32,
    /// Maximum level limit.
    pub max_level: Option<u32>,
    /// Requirements to accept/start the quest (`Check/0`).
    pub check_start: QuestRequirement,
    /// Requirements to complete the quest (`Check/1`).
    pub check_end: QuestRequirement,
    /// Rewards upon accepting (`Act/0`).
    pub act_start: QuestReward,
    /// Rewards upon completion (`Act/1`).
    pub act_end: QuestReward,
    /// Raw metadata attributes preserved from the WZ node.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub raw_info: HashMap<String, Value>,
}

impl Quest {
    /// Parse a quest entity from a WZ quest node (e.g. `QuestInfo.img/1000` or a unified `Quest.wz/1000.img`).
    pub fn from_wz_node(
        tree: &Tree,
        quest_node: NodeId,
        string_table: Option<&StringTable>,
    ) -> Result<Self> {
        let node_name = &tree.get(quest_node).text;
        let id = node_name
            .trim_end_matches(".img")
            .parse::<u32>()
            .map_err(|_| ModelError::InvalidData {
                message: format!("Failed to parse Quest ID from node name: {node_name}"),
            })?;

        let mut name = None;
        let mut parent = None;
        let mut area = None;
        let mut auto_start = false;
        let mut auto_pre_complete = false;
        let mut auto_complete = false;
        let mut time_limit = None;
        let mut min_level = 0;
        let mut max_level = None;
        let mut raw_info = HashMap::new();

        let mut check_start = QuestRequirement::default();
        let mut check_end = QuestRequirement::default();
        let mut act_start = QuestReward::default();
        let mut act_end = QuestReward::default();

        // Check if `info` subproperty exists
        let info_node = tree.child(quest_node, "info").unwrap_or(quest_node);

        for &child_id in &tree.get(info_node).children {
            let child = tree.get(child_id);
            let key = child.text.as_str();

            if let Some(ref val) = child.value {
                raw_info.insert(child.text.clone(), val.clone());

                match key {
                    "name" => name = value_as_str(val).map(String::from),
                    "parent" => parent = value_as_str(val).map(String::from),
                    "areaCode" => area = value_as_u32(val),
                    "autoStart" => auto_start = value_as_i32(val).unwrap_or(0) != 0,
                    "autoPreComplete" => auto_pre_complete = value_as_i32(val).unwrap_or(0) != 0,
                    "autoComplete" => auto_complete = value_as_i32(val).unwrap_or(0) != 0,
                    "timeLimit" => time_limit = value_as_u32(val),
                    "lvmin" => min_level = value_as_u32(val).unwrap_or(0),
                    "lvmax" => max_level = value_as_u32(val),
                    _ => {}
                }
            }
        }

        // Parse Check requirements if present under quest_node
        if let Some(check_id) = tree.child(quest_node, "Check") {
            if let Some(start_id) = tree.child(check_id, "0") {
                check_start = Self::parse_requirement(tree, start_id);
            }
            if let Some(end_id) = tree.child(check_id, "1") {
                check_end = Self::parse_requirement(tree, end_id);
            }
        }

        // Parse Act rewards if present under quest_node
        if let Some(act_id) = tree.child(quest_node, "Act") {
            if let Some(start_id) = tree.child(act_id, "0") {
                act_start = Self::parse_reward(tree, start_id);
            }
            if let Some(end_id) = tree.child(act_id, "1") {
                act_end = Self::parse_reward(tree, end_id);
            }
        }

        // Fall back to StringTable if title not present in node
        if name.is_none() {
            if let Some(st) = string_table {
                if let Some(entry) = st.get_quest(id) {
                    name = entry.name.clone();
                    if parent.is_none() {
                        parent = entry.street_name.clone();
                    }
                }
            }
        }

        Ok(Self {
            id,
            name,
            parent,
            area,
            auto_start,
            auto_pre_complete,
            auto_complete,
            time_limit,
            min_level,
            max_level,
            check_start,
            check_end,
            act_start,
            act_end,
            raw_info,
        })
    }

    /// Parse a `QuestRequirement` from a `Check/0` or `Check/1` node.
    pub fn parse_requirement(tree: &Tree, node: NodeId) -> QuestRequirement {
        let mut req = QuestRequirement::default();

        for &child_id in &tree.get(node).children {
            let child = tree.get(child_id);
            let key = child.text.as_str();

            if let Some(ref val) = child.value {
                match key {
                    "lvmin" => req.min_level = value_as_u32(val).unwrap_or(0),
                    "lvmax" => req.max_level = value_as_u32(val),
                    "npc" => req.npc = value_as_u32(val),
                    _ => {}
                }
            } else {
                match key {
                    "job" => {
                        for &job_node in &child.children {
                            if let Some(ref val) = tree.get(job_node).value {
                                if let Some(j) = value_as_u32(val) {
                                    req.jobs.push(j);
                                }
                            }
                        }
                    }
                    "quest" => {
                        for &q_node in &child.children {
                            if let Some(ref val) = tree.get(q_node).value {
                                if let Some(qid) = value_as_u32(val) {
                                    req.quests.push(qid);
                                }
                            }
                        }
                    }
                    "item" => {
                        for &item_node in &child.children {
                            let item_sub = tree.get(item_node);
                            let item_id = tree
                                .child(item_node, "id")
                                .and_then(|id_node| tree.get(id_node).value.as_ref())
                                .and_then(value_as_u32)
                                .or_else(|| item_sub.text.parse::<u32>().ok());
                            let count = tree
                                .child(item_node, "count")
                                .and_then(|c_node| tree.get(c_node).value.as_ref())
                                .and_then(value_as_i32)
                                .unwrap_or(1);

                            if let Some(iid) = item_id {
                                req.items.push((iid, count));
                            }
                        }
                    }
                    "mob" => {
                        for &mob_node in &child.children {
                            let mob_sub = tree.get(mob_node);
                            let mob_id = tree
                                .child(mob_node, "id")
                                .and_then(|id_node| tree.get(id_node).value.as_ref())
                                .and_then(value_as_u32)
                                .or_else(|| mob_sub.text.parse::<u32>().ok());
                            let count = tree
                                .child(mob_node, "count")
                                .and_then(|c_node| tree.get(c_node).value.as_ref())
                                .and_then(value_as_i32)
                                .unwrap_or(1);

                            if let Some(mid) = mob_id {
                                req.mobs.push((mid, count));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        req
    }

    /// Parse a `QuestReward` from an `Act/0` or `Act/1` node.
    pub fn parse_reward(tree: &Tree, node: NodeId) -> QuestReward {
        let mut reward = QuestReward::default();

        for &child_id in &tree.get(node).children {
            let child = tree.get(child_id);
            let key = child.text.as_str();

            if let Some(ref val) = child.value {
                match key {
                    "exp" => reward.exp = value_as_i32(val).unwrap_or(0) as i64,
                    "money" => reward.meso = value_as_i32(val).unwrap_or(0) as i64,
                    "pop" => reward.fame = value_as_i32(val).unwrap_or(0),
                    _ => {}
                }
            } else if key == "item" {
                for &item_node in &child.children {
                    let item_sub = tree.get(item_node);
                    let item_id = tree
                        .child(item_node, "id")
                        .and_then(|id_node| tree.get(id_node).value.as_ref())
                        .and_then(value_as_u32)
                        .or_else(|| item_sub.text.parse::<u32>().ok());
                    let count = tree
                        .child(item_node, "count")
                        .and_then(|c_node| tree.get(c_node).value.as_ref())
                        .and_then(value_as_i32)
                        .unwrap_or(1);

                    if let Some(iid) = item_id {
                        reward.items.push((iid, count));
                    }
                }
            }
        }

        reward
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_quest_node() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");

        let quest_node = tree.add_child(root, "1000");
        let name_node = tree.add_child(quest_node, "name");
        tree.get_mut(name_node).value = Some(Value::Text("마이어스의 첫 퀘스트".to_string()));

        let lvmin_node = tree.add_child(quest_node, "lvmin");
        tree.get_mut(lvmin_node).value = Some(Value::Int(10));

        let auto_start_node = tree.add_child(quest_node, "autoStart");
        tree.get_mut(auto_start_node).value = Some(Value::Int(1));

        let check = tree.add_child(quest_node, "Check");
        let check0 = tree.add_child(check, "0");
        let npc_node = tree.add_child(check0, "npc");
        tree.get_mut(npc_node).value = Some(Value::Int(2000));

        let check1 = tree.add_child(check, "1");
        let mob_list = tree.add_child(check1, "mob");
        let mob0 = tree.add_child(mob_list, "0");
        let mob_id = tree.add_child(mob0, "id");
        tree.get_mut(mob_id).value = Some(Value::Int(100100));
        let mob_cnt = tree.add_child(mob0, "count");
        tree.get_mut(mob_cnt).value = Some(Value::Int(10));

        let act = tree.add_child(quest_node, "Act");
        let act1 = tree.add_child(act, "1");
        let exp_node = tree.add_child(act1, "exp");
        tree.get_mut(exp_node).value = Some(Value::Int(500));
        let money_node = tree.add_child(act1, "money");
        tree.get_mut(money_node).value = Some(Value::Int(1000));

        let quest = Quest::from_wz_node(&tree, quest_node, None).unwrap();
        assert_eq!(quest.id, 1000);
        assert_eq!(quest.name.as_deref(), Some("마이어스의 첫 퀘스트"));
        assert_eq!(quest.min_level, 10);
        assert!(quest.auto_start);
        assert_eq!(quest.check_start.npc, Some(2000));
        assert_eq!(quest.check_end.mobs, vec![(100100, 10)]);
        assert_eq!(quest.act_end.exp, 500);
        assert_eq!(quest.act_end.meso, 1000);
    }
}
