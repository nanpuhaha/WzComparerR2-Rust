//! Arena-backed property tree with parent links.
//!
//! WZ is a *graph* dressed up as a tree: `UOL` values and `_inlink` /
//! `_outlink` references point at arbitrary nodes, and the dumpers walk upward
//! to compute output paths. Modelling that with nested `Box`es would need
//! pervasive `Rc<RefCell<..>>`, so nodes live in a flat `Vec` and are addressed
//! by index.

use crate::node::{NodeData, NodeId};

/// A flat arena of [`NodeData`] with parent/child links.
#[derive(Debug, Default)]
pub struct Tree {
    nodes: Vec<NodeData>,
}

impl Tree {
    pub fn new() -> Self {
        Tree { nodes: Vec::new() }
    }

    /// Number of live nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Allocate a detached node.
    pub fn alloc<S: Into<String>>(&mut self, text: S) -> NodeId {
        self.nodes.push(NodeData::new(text));
        NodeId(self.nodes.len() - 1)
    }

    /// Borrow a node.
    pub fn get(&self, id: NodeId) -> &NodeData {
        &self.nodes[id.0]
    }

    /// Borrow a node mutably.
    pub fn get_mut(&mut self, id: NodeId) -> &mut NodeData {
        &mut self.nodes[id.0]
    }

    /// Allocate a node and attach it to `parent`.
    pub fn add_child<S: Into<String>>(&mut self, parent: NodeId, text: S) -> NodeId {
        let id = self.alloc(text);
        self.attach(parent, id);
        id
    }

    /// Attach an existing node to `parent`.
    ///
    /// Reparenting moves the node, matching `WzNodeCollection.Add`'s behaviour of
    /// detaching from a previous parent first.
    pub fn attach(&mut self, parent: NodeId, child: NodeId) {
        if let Some(old) = self.nodes[child.0].parent {
            if old != parent {
                self.nodes[old.0].children.retain(|&c| c != child);
            }
        }
        self.nodes[child.0].parent = Some(parent);
        if !self.nodes[parent.0].children.contains(&child) {
            self.nodes[parent.0].children.push(child);
        }
    }

    /// Remove every child of `parent`.
    pub fn clear_children(&mut self, parent: NodeId) {
        for c in std::mem::take(&mut self.nodes[parent.0].children) {
            self.nodes[c.0].parent = None;
        }
    }

    /// Recursively clears and deallocates all descendants under `parent`.
    ///
    /// Clears the `value` and `children` of each descendant node to immediately
    /// release memory (such as large Canvas bitmaps and property trees) in
    /// streaming workloads, and disconnects them from `parent`.
    pub fn prune_subtree(&mut self, parent: NodeId) {
        let mut stack = std::mem::take(&mut self.nodes[parent.0].children);
        while let Some(child_id) = stack.pop() {
            let child = &mut self.nodes[child_id.0];
            child.parent = None;
            child.value = None;
            let grand_children = std::mem::take(&mut child.children);
            stack.extend(grand_children);
        }
    }

    /// Run a mutation against one existing node and roll back appended nodes
    /// plus that node's state when the operation fails.
    ///
    /// The operation may add nodes under `root` and update `root` itself. It
    /// must not reparent nodes that existed before the checkpoint.
    pub(crate) fn transaction<T, E>(
        &mut self,
        root: NodeId,
        operation: impl FnOnce(&mut Self) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let node_count = self.nodes.len();
        let root_snapshot = self.nodes[root.0].clone();
        match operation(self) {
            Ok(value) => Ok(value),
            Err(error) => {
                self.nodes.truncate(node_count);
                self.nodes[root.0] = root_snapshot;
                Err(error)
            }
        }
    }

    /// Look up a direct child by exact name.
    ///
    /// Returns the *last* match, matching `WzNodeCollection`'s reverse linear
    /// scan — duplicate names do occur in the wild.
    pub fn child(&self, parent: NodeId, name: &str) -> Option<NodeId> {
        self.nodes[parent.0]
            .children
            .iter()
            .rev()
            .copied()
            .find(|&c| self.nodes[c.0].text == name)
    }

    /// Case-insensitive lookup, used by `.wz` folder resolution.
    pub fn child_ignore_case(&self, parent: NodeId, name: &str) -> Option<NodeId> {
        self.nodes[parent.0]
            .children
            .iter()
            .copied()
            .find(|&c| self.nodes[c.0].text.eq_ignore_ascii_case(name))
    }

    /// Follow a `\`-separated path from `from`, returning the final node.
    pub fn find_path(&self, from: NodeId, path: &str) -> Option<NodeId> {
        let mut cur = Some(from);
        for part in path.split(['\\', '/']) {
            if part.is_empty() {
                continue;
            }
            cur = cur.and_then(|c| self.child(c, part));
            cur?;
        }
        cur
    }

    /// Follow a `/`-separated path segment list from `from`.
    pub fn find_segments(&self, from: NodeId, segments: &[&str]) -> Option<NodeId> {
        let mut cur = from;
        for part in segments {
            if part.is_empty() {
                continue;
            }
            cur = self.child(cur, part)?;
        }
        Some(cur)
    }

    /// `Wz_Node.FullPath`: every ancestor name joined with `\`.
    pub fn full_path(&self, id: NodeId) -> String {
        let mut parts = Vec::new();
        let mut cur = Some(id);
        while let Some(n) = cur {
            parts.push(self.nodes[n.0].text.clone());
            cur = self.nodes[n.0].parent;
        }
        parts.reverse();
        parts.join("\\")
    }

    /// Ancestor names joined with `/`, as used by `UOL` and `_inlink` paths.
    pub fn slash_path(&self, id: NodeId) -> String {
        let mut parts = Vec::new();
        let mut cur = Some(id);
        while let Some(n) = cur {
            parts.push(self.nodes[n.0].text.clone());
            cur = self.nodes[n.0].parent;
        }
        parts.reverse();
        parts.join("/")
    }

    /// Name of the nearest ancestor (or self) that stands for a `.img`.
    pub fn owning_image_node(&self, id: NodeId) -> Option<NodeId> {
        let mut cur = Some(id);
        while let Some(n) = cur {
            if self.nodes[n.0].image.is_some() {
                return Some(n);
            }
            cur = self.nodes[n.0].parent;
        }
        None
    }

    /// The `.img` index owning `id`, if any.
    pub fn image_of(&self, id: NodeId) -> Option<usize> {
        let mut cur = Some(id);
        while let Some(n) = cur {
            if let Some(i) = self.nodes[n.0].image {
                return Some(i);
            }
            cur = self.nodes[n.0].parent;
        }
        None
    }

    /// Depth-first walk over `id` and its descendants.
    pub fn walk(&self, id: NodeId, f: &mut impl FnMut(NodeId, &NodeData)) {
        f(id, &self.nodes[id.0]);
        for i in 0..self.nodes[id.0].children.len() {
            let c = self.nodes[id.0].children[i];
            self.walk(c, f);
        }
    }

    /// Total number of nodes under `id`, including `id`.
    pub fn count(&self, id: NodeId) -> usize {
        let mut n = 1;
        for &c in &self.nodes[id.0].children {
            n += self.count(c);
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::Value;

    #[test]
    fn child_lookup_returns_last_match() {
        let mut t = Tree::new();
        let root = t.alloc("root");
        let a = t.add_child(root, "dup");
        t.get_mut(a).value = Some(Value::Int(1));
        let b = t.add_child(root, "dup");
        t.get_mut(b).value = Some(Value::Int(2));

        let found = t.child(root, "dup").unwrap();
        assert_eq!(found, b, "duplicate names resolve to the last one");
        assert_eq!(t.child(root, "nope"), None);
    }

    #[test]
    fn paths_and_ownership() {
        let mut t = Tree::new();
        let img = t.alloc("Base.img");
        t.get_mut(img).image = Some(3);
        let dir = t.add_child(img, "Item");
        let leaf = t.add_child(dir, "100.img");

        assert_eq!(t.full_path(leaf), "Base.img\\Item\\100.img");
        assert_eq!(t.slash_path(leaf), "Base.img/Item/100.img");
        assert_eq!(t.owning_image_node(leaf), Some(img));
        assert_eq!(t.image_of(leaf), Some(3));
        assert_eq!(t.find_path(img, "Item\\100.img"), Some(leaf));
        assert_eq!(t.find_path(img, "Item\\nope"), None);
        assert_eq!(t.count(img), 3);
    }

    #[test]
    fn reparenting_detaches() {
        let mut t = Tree::new();
        let a = t.alloc("a");
        let b = t.alloc("b");
        let c = t.add_child(a, "c");
        t.attach(b, c);
        assert_eq!(t.get(a).children, vec![]);
        assert_eq!(t.get(b).children, vec![c]);
        assert_eq!(t.get(c).parent, Some(b));
    }

    #[test]
    fn prune_subtree_deallocates_recursively() {
        let mut t = Tree::new();
        let root = t.alloc("root");
        let sub = t.add_child(root, "sub");
        t.get_mut(sub).value = Some(Value::Int(42));
        let leaf = t.add_child(sub, "leaf");
        t.get_mut(leaf).value = Some(Value::Text("large payload".into()));

        assert_eq!(t.get(root).children.len(), 1);
        assert!(t.get(sub).value.is_some());
        assert!(t.get(leaf).value.is_some());

        t.prune_subtree(root);

        assert_eq!(t.get(root).children.len(), 0);
        assert!(t.get(sub).value.is_none());
        assert_eq!(t.get(sub).children.len(), 0);
        assert!(t.get(leaf).value.is_none());
    }
}
