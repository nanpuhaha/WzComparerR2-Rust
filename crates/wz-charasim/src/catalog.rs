//! Catalog and search index for MapleStory Character, Item, and String WZ data.
//!
//! Provides fast indexed lookups by part kind, numeric item ID, and partial name search,
//! as well as automatic loading of avatar parts and gear tooltips from live WZ trees.

use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;
use wz_model::equip::Equip;
use wz_model::string_table::StringTable;

use crate::avatar::{AvatarPart, AvatarPartKind};
use crate::error::{CharasimError, Result};
use crate::tooltip::{GearTooltipBuilder, TooltipData};

/// Metadata entry for an indexed character part or item.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CatalogEntry {
    /// Numeric MapleStory asset ID (e.g. 1040000, 2000, 30000).
    pub id: u32,
    /// Classified avatar part kind.
    pub kind: AvatarPartKind,
    /// Resolved localized display name.
    pub name: String,
    /// Optional description or flavor text.
    pub desc: Option<String>,
    /// Handle to `.img` property root node in WZ tree.
    #[cfg_attr(feature = "serde", serde(skip, default = "default_node_id"))]
    pub img_node: NodeId,
    /// Handle to preview icon canvas node (e.g. `info/icon`).
    #[cfg_attr(feature = "serde", serde(skip))]
    pub icon_node: Option<NodeId>,
}

/// Catalog search and indexing registry for MapleStory WZ data.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WzCatalog {
    entries: HashMap<u32, CatalogEntry>,
    by_kind: HashMap<AvatarPartKind, Vec<u32>>,
}

fn default_node_id() -> NodeId {
    NodeId(0)
}

impl WzCatalog {
    /// Create an empty catalog registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of indexed entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if catalog contains no items.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Retrieve an entry by its numeric asset ID.
    pub fn get(&self, id: u32) -> Option<&CatalogEntry> {
        self.entries.get(&id)
    }

    /// List all entries matching a specific part category, sorted by ID.
    pub fn list_by_kind(&self, kind: AvatarPartKind) -> Vec<&CatalogEntry> {
        if let Some(ids) = self.by_kind.get(&kind) {
            ids.iter().filter_map(|id| self.entries.get(id)).collect()
        } else {
            Vec::new()
        }
    }

    /// Search indexed entries by query text (matches ID or partial name) with optional category filter.
    pub fn search(&self, query: &str, kind_filter: Option<AvatarPartKind>) -> Vec<&CatalogEntry> {
        let query_clean = query.trim().to_lowercase();
        let target_pool: Box<dyn Iterator<Item = &CatalogEntry>> = match kind_filter {
            Some(kind) => Box::new(self.list_by_kind(kind).into_iter()),
            None => Box::new(self.entries.values()),
        };

        if query_clean.is_empty() {
            let mut list: Vec<&CatalogEntry> = target_pool.collect();
            list.sort_by_key(|e| e.id);
            return list;
        }

        let mut results: Vec<&CatalogEntry> = target_pool
            .filter(|e| {
                e.id.to_string().contains(&query_clean)
                    || e.name.to_lowercase().contains(&query_clean)
                    || e.desc
                        .as_ref()
                        .map(|d| d.to_lowercase().contains(&query_clean))
                        .unwrap_or(false)
            })
            .collect();

        results.sort_by_key(|e| e.id);
        results
    }

    /// Index a `Character.wz` tree into the catalog.
    ///
    /// Scans child directories (e.g. `Cap`, `Coat`, `Pants`, `Hair`, `Face`, etc.)
    /// for `.img` property files and links string table entries if available.
    pub fn index_character_tree(&mut self, tree: &Tree, string_table: Option<&StringTable>) {
        if tree.is_empty() {
            return;
        }
        let root = NodeId(0);
        self.index_node_recursive(tree, root, string_table);
    }

    /// Index an `Item.wz` tree into the catalog.
    pub fn index_item_tree(&mut self, tree: &Tree, string_table: Option<&StringTable>) {
        if tree.is_empty() {
            return;
        }
        let root = NodeId(0);
        self.index_node_recursive(tree, root, string_table);
    }

    /// Recursively search for `.img` asset nodes and add them to the catalog.
    fn index_node_recursive(
        &mut self,
        tree: &Tree,
        current: NodeId,
        string_table: Option<&StringTable>,
    ) {
        let current_node = tree.get(current);

        for &child_id in &current_node.children {
            let child = tree.get(child_id);
            let name = &child.text;

            if name.ends_with(".img") {
                if let Ok(id) = name.trim_end_matches(".img").parse::<u32>() {
                    self.insert_entry(tree, child_id, id, string_table);
                }
            } else if !child.children.is_empty() {
                self.index_node_recursive(tree, child_id, string_table);
            }
        }
    }

    /// Parse and register a single `.img` entry into the catalog.
    fn insert_entry(
        &mut self,
        tree: &Tree,
        img_node: NodeId,
        id: u32,
        string_table: Option<&StringTable>,
    ) {
        let kind = AvatarPartKind::from_id(id);
        let mut icon_node = None;
        let mut info_name = None;
        let mut info_desc = None;

        if let Some(info_id) = tree.child(img_node, "info") {
            for &child_id in &tree.get(info_id).children {
                let prop = tree.get(child_id);
                match prop.text.as_str() {
                    "icon" if icon_node.is_none() => {
                        icon_node = Some(child_id);
                    }
                    "iconRaw" => {
                        if icon_node.is_none() {
                            icon_node = Some(child_id);
                        }
                    }
                    "name" => {
                        if let Some(Value::Text(s)) = &prop.value {
                            info_name = Some(s.clone());
                        }
                    }
                    "desc" => {
                        if let Some(Value::Text(s)) = &prop.value {
                            info_desc = Some(s.clone());
                        }
                    }
                    _ => {}
                }
            }
        }

        // Resolve name: StringTable -> info/name -> Default fallback
        let st_name = string_table.and_then(|st| {
            st.get_equip(id)
                .and_then(|e| e.name.clone())
                .or_else(|| st.get_item(id).and_then(|e| e.name.clone()))
        });
        let resolved_name = st_name
            .or(info_name)
            .unwrap_or_else(|| format!("{:?} #{}", kind, id));

        let st_desc = string_table.and_then(|st| {
            st.get_equip(id)
                .and_then(|e| e.desc.clone())
                .or_else(|| st.get_item(id).and_then(|e| e.desc.clone()))
        });
        let resolved_desc = st_desc.or(info_desc);
        let entry = CatalogEntry {
            id,
            kind,
            name: resolved_name,
            desc: resolved_desc,
            img_node,
            icon_node,
        };

        self.entries.insert(id, entry);
        let list = self.by_kind.entry(kind).or_default();
        if !list.contains(&id) {
            list.push(id);
            list.sort_unstable();
        }
    }

    /// Load an `AvatarPart` from the WZ tree for an indexed item ID.
    pub fn load_part(&self, tree: &Tree, id: u32) -> Result<AvatarPart> {
        let entry = self.entries.get(&id).ok_or_else(|| {
            CharasimError::not_found(format!("Part ID {} not found in catalog", id))
        })?;
        AvatarPart::from_wz_node(tree, entry.img_node)
    }

    /// Load a complete `TooltipData` for an equipment item ID.
    pub fn load_gear_tooltip(
        &self,
        tree: &Tree,
        id: u32,
        string_table: Option<&StringTable>,
    ) -> Result<TooltipData> {
        let entry = self.entries.get(&id).ok_or_else(|| {
            CharasimError::not_found(format!("Item ID {} not found in catalog", id))
        })?;

        let equip = Equip::from_wz_node(tree, entry.img_node, string_table)
            .map_err(|e| CharasimError::invalid(format!("Failed to parse Equip: {}", e)))?;

        let mut tooltip = GearTooltipBuilder::new(equip).build();
        // Ensure icon node handle is forwarded if present
        if let Some(icon) = entry.icon_node {
            tooltip.icon.node_id = Some(icon);
        }

        Ok(tooltip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::node::Value;

    #[test]
    fn test_catalog_indexing_and_search() {
        let mut tree = Tree::new();
        let root = tree.alloc("Character.wz");
        let coat_dir = tree.add_child(root, "Coat");

        let coat_node = tree.add_child(coat_dir, "01040000.img");
        let info = tree.add_child(coat_node, "info");
        let name_node = tree.add_child(info, "name");
        tree.get_mut(name_node).value = Some(Value::Text("파란색 수련복".to_string()));
        let desc_node = tree.add_child(info, "desc");
        tree.get_mut(desc_node).value = Some(Value::Text("초보자를 위한 수련복".to_string()));

        let mut catalog = WzCatalog::new();
        catalog.index_character_tree(&tree, None);

        assert_eq!(catalog.len(), 1);
        let entry = catalog.get(1040000).expect("Entry 1040000 should exist");
        assert_eq!(entry.kind, AvatarPartKind::Coat);
        assert_eq!(entry.name, "파란색 수련복");

        // Search test
        let results = catalog.search("수련복", None);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, 1040000);

        let filtered = catalog.search("수련복", Some(AvatarPartKind::Coat));
        assert_eq!(filtered.len(), 1);

        let filtered_empty = catalog.search("수련복", Some(AvatarPartKind::Cap));
        assert!(filtered_empty.is_empty());

        // Part loading test
        let part = catalog
            .load_part(&tree, 1040000)
            .expect("load_part should succeed");
        assert_eq!(part.id, 1040000);
        assert_eq!(part.kind, AvatarPartKind::Coat);
    }
}
