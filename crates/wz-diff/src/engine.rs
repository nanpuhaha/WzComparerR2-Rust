//! Rayon-accelerated parallel WZ tree diff engine.
//!
//! Matches nodes by key (name), traverses hierarchies in parallel, computes
//! xxHash3-64 checksums for assets, and extracts numerical property deltas.

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;
use wz_core::node::{NodeData, NodeId, Value};
use wz_core::structure::Structure;
use wz_core::tree::Tree;

use crate::hash::{format_hash64, hash_xxh3_64};
use crate::node_diff::{AssetDiff, DiffEntry, DiffKind, WzDiffResult};
use crate::options::DiffOptions;
use crate::value_diff::compare_values;

/// The core diff engine for comparing WZ trees and structures.
#[derive(Debug, Default)]
pub struct WzDiffer {
    options: DiffOptions,
}

impl WzDiffer {
    /// Create a new differ with default options.
    pub fn new() -> Self {
        Self {
            options: DiffOptions::default(),
        }
    }

    /// Create a new differ with custom options.
    pub fn with_options(options: DiffOptions) -> Self {
        Self { options }
    }

    /// Compare two loaded [`Structure`] archives and produce a comprehensive [`WzDiffResult`].
    pub fn diff_structures(
        &self,
        old_wz: &mut Structure,
        new_wz: &mut Structure,
        old_name: &str,
        new_name: &str,
    ) -> WzDiffResult {
        // Build image name mappings
        let old_images: BTreeMap<String, usize> = old_wz
            .images
            .iter()
            .enumerate()
            .map(|(idx, meta)| (meta.name.clone(), idx))
            .collect();

        let new_images: BTreeMap<String, usize> = new_wz
            .images
            .iter()
            .enumerate()
            .map(|(idx, meta)| (meta.name.clone(), idx))
            .collect();

        let all_image_names: BTreeSet<String> = old_images
            .keys()
            .chain(new_images.keys())
            .cloned()
            .collect();

        // Separate image names into Added, Removed, and Both
        let mut removed_img_indices = Vec::new();
        let mut added_img_indices = Vec::new();
        let mut matched_pairs = Vec::new();

        for name in all_image_names {
            match (old_images.get(&name), new_images.get(&name)) {
                (Some(&old_idx), None) => {
                    removed_img_indices.push(old_idx);
                }
                (None, Some(&new_idx)) => {
                    added_img_indices.push(new_idx);
                }
                (Some(&old_idx), Some(&new_idx)) => {
                    matched_pairs.push((old_idx, new_idx));
                }
                (None, None) => unreachable!(),
            }
        }

        // 1. Collect removed image trees
        let mut all_entries = Vec::new();
        for old_idx in removed_img_indices {
            let _ = old_wz.extract_image(old_idx);
            let root_id = old_wz.images[old_idx].root;
            let path = old_wz.images[old_idx].name.clone();
            self.collect_subtree(
                &old_wz.tree,
                root_id,
                &path,
                DiffKind::Removed,
                &mut all_entries,
            );
        }

        // 2. Collect added image trees
        for new_idx in added_img_indices {
            let _ = new_wz.extract_image(new_idx);
            let root_id = new_wz.images[new_idx].root;
            let path = new_wz.images[new_idx].name.clone();
            self.collect_subtree(
                &new_wz.tree,
                root_id,
                &path,
                DiffKind::Added,
                &mut all_entries,
            );
        }

        // 3. For matched images, extract them first sequentially to satisfy mutability,
        // then parallel-diff their subtrees with Rayon.
        for &(old_idx, new_idx) in &matched_pairs {
            let _ = old_wz.extract_image(old_idx);
            let _ = new_wz.extract_image(new_idx);
        }

        // Borrow shared immutables for the Rayon worker threads
        let old_tree = &old_wz.tree;
        let new_tree = &new_wz.tree;
        let old_image_metas = &old_wz.images;
        let new_image_metas = &new_wz.images;

        // Diff matched subtrees in parallel across images using Rayon
        let matched_entries: Vec<DiffEntry> = matched_pairs
            .into_par_iter()
            .flat_map(|(old_idx, new_idx)| {
                let old_root = old_image_metas[old_idx].root;
                let new_root = new_image_metas[new_idx].root;
                let base_path = &old_image_metas[old_idx].name;

                self.diff_node_subtrees(old_tree, old_root, new_tree, new_root, base_path)
            })
            .collect();

        all_entries.extend(matched_entries);

        // Apply filters
        all_entries.retain(|e| {
            if !self.options.matches_filter(&e.path) {
                return false;
            }
            if self.options.numeric_only
                && e.value_diff
                    .as_ref()
                    .is_none_or(|v| !matches!(v, crate::value_diff::ValueDiff::Numeric(_)))
            {
                return false;
            }
            if self.options.asset_only && e.asset_diff.is_none() {
                return false;
            }
            true
        });

        WzDiffResult::new(old_name, new_name, all_entries)
    }

    /// Compare two in-memory property trees directly from their root nodes.
    pub fn diff_trees(
        &self,
        old_tree: &Tree,
        old_root: NodeId,
        new_tree: &Tree,
        new_root: NodeId,
        base_path: &str,
    ) -> Vec<DiffEntry> {
        let mut entries =
            self.diff_node_subtrees(old_tree, old_root, new_tree, new_root, base_path);

        entries.retain(|e| {
            if !self.options.matches_filter(&e.path) {
                return false;
            }
            if self.options.numeric_only
                && e.value_diff
                    .as_ref()
                    .is_none_or(|v| !matches!(v, crate::value_diff::ValueDiff::Numeric(_)))
            {
                return false;
            }
            if self.options.asset_only && e.asset_diff.is_none() {
                return false;
            }
            true
        });

        entries
    }

    /// Recursively diff two node subtrees. Uses Rayon when child count exceeds `parallel_threshold`.
    fn diff_node_subtrees(
        &self,
        old_tree: &Tree,
        old_node: NodeId,
        new_tree: &Tree,
        new_node: NodeId,
        current_path: &str,
    ) -> Vec<DiffEntry> {
        let old_data = old_tree.get(old_node);
        let new_data = new_tree.get(new_node);

        let mut entries = Vec::new();

        // 1. Compare node values/assets if both have a value or if value presence changed
        if let Some(entry) = self.compare_node_values(old_data, new_data, current_path) {
            entries.push(entry);
        }

        // If subproperty comparison is disabled, stop here
        if !self.options.compare_subproperties {
            return entries;
        }

        // 2. Map direct children by name
        let old_children: BTreeMap<&str, NodeId> = old_data
            .children
            .iter()
            .map(|&cid| (old_tree.get(cid).text.as_str(), cid))
            .collect();

        let new_children: BTreeMap<&str, NodeId> = new_data
            .children
            .iter()
            .map(|&cid| (new_tree.get(cid).text.as_str(), cid))
            .collect();

        let all_child_names: BTreeSet<&str> = old_children
            .keys()
            .chain(new_children.keys())
            .copied()
            .collect();

        let mut child_matched = Vec::new();
        let mut child_removed = Vec::new();
        let mut child_added = Vec::new();

        for name in all_child_names {
            match (old_children.get(name), new_children.get(name)) {
                (Some(&o_id), None) => child_removed.push((name, o_id)),
                (None, Some(&n_id)) => child_added.push((name, n_id)),
                (Some(&o_id), Some(&n_id)) => child_matched.push((name, o_id, n_id)),
                (None, None) => unreachable!(),
            }
        }

        // Collect removed children
        for (name, o_id) in child_removed {
            let child_path = format!("{current_path}/{name}");
            self.collect_subtree(old_tree, o_id, &child_path, DiffKind::Removed, &mut entries);
        }

        // Collect added children
        for (name, n_id) in child_added {
            let child_path = format!("{current_path}/{name}");
            self.collect_subtree(new_tree, n_id, &child_path, DiffKind::Added, &mut entries);
        }

        // Diff matched children: use Rayon parallel iteration if child count exceeds threshold
        if child_matched.len() >= self.options.parallel_threshold {
            let parallel_entries: Vec<DiffEntry> = child_matched
                .into_par_iter()
                .flat_map(|(name, o_id, n_id)| {
                    let child_path = format!("{current_path}/{name}");
                    self.diff_node_subtrees(old_tree, o_id, new_tree, n_id, &child_path)
                })
                .collect();
            entries.extend(parallel_entries);
        } else {
            for (name, o_id, n_id) in child_matched {
                let child_path = format!("{current_path}/{name}");
                let child_entries =
                    self.diff_node_subtrees(old_tree, o_id, new_tree, n_id, &child_path);
                entries.extend(child_entries);
            }
        }

        entries
    }

    /// Compare values or assets between two nodes.
    fn compare_node_values(
        &self,
        old_data: &NodeData,
        new_data: &NodeData,
        path: &str,
    ) -> Option<DiffEntry> {
        match (&old_data.value, &new_data.value) {
            (None, None) => None,
            (Some(old_val), None) => Some(DiffEntry::removed(
                path,
                old_val.xml_tag(),
                Some(old_val.to_dump_string()),
            )),
            (None, Some(new_val)) => Some(DiffEntry::added(
                path,
                new_val.xml_tag(),
                Some(new_val.to_dump_string()),
            )),
            (Some(old_val), Some(new_val)) => {
                // Check if they are assets (Canvas, Sound, Blob)
                if let (Value::Canvas(old_c), Value::Canvas(new_c)) = (old_val, new_val) {
                    let dim_differ = (old_c.width, old_c.height) != (new_c.width, new_c.height);
                    let fmt_differ = old_c.format != new_c.format;
                    let data_len_differ = old_c.data_len != new_c.data_len;

                    // If dimensions or formats differ, or if data length differs
                    if dim_differ || fmt_differ || data_len_differ {
                        let asset_diff = AssetDiff::Canvas {
                            old_dimensions: Some((old_c.width, old_c.height)),
                            new_dimensions: Some((new_c.width, new_c.height)),
                            old_format: Some(format!("{:?}", old_c.format)),
                            new_format: Some(format!("{:?}", new_c.format)),
                            old_hash: None,
                            new_hash: None,
                            hash_matched: false,
                        };
                        return Some(DiffEntry::modified(
                            path,
                            "canvas",
                            Some(old_val.to_dump_string()),
                            Some(new_val.to_dump_string()),
                            None,
                            Some(asset_diff),
                        ));
                    }
                    return None;
                }

                if let (Value::Sound(old_s), Value::Sound(new_s)) = (old_val, new_val) {
                    let len_differ = old_s.data_len != new_s.data_len;
                    let ms_differ = old_s.ms != new_s.ms;
                    if len_differ || ms_differ {
                        let asset_diff = AssetDiff::Sound {
                            old_data_len: Some(old_s.data_len),
                            new_data_len: Some(new_s.data_len),
                            old_ms: Some(old_s.ms),
                            new_ms: Some(new_s.ms),
                            old_hash: None,
                            new_hash: None,
                            hash_matched: false,
                        };
                        return Some(DiffEntry::modified(
                            path,
                            "sound",
                            Some(old_val.to_dump_string()),
                            Some(new_val.to_dump_string()),
                            None,
                            Some(asset_diff),
                        ));
                    }
                    return None;
                }

                if let (Value::Raw(old_r), Value::Raw(new_r)) = (old_val, new_val) {
                    if old_r.data_len != new_r.data_len {
                        let asset_diff = AssetDiff::Blob {
                            old_len: Some(old_r.data_len),
                            new_len: Some(new_r.data_len),
                            old_hash: None,
                            new_hash: None,
                            hash_matched: false,
                        };
                        return Some(DiffEntry::modified(
                            path,
                            "raw",
                            Some(old_val.to_dump_string()),
                            Some(new_val.to_dump_string()),
                            None,
                            Some(asset_diff),
                        ));
                    }
                    return None;
                }

                // General scalar / string / vector / UOL comparison
                compare_values(old_val, new_val).map(|val_diff| {
                    DiffEntry::modified(
                        path,
                        new_val.xml_tag(),
                        Some(old_val.to_dump_string()),
                        Some(new_val.to_dump_string()),
                        Some(val_diff),
                        None,
                    )
                })
            }
        }
    }

    /// Recursively collect all nodes in a subtree as Added or Removed.
    fn collect_subtree(
        &self,
        tree: &Tree,
        node: NodeId,
        current_path: &str,
        kind: DiffKind,
        entries: &mut Vec<DiffEntry>,
    ) {
        let data = tree.get(node);
        let node_type = data
            .value
            .as_ref()
            .map(|v| v.xml_tag())
            .unwrap_or("property");
        let repr = data.value.as_ref().map(|v| v.to_dump_string());

        match kind {
            DiffKind::Added => entries.push(DiffEntry::added(current_path, node_type, repr)),
            DiffKind::Removed => entries.push(DiffEntry::removed(current_path, node_type, repr)),
            DiffKind::Modified => {}
        }

        for &child in &data.children {
            let child_name = &tree.get(child).text;
            let child_path = format!("{current_path}/{child_name}");
            self.collect_subtree(tree, child, &child_path, kind, entries);
        }
    }

    /// Compare canvas payload bytes using xxHash3-64.
    pub fn compare_canvas_bytes(
        &self,
        path: &str,
        old_bytes: &[u8],
        new_bytes: &[u8],
        old_dims: (i32, i32),
        new_dims: (i32, i32),
    ) -> Option<DiffEntry> {
        let old_hash = hash_xxh3_64(old_bytes);
        let new_hash = hash_xxh3_64(new_bytes);

        if old_hash != new_hash || old_dims != new_dims {
            let asset_diff = AssetDiff::Canvas {
                old_dimensions: Some(old_dims),
                new_dimensions: Some(new_dims),
                old_format: None,
                new_format: None,
                old_hash: Some(format_hash64(old_hash)),
                new_hash: Some(format_hash64(new_hash)),
                hash_matched: old_hash == new_hash,
            };
            Some(DiffEntry::modified(
                path,
                "canvas",
                Some(format!("{}x{}", old_dims.0, old_dims.1)),
                Some(format!("{}x{}", new_dims.0, new_dims.1)),
                None,
                Some(asset_diff),
            ))
        } else {
            None
        }
    }

    /// Compare sound payload bytes using xxHash3-64.
    pub fn compare_sound_bytes(
        &self,
        path: &str,
        old_bytes: &[u8],
        new_bytes: &[u8],
        old_ms: u32,
        new_ms: u32,
    ) -> Option<DiffEntry> {
        let old_hash = hash_xxh3_64(old_bytes);
        let new_hash = hash_xxh3_64(new_bytes);

        if old_hash != new_hash || old_ms != new_ms {
            let asset_diff = AssetDiff::Sound {
                old_data_len: Some(old_bytes.len() as u32),
                new_data_len: Some(new_bytes.len() as u32),
                old_ms: Some(old_ms),
                new_ms: Some(new_ms),
                old_hash: Some(format_hash64(old_hash)),
                new_hash: Some(format_hash64(new_hash)),
                hash_matched: old_hash == new_hash,
            };
            Some(DiffEntry::modified(
                path,
                "sound",
                Some(format!("{old_ms}ms")),
                Some(format!("{new_ms}ms")),
                None,
                Some(asset_diff),
            ))
        } else {
            None
        }
    }
}
