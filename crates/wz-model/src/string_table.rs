//! String table indexing for String.wz resources.

use std::collections::HashMap;
use wz_core::node::NodeId;
use wz_core::structure::Structure;
use wz_core::tree::Tree;

use crate::error::Result;
use crate::util::value_as_str;

/// Text metadata entry for an item, skill, map, or NPC.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StringEntry {
    pub id: u32,
    pub name: Option<String>,
    pub desc: Option<String>,
    pub h_desc: Option<String>,
    pub map_name: Option<String>,
    pub street_name: Option<String>,
}

/// Lookup index for all text entries extracted from `String.wz`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StringTable {
    pub items: HashMap<u32, StringEntry>,
    pub equips: HashMap<u32, StringEntry>,
    pub skills: HashMap<u32, StringEntry>,
    pub mobs: HashMap<u32, StringEntry>,
    pub npcs: HashMap<u32, StringEntry>,
    pub maps: HashMap<u32, StringEntry>,
    pub quests: HashMap<u32, StringEntry>,
}

impl StringTable {
    /// Create a new empty string table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Retrieve item string info (consume, etc, install, cash).
    pub fn get_item(&self, id: u32) -> Option<&StringEntry> {
        self.items.get(&id)
    }

    /// Retrieve equipment string info.
    pub fn get_equip(&self, id: u32) -> Option<&StringEntry> {
        self.equips.get(&id)
    }

    /// Retrieve skill string info.
    pub fn get_skill(&self, id: u32) -> Option<&StringEntry> {
        self.skills.get(&id)
    }

    /// Retrieve monster string info.
    pub fn get_mob(&self, id: u32) -> Option<&StringEntry> {
        self.mobs.get(&id)
    }

    /// Retrieve NPC string info.
    pub fn get_npc(&self, id: u32) -> Option<&StringEntry> {
        self.npcs.get(&id)
    }

    /// Retrieve map name info.
    pub fn get_map(&self, id: u32) -> Option<&StringEntry> {
        self.maps.get(&id)
    }

    /// Retrieve quest string info.
    pub fn get_quest(&self, id: u32) -> Option<&StringEntry> {
        self.quests.get(&id)
    }

    /// Extract strings from a loaded `String.wz` structure.
    pub fn load_from_structure(structure: &Structure) -> Result<Self> {
        let mut table = Self::new();
        table.index_tree(&structure.tree, structure.root);
        Ok(table)
    }

    /// Walk the tree under `root` and index all string nodes.
    pub fn index_tree(&mut self, tree: &Tree, root: NodeId) {
        // String.wz contains: Eqp.img, Item.img, Skill.img, Mob.img, Npc.img, Map.img
        for &img_id in &tree.get(root).children {
            let img_name = &tree.get(img_id).text;
            match img_name.to_ascii_lowercase().as_str() {
                "eqp.img" => self.index_eqp_img(tree, img_id),
                "item.img" => self.index_item_img(tree, img_id),
                "skill.img" => self.index_skill_img(tree, img_id),
                "mob.img" => self.index_mob_img(tree, img_id),
                "npc.img" => self.index_npc_img(tree, img_id),
                "map.img" => self.index_map_img(tree, img_id),
                "quest.img" | "questinfo.img" => self.index_quest_img(tree, img_id),
                _ => {}
            }
        }
    }

    fn index_eqp_img(&mut self, tree: &Tree, img_id: NodeId) {
        // Eqp.img/eqp/<sub_category>/<id>
        let eqp_root = match tree.child(img_id, "eqp") {
            Some(n) => n,
            None => img_id,
        };

        for &cat_id in &tree.get(eqp_root).children {
            for &item_id_node in &tree.get(cat_id).children {
                if let Ok(id) = tree.get(item_id_node).text.parse::<u32>() {
                    let entry = self.parse_entry(tree, item_id_node, id);
                    self.equips.insert(id, entry);
                }
            }
        }
    }

    fn index_item_img(&mut self, tree: &Tree, img_id: NodeId) {
        // Item.img/<category>/<id>
        for &cat_id in &tree.get(img_id).children {
            for &item_id_node in &tree.get(cat_id).children {
                if let Ok(id) = tree.get(item_id_node).text.parse::<u32>() {
                    let entry = self.parse_entry(tree, item_id_node, id);
                    self.items.insert(id, entry);
                }
            }
        }
    }

    fn index_skill_img(&mut self, tree: &Tree, img_id: NodeId) {
        // Skill.img/<skill_id>
        for &skill_id_node in &tree.get(img_id).children {
            if let Ok(id) = tree.get(skill_id_node).text.parse::<u32>() {
                let entry = self.parse_entry(tree, skill_id_node, id);
                self.skills.insert(id, entry);
            }
        }
    }

    fn index_mob_img(&mut self, tree: &Tree, img_id: NodeId) {
        for &mob_id_node in &tree.get(img_id).children {
            if let Ok(id) = tree.get(mob_id_node).text.parse::<u32>() {
                let entry = self.parse_entry(tree, mob_id_node, id);
                self.mobs.insert(id, entry);
            }
        }
    }

    fn index_npc_img(&mut self, tree: &Tree, img_id: NodeId) {
        for &npc_id_node in &tree.get(img_id).children {
            if let Ok(id) = tree.get(npc_id_node).text.parse::<u32>() {
                let entry = self.parse_entry(tree, npc_id_node, id);
                self.npcs.insert(id, entry);
            }
        }
    }

    fn index_map_img(&mut self, tree: &Tree, img_id: NodeId) {
        // Map.img/<map_area>/<map_id>
        for &area_id in &tree.get(img_id).children {
            for &map_id_node in &tree.get(area_id).children {
                if let Ok(id) = tree.get(map_id_node).text.parse::<u32>() {
                    let entry = self.parse_entry(tree, map_id_node, id);
                    self.maps.insert(id, entry);
                }
            }
        }
    }

    fn index_quest_img(&mut self, tree: &Tree, img_id: NodeId) {
        // Quest.img/<quest_id> or QuestInfo.img/<quest_id>
        for &quest_id_node in &tree.get(img_id).children {
            if let Ok(id) = tree.get(quest_id_node).text.parse::<u32>() {
                let entry = self.parse_entry(tree, quest_id_node, id);
                self.quests.insert(id, entry);
            }
        }
    }

    fn parse_entry(&self, tree: &Tree, node: NodeId, id: u32) -> StringEntry {
        let mut entry = StringEntry {
            id,
            ..Default::default()
        };

        for &prop_id in &tree.get(node).children {
            let prop = tree.get(prop_id);
            let val = prop.value.as_ref().and_then(value_as_str).map(String::from);
            match prop.text.as_str() {
                "name" => entry.name = val,
                "desc" => entry.desc = val,
                "h" => entry.h_desc = val,
                "mapName" => entry.map_name = val,
                "streetName" => entry.street_name = val,
                _ => {}
            }
        }

        entry
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::node::Value;

    #[test]
    fn test_string_table_indexing() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");

        let item_img = tree.add_child(root, "Item.img");
        let consume = tree.add_child(item_img, "Consume");
        let red_potion = tree.add_child(consume, "2000000");

        let name = tree.add_child(red_potion, "name");
        tree.get_mut(name).value = Some(Value::Text("Red Potion".to_string()));
        let desc = tree.add_child(red_potion, "desc");
        tree.get_mut(desc).value = Some(Value::Text("Restores 50 HP".to_string()));

        let mut st = StringTable::new();
        st.index_tree(&tree, root);

        let entry = st.get_item(2000000).expect("Item should be indexed");
        assert_eq!(entry.name.as_deref(), Some("Red Potion"));
        assert_eq!(entry.desc.as_deref(), Some("Restores 50 HP"));

        let quest_img = tree.add_child(root, "Quest.img");
        let q1000 = tree.add_child(quest_img, "1000");
        let qname = tree.add_child(q1000, "name");
        tree.get_mut(qname).value = Some(Value::Text("First Quest".to_string()));

        st.index_tree(&tree, root);
        let q_entry = st.get_quest(1000).expect("Quest should be indexed");
        assert_eq!(q_entry.name.as_deref(), Some("First Quest"));
    }
}
