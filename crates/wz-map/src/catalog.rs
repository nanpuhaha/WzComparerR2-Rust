use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::Structure;

/// Brief metadata summary for an indexed map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSummary {
    /// MapleStory Map ID (e.g. "100000000").
    pub id: String,
    /// Localized map title or fallback ID.
    pub name: String,
    /// Area or street name (e.g. "빅토리아로드").
    pub street_name: String,
    /// Handle to `.img` node in WZ tree.
    pub img_node: NodeId,
}

/// Catalog indexing all maps found in loaded WZ structures.
#[derive(Debug, Clone, Default)]
pub struct MapCatalog {
    entries: HashMap<String, MapSummary>,
    sorted_ids: Vec<String>,
}

impl MapCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&MapSummary> {
        self.entries.get(id)
    }

    pub fn all(&self) -> Vec<&MapSummary> {
        self.sorted_ids
            .iter()
            .filter_map(|id| self.entries.get(id))
            .collect()
    }

    /// Search maps by ID, map name, or street name (case-insensitive substring match).
    pub fn search(&self, query: &str) -> Vec<&MapSummary> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.all();
        }

        self.sorted_ids
            .iter()
            .filter_map(|id| self.entries.get(id))
            .filter(|m| {
                m.id.to_lowercase().contains(&q)
                    || m.name.to_lowercase().contains(&q)
                    || m.street_name.to_lowercase().contains(&q)
            })
            .collect()
    }

    /// Build a map catalog by scanning a loaded `Structure`.
    ///
    /// Automatically searches `Map.wz/Map/Map*/*.img` nodes and correlates with
    /// `String.wz/Map.img` if available.
    pub fn from_structure(st: &Structure) -> Self {
        let mut catalog = Self::new();
        let tree = &st.tree;

        // 1. First build a string lookup table if `String/Map.img` is present
        let mut string_names: HashMap<String, (String, String)> = HashMap::new();
        if let Some(str_map_node) = tree.find_path(st.root, "String/Map.img") {
            let str_data = tree.get(str_map_node);
            for &cat_node in &str_data.children {
                let cat_data = tree.get(cat_node);
                for &map_str_node in &cat_data.children {
                    let map_id = tree.get(map_str_node).text.clone();
                    let map_name = tree
                        .child(map_str_node, "mapName")
                        .and_then(|id| match &tree.get(id).value {
                            Some(Value::Text(s)) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let street_name = tree
                        .child(map_str_node, "streetName")
                        .and_then(|id| match &tree.get(id).value {
                            Some(Value::Text(s)) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();

                    string_names.insert(map_id, (map_name, street_name));
                }
            }
        }

        // 2. Discover all Map `.img` nodes
        // Traverse tree looking for nodes with name ending with `.img` under `Map` folder
        let mut map_nodes = Vec::new();

        tree.walk(st.root, &mut |node_id, node_data| {
            if node_data.image.is_some() && node_data.text.ends_with(".img") {
                let stem = node_data.text.trim_end_matches(".img");
                // Check if numeric or starts with digits (e.g. 100000000, 000010000)
                if stem.chars().all(|c| c.is_ascii_digit()) {
                    let path = tree.slash_path(node_id);
                    if path.contains("Map") {
                        map_nodes.push((node_id, stem.to_string()));
                    }
                }
            }
        });

        for (node_id, raw_id) in map_nodes {
            let (mut name, mut street) = string_names
                .get(&raw_id)
                .cloned()
                .unwrap_or_else(|| (String::new(), String::new()));

            // Fallback to internal `info/mapName` and `info/streetName`
            if name.is_empty() {
                if let Some(info_id) = tree.child(node_id, "info") {
                    if let Some(mn_id) = tree.child(info_id, "mapName") {
                        if let Some(Value::Text(s)) = &tree.get(mn_id).value {
                            name = s.clone();
                        }
                    }
                    if let Some(sn_id) = tree.child(info_id, "streetName") {
                        if let Some(Value::Text(s)) = &tree.get(sn_id).value {
                            street = s.clone();
                        }
                    }
                }
            }

            if name.is_empty() {
                name = format!("Map {raw_id}");
            }

            let summary = MapSummary {
                id: raw_id.clone(),
                name,
                street_name: street,
                img_node: node_id,
            };

            catalog.entries.insert(raw_id.clone(), summary);
            catalog.sorted_ids.push(raw_id);
        }

        catalog.sorted_ids.sort();
        catalog.sorted_ids.dedup();
        catalog
    }
}
