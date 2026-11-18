//! Link and reference resolvers for WZ properties.
//!
//! MapleStory WZ files use three main mechanisms for deduplication and referencing:
//! 1. `UOL` (Unit Of Link): A property node holding a relative path string (e.g. `../0/body`).
//! 2. `_inlink`: A string property inside a Canvas pointing to another path inside the same `.img`.
//! 3. `_outlink`: A string property pointing to an absolute path across the entire WZ archive.
//!
//! This module resolves these references safely, with cycle detection and depth limiting.

use std::collections::HashSet;
use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;

use crate::error::{ModelError, Result};
use crate::util::value_as_str;

/// Maximum link resolution depth to prevent infinite recursion and cyclic references.
pub const MAX_LINK_DEPTH: usize = 32;

/// Resolver for UOL and Canvas inlink/outlink references.
#[derive(Debug, Clone, Copy, Default)]
pub struct LinkResolver {
    /// Maximum recursive depth allowed before failing with [`ModelError::CyclicLink`].
    pub max_depth: usize,
}

impl LinkResolver {
    /// Create a new resolver with default max depth (32).
    pub fn new() -> Self {
        Self {
            max_depth: MAX_LINK_DEPTH,
        }
    }

    /// Set a custom max resolution depth.
    pub fn with_max_depth(mut self, depth: usize) -> Self {
        self.max_depth = depth;
        self
    }

    /// Resolve a `UOL` node in the tree to its final destination node.
    ///
    /// If the target is itself another UOL, it follows the chain up to `max_depth`.
    pub fn resolve_uol(&self, tree: &Tree, uol_node: NodeId) -> Result<NodeId> {
        let mut current = uol_node;
        let mut visited = HashSet::new();
        let mut depth = 0;

        loop {
            if depth >= self.max_depth {
                return Err(ModelError::CyclicLink {
                    path: tree.slash_path(current),
                });
            }

            if !visited.insert(current) {
                return Err(ModelError::CyclicLink {
                    path: tree.slash_path(current),
                });
            }

            let node_data = tree.get(current);
            let uol_path = match &node_data.value {
                Some(Value::Uol(path)) => path.as_str(),
                _ => return Ok(current), // Found non-UOL target
            };

            // UOL paths are relative to the UOL node's parent.
            let start = node_data.parent.ok_or_else(|| ModelError::NodeNotFound {
                path: format!("{}/parent", tree.slash_path(current)),
            })?;

            current = self
                .navigate_path(tree, start, uol_path)
                .ok_or_else(|| ModelError::NodeNotFound {
                    path: format!("{}/{}", tree.slash_path(start), uol_path),
                })?;

            depth += 1;
        }
    }

    /// Navigate a path containing `..`, `.`, and names separated by `/` or `\\`.
    pub fn navigate_path(&self, tree: &Tree, from: NodeId, path: &str) -> Option<NodeId> {
        let mut cur = from;
        for part in path.split(['/', '\\']) {
            let trimmed = part.trim();
            if trimmed.is_empty() || trimmed == "." {
                continue;
            }
            if trimmed == ".." {
                cur = tree.get(cur).parent?;
            } else {
                cur = tree.child(cur, trimmed)?;
            }
        }
        Some(cur)
    }

    /// Resolve an `_inlink` path, which is relative to the root of the owning `.img` node.
    pub fn resolve_inlink(&self, tree: &Tree, from: NodeId, inlink_path: &str) -> Result<NodeId> {
        let img_root = tree
            .owning_image_node(from)
            .ok_or_else(|| ModelError::NodeNotFound {
                path: format!("owning image of {}", tree.slash_path(from)),
            })?;

        self.navigate_path(tree, img_root, inlink_path)
            .ok_or_else(|| ModelError::NodeNotFound {
                path: format!("{}/{}", tree.slash_path(img_root), inlink_path),
            })
    }

    /// Resolve an `_outlink` path, which starts from the root of the entire WZ tree.
    pub fn resolve_outlink(&self, tree: &Tree, root: NodeId, outlink_path: &str) -> Result<NodeId> {
        self.navigate_path(tree, root, outlink_path)
            .ok_or_else(|| ModelError::NodeNotFound {
                path: format!("{}/{}", tree.slash_path(root), outlink_path),
            })
    }

    /// Resolve a Canvas node to the actual node containing the bitmap data.
    ///
    /// Handles:
    /// 1. Node being a `Value::Uol` -> resolved via [`Self::resolve_uol`].
    /// 2. Node having an `_inlink` child property -> resolved via [`Self::resolve_inlink`].
    /// 3. Node having an `_outlink` child property -> resolved via [`Self::resolve_outlink`].
    /// 4. Direct `Value::Canvas` -> returns `node_id`.
    pub fn resolve_canvas(
        &self,
        tree: &Tree,
        node_id: NodeId,
        root_node: Option<NodeId>,
    ) -> Result<NodeId> {
        // 1. If it's a UOL node, resolve it first.
        let target = if matches!(tree.get(node_id).value, Some(Value::Uol(_))) {
            self.resolve_uol(tree, node_id)?
        } else {
            node_id
        };

        // 2. Check for `_inlink` child property
        if let Some(inlink_id) = tree.child(target, "_inlink") {
            if let Some(val) = &tree.get(inlink_id).value {
                if let Some(path) = value_as_str(val) {
                    let resolved = self.resolve_inlink(tree, target, path)?;
                    return self.resolve_canvas(tree, resolved, root_node);
                }
            }
        }

        // 3. Check for `_outlink` child property
        if let Some(outlink_id) = tree.child(target, "_outlink") {
            if let Some(root) = root_node {
                if let Some(val) = &tree.get(outlink_id).value {
                    if let Some(path) = value_as_str(val) {
                        let resolved = self.resolve_outlink(tree, root, path)?;
                        return self.resolve_canvas(tree, resolved, Some(root));
                    }
                }
            }
        }

        // 4. Return target if it contains a Canvas or directly
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::node::Value;

    #[test]
    fn test_uol_resolution() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");
        let stand = tree.add_child(root, "stand1");
        let frame0 = tree.add_child(stand, "0");
        let body = tree.add_child(frame0, "body");
        tree.get_mut(body).value = Some(Value::Int(1234));

        let frame1 = tree.add_child(stand, "1");
        let body_uol = tree.add_child(frame1, "body");
        tree.get_mut(body_uol).value = Some(Value::Uol("../0/body".to_string()));

        let resolver = LinkResolver::new();
        let resolved = resolver.resolve_uol(&tree, body_uol).unwrap();
        assert_eq!(resolved, body);
        assert_eq!(tree.get(resolved).value, Some(Value::Int(1234)));
    }

    #[test]
    fn test_uol_cycle_detection() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");
        let node_a = tree.add_child(root, "a");
        let node_b = tree.add_child(root, "b");

        // "a" points to sibling "b" (relative to parent root), "b" points to "a"
        tree.get_mut(node_a).value = Some(Value::Uol("b".to_string()));
        tree.get_mut(node_b).value = Some(Value::Uol("a".to_string()));

        let resolver = LinkResolver::new();
        let result = resolver.resolve_uol(&tree, node_a);
        assert!(matches!(result, Err(ModelError::CyclicLink { .. })));
    }

    #[test]
    fn test_inlink_resolution() {
        let mut tree = Tree::new();
        let img = tree.alloc("00002000.img");
        tree.get_mut(img).image = Some(0);

        let stand = tree.add_child(img, "stand1");
        let frame0 = tree.add_child(stand, "0");
        let arm = tree.add_child(frame0, "arm");
        tree.get_mut(arm).value = Some(Value::Int(99));

        let walk = tree.add_child(img, "walk1");
        let frame1 = tree.add_child(walk, "0");
        let arm_proxy = tree.add_child(frame1, "arm");
        let inlink_prop = tree.add_child(arm_proxy, "_inlink");
        tree.get_mut(inlink_prop).value = Some(Value::Text("stand1/0/arm".to_string()));

        let resolver = LinkResolver::new();
        let resolved = resolver.resolve_canvas(&tree, arm_proxy, None).unwrap();
        assert_eq!(resolved, arm);
    }
}
