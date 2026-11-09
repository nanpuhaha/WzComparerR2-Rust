//! `SceneNode.cs` — 부모 하나/자식 목록을 강제하는 순서 있는 씬 트리.
//!
//! 원본은 `Collection<SceneNode>` 를 상속해 네 지점에서 `Parent` 를 관리한다.
//!
//! | 동작 | 원본 | `Parent` 처리 |
//! |---|---|---|
//! | `InsertItem` | `Add`/`Insert` | 이미 부모가 있으면 **예외**, 아니면 소유자로 설정 |
//! | `SetItem` | `this[i] = item` | 이전 자식의 부모를 `null` 로, 새 자식 부모 설정 |
//! | `RemoveItem` | `RemoveAt` | 제거된 자식의 부모를 `null` (자기 자식은 유지) |
//! | `ClearItems` | `Clear` | 모든 자식의 부모를 `null` |
//!
//! `Descendants()` 는 자식 순서대로 **전위 순회**(자기 자신은 제외)한다.
//!
//! # 원본에서 고치는 것
//!
//! - 원본 `InsertItem` 은 `item.Parent != null` 만 본다. 그래서 **루트를 자신의
//!   후손 밑에 넣는 사이클**이 가능하고, 그 뒤 `Descendants()` 는 무한 재귀한다.
//!   여기서는 [`SceneTreeError::Cycle`] 로 거부한다.
//! - 인덱스 범위 오류는 `IndexOutOfRangeException` 대신
//!   [`SceneTreeError::IndexOutOfBounds`] 로 낸다.
//! - `AddRange` 는 C# 처럼 순차 추가이며, 중간에 실패하면 앞서 추가된 것은
//!   남는다(부분 적용).

/// 노드 핸들. C# 객체 참조 대응.
///
/// 인덱스만 쓰면 서로 다른 트리의 id 가 충돌하므로, 트리 식별자를 함께 담는다
/// (C# 은 객체 참조라 이 문제가 없다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SceneNodeId {
    tree: u64,
    index: u32,
}

impl SceneNodeId {
    /// 트리 내부 인덱스 (디버깅/직렬화용).
    pub fn index(self) -> u32 {
        self.index
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneTreeError {
    /// `Item already has parent.`
    AlreadyHasParent,
    /// 원본에서 막지 않는 사이클 (문서화된 차이).
    Cycle,
    IndexOutOfBounds,
    NoSuchNode,
}

impl std::fmt::Display for SceneTreeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyHasParent => f.write_str("Item already has parent."),
            Self::Cycle => f.write_str("cycle: node is an ancestor of the new parent"),
            Self::IndexOutOfBounds => f.write_str("index out of range"),
            Self::NoSuchNode => f.write_str("no such node"),
        }
    }
}

impl std::error::Error for SceneTreeError {}

#[derive(Debug, Clone)]
struct Slot<T> {
    value: T,
    parent: Option<SceneNodeId>,
    children: Vec<SceneNodeId>,
}

/// `SceneNode` 트리. 노드는 제거해도 사라지지 않고 루트가 된다 (C# 객체와 동일).
#[derive(Debug, Clone)]
pub struct SceneTree<T> {
    tree_id: u64,
    nodes: Vec<Slot<T>>,
}

impl<T> Default for SceneTree<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> SceneTree<T> {
    pub fn new() -> Self {
        static NEXT_TREE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let tree_id = NEXT_TREE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            tree_id,
            nodes: Vec::new(),
        }
    }

    /// 새 루트 노드. C# `new SceneNode()`.
    pub fn new_node(&mut self, value: T) -> SceneNodeId {
        let id = SceneNodeId {
            tree: self.tree_id,
            index: self.nodes.len() as u32,
        };
        self.nodes.push(Slot {
            value,
            parent: None,
            children: Vec::new(),
        });
        id
    }

    fn slot(&self, id: SceneNodeId) -> Option<&Slot<T>> {
        if id.tree != self.tree_id {
            return None;
        }
        self.nodes.get(id.index as usize)
    }

    fn slot_mut(&mut self, id: SceneNodeId) -> Option<&mut Slot<T>> {
        if id.tree != self.tree_id {
            return None;
        }
        self.nodes.get_mut(id.index as usize)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn contains(&self, id: SceneNodeId) -> bool {
        self.slot(id).is_some()
    }

    pub fn value(&self, id: SceneNodeId) -> Option<&T> {
        self.slot(id).map(|slot| &slot.value)
    }

    pub fn value_mut(&mut self, id: SceneNodeId) -> Option<&mut T> {
        self.slot_mut(id).map(|slot| &mut slot.value)
    }

    /// `SceneNode.Parent`.
    pub fn parent(&self, id: SceneNodeId) -> Option<SceneNodeId> {
        self.slot(id).and_then(|slot| slot.parent)
    }

    /// `SceneNode.Nodes` — 자식 목록(순서 유지).
    pub fn children(&self, id: SceneNodeId) -> &[SceneNodeId] {
        self.slot(id)
            .map(|slot| slot.children.as_slice())
            .unwrap_or(&[])
    }

    /// `InsertItem` — `Add`/`Insert`.
    pub fn add_child(
        &mut self,
        parent: SceneNodeId,
        child: SceneNodeId,
    ) -> Result<(), SceneTreeError> {
        self.add_child_at(parent, usize::MAX, child)
    }

    /// `Insert(index, item)`.
    pub fn insert_child(
        &mut self,
        parent: SceneNodeId,
        index: usize,
        child: SceneNodeId,
    ) -> Result<(), SceneTreeError> {
        self.add_child_at(parent, index, child)
    }

    /// `AddRange` — 순차 추가. 중간 실패 시 앞부분은 남는다.
    pub fn add_children(
        &mut self,
        parent: SceneNodeId,
        children: &[SceneNodeId],
    ) -> Result<(), SceneTreeError> {
        for &child in children {
            self.add_child(parent, child)?;
        }
        Ok(())
    }

    fn add_child_at(
        &mut self,
        parent: SceneNodeId,
        index: usize,
        child: SceneNodeId,
    ) -> Result<(), SceneTreeError> {
        if !self.contains(parent) || !self.contains(child) {
            return Err(SceneTreeError::NoSuchNode);
        }
        if self.slot(child).map(|slot| slot.parent.is_some()) != Some(false) {
            return Err(SceneTreeError::AlreadyHasParent);
        }
        if self.is_ancestor_or_self(child, parent) {
            return Err(SceneTreeError::Cycle);
        }
        let child_count = self.children(parent).len();
        if index != usize::MAX && index > child_count {
            return Err(SceneTreeError::IndexOutOfBounds);
        }
        let parent_slot = self.slot_mut(parent).ok_or(SceneTreeError::NoSuchNode)?;
        if index == usize::MAX {
            parent_slot.children.push(child);
        } else {
            parent_slot.children.insert(index, child);
        }
        self.slot_mut(child)
            .ok_or(SceneTreeError::NoSuchNode)?
            .parent = Some(parent);
        Ok(())
    }

    /// `SetItem` — 이전 자식의 부모를 해제하고 새 자식을 끼운다.
    pub fn set_child(
        &mut self,
        parent: SceneNodeId,
        index: usize,
        child: SceneNodeId,
    ) -> Result<(), SceneTreeError> {
        if !self.contains(parent) || !self.contains(child) {
            return Err(SceneTreeError::NoSuchNode);
        }
        if index >= self.children(parent).len() {
            return Err(SceneTreeError::IndexOutOfBounds);
        }
        if self.slot(child).map(|slot| slot.parent.is_some()) != Some(false) {
            return Err(SceneTreeError::AlreadyHasParent);
        }
        if self.is_ancestor_or_self(child, parent) {
            return Err(SceneTreeError::Cycle);
        }
        let old = self.children(parent)[index];
        self.slot_mut(old).ok_or(SceneTreeError::NoSuchNode)?.parent = None;
        self.slot_mut(parent)
            .ok_or(SceneTreeError::NoSuchNode)?
            .children[index] = child;
        self.slot_mut(child)
            .ok_or(SceneTreeError::NoSuchNode)?
            .parent = Some(parent);
        Ok(())
    }

    /// `RemoveItem` — 제거된 노드는 부모가 `None` 이 되고 자기 자식은 유지한다.
    pub fn remove_child(
        &mut self,
        parent: SceneNodeId,
        index: usize,
    ) -> Result<SceneNodeId, SceneTreeError> {
        if index >= self.children(parent).len() {
            if !self.contains(parent) {
                return Err(SceneTreeError::NoSuchNode);
            }
            return Err(SceneTreeError::IndexOutOfBounds);
        }
        let removed = self
            .slot_mut(parent)
            .ok_or(SceneTreeError::NoSuchNode)?
            .children
            .remove(index);
        self.slot_mut(removed)
            .ok_or(SceneTreeError::NoSuchNode)?
            .parent = None;
        Ok(removed)
    }

    /// `ClearItems` — 모든 자식의 부모를 해제.
    pub fn clear_children(&mut self, parent: SceneNodeId) -> Result<(), SceneTreeError> {
        let children = std::mem::take(
            &mut self
                .slot_mut(parent)
                .ok_or(SceneTreeError::NoSuchNode)?
                .children,
        );
        for child in children {
            if let Some(slot) = self.slot_mut(child) {
                slot.parent = None;
            }
        }
        Ok(())
    }

    /// `Descendants()` — 자식 순서 그대로 전위 순회(자기 자신 제외).
    pub fn descendants(&self, root: SceneNodeId) -> Vec<SceneNodeId> {
        let mut out = Vec::new();
        if !self.contains(root) {
            return out;
        }
        // 명시적 스택 대신 재귀 (사이클은 add 단계에서 막았으므로 깊이는 유한).
        for &child in self.children(root) {
            out.push(child);
            out.extend(self.descendants(child));
        }
        out
    }

    /// 루트까지의 경로 (자기 자신 → 루트 순).
    pub fn ancestors(&self, id: SceneNodeId) -> Vec<SceneNodeId> {
        let mut out = Vec::new();
        let mut current = self.parent(id);
        while let Some(node) = current {
            out.push(node);
            current = self.parent(node);
        }
        out
    }

    /// `candidate` 가 `node` 이거나 `node` 의 조상인가.
    fn is_ancestor_or_self(&self, candidate: SceneNodeId, node: SceneNodeId) -> bool {
        if candidate == node {
            return true;
        }
        let mut current = self.parent(node);
        let mut guard = self.nodes.len() + 1;
        while let Some(ancestor) = current {
            if ancestor == candidate {
                return true;
            }
            if guard == 0 {
                break;
            }
            guard -= 1;
            current = self.parent(ancestor);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree_of(labels: &[&'static str]) -> (SceneTree<&'static str>, Vec<SceneNodeId>) {
        let mut tree = SceneTree::new();
        let ids = labels.iter().map(|&label| tree.new_node(label)).collect();
        (tree, ids)
    }

    fn labels(tree: &SceneTree<&'static str>, ids: &[SceneNodeId]) -> Vec<&'static str> {
        ids.iter().map(|&id| *tree.value(id).unwrap()).collect()
    }

    #[test]
    fn new_nodes_are_roots() {
        let (tree, ids) = tree_of(&["a", "b"]);
        assert_eq!(tree.parent(ids[0]), None);
        assert_eq!(tree.children(ids[0]), &[] as &[SceneNodeId]);
        assert_eq!(tree.descendants(ids[0]), Vec::<SceneNodeId>::new());
        assert_eq!(tree.len(), 2);
    }

    #[test]
    fn add_sets_parent_and_rejects_second_parent() {
        let (mut tree, ids) = tree_of(&["root", "a", "b"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        assert_eq!(tree.parent(ids[1]), Some(ids[0]));
        assert_eq!(tree.children(ids[0]), &[ids[1]]);
        // 두 번째 부모는 예외 (C# "Item already has parent.").
        assert_eq!(
            tree.add_child(ids[2], ids[1]),
            Err(SceneTreeError::AlreadyHasParent)
        );
        assert_eq!(tree.children(ids[2]), &[] as &[SceneNodeId]);
    }

    #[test]
    fn descendants_are_preorder() {
        // root ─ a ─ a1
        //      ├ b
        //      └ c ─ c1 ─ c1a
        let (mut tree, ids) = tree_of(&["root", "a", "a1", "b", "c", "c1", "c1a"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        tree.add_child(ids[1], ids[2]).unwrap();
        tree.add_child(ids[0], ids[3]).unwrap();
        tree.add_child(ids[0], ids[4]).unwrap();
        tree.add_child(ids[4], ids[5]).unwrap();
        tree.add_child(ids[5], ids[6]).unwrap();
        assert_eq!(
            labels(&tree, &tree.descendants(ids[0])),
            ["a", "a1", "b", "c", "c1", "c1a"]
        );
        // 노드 자신은 포함되지 않는다.
        assert_eq!(labels(&tree, &tree.descendants(ids[1])), ["a1"]);
    }

    #[test]
    fn remove_detaches_but_keeps_subtree() {
        let (mut tree, ids) = tree_of(&["root", "a", "a1"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        tree.add_child(ids[1], ids[2]).unwrap();

        let removed = tree.remove_child(ids[0], 0).unwrap();
        assert_eq!(removed, ids[1]);
        assert_eq!(tree.parent(ids[1]), None);
        // 자기 자식은 유지.
        assert_eq!(tree.children(ids[1]), &[ids[2]]);
        assert_eq!(tree.parent(ids[2]), Some(ids[1]));
        // 다시 다른 곳에 붙일 수 있다.
        let other = tree.new_node("other");
        tree.add_child(other, ids[1]).unwrap();
        assert_eq!(tree.parent(ids[1]), Some(other));
    }

    #[test]
    fn set_replaces_and_detaches_old_child() {
        let (mut tree, ids) = tree_of(&["root", "a", "b"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        tree.set_child(ids[0], 0, ids[2]).unwrap();
        assert_eq!(tree.children(ids[0]), &[ids[2]]);
        assert_eq!(tree.parent(ids[1]), None);
        assert_eq!(tree.parent(ids[2]), Some(ids[0]));
        // 범위 밖.
        assert_eq!(
            tree.set_child(ids[0], 5, ids[1]),
            Err(SceneTreeError::IndexOutOfBounds)
        );
        // 이미 부모가 있는 노드는 교체 불가.
        let (mut tree, ids) = tree_of(&["root", "a", "b", "c"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        tree.add_child(ids[0], ids[2]).unwrap();
        tree.add_child(ids[3], ids[1]).unwrap_err();
    }

    #[test]
    fn clear_detaches_all_children() {
        let (mut tree, ids) = tree_of(&["root", "a", "b"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        tree.add_child(ids[0], ids[2]).unwrap();
        tree.clear_children(ids[0]).unwrap();
        assert!(tree.children(ids[0]).is_empty());
        assert_eq!(tree.parent(ids[1]), None);
        assert_eq!(tree.parent(ids[2]), None);
        // 멱등.
        tree.clear_children(ids[0]).unwrap();
    }

    #[test]
    fn insert_keeps_requested_index() {
        let (mut tree, ids) = tree_of(&["root", "a", "b"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        tree.insert_child(ids[0], 0, ids[2]).unwrap();
        assert_eq!(tree.children(ids[0]), &[ids[2], ids[1]]);
        assert_eq!(
            tree.insert_child(ids[0], 9, ids[2]),
            Err(SceneTreeError::AlreadyHasParent)
        );
    }

    #[test]
    fn add_children_is_partial_on_failure() {
        let (mut tree, ids) = tree_of(&["root", "a", "b"]);
        tree.add_child(ids[0], ids[2]).unwrap();
        let result = tree.add_children(ids[0], &[ids[1], ids[2]]);
        assert_eq!(result, Err(SceneTreeError::AlreadyHasParent));
        // 앞서 추가된 `a` 는 남는다.
        assert_eq!(tree.children(ids[0]), &[ids[2], ids[1]]);
    }

    #[test]
    fn cycles_are_rejected() {
        let (mut tree, ids) = tree_of(&["root", "a"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        // 루트를 자기 후손 밑에 넣으려는 시도 (원본은 무한 재귀).
        assert_eq!(tree.add_child(ids[1], ids[0]), Err(SceneTreeError::Cycle));
        // 자기 자신.
        let (mut tree, ids) = tree_of(&["root"]);
        assert_eq!(tree.add_child(ids[0], ids[0]), Err(SceneTreeError::Cycle));
    }

    #[test]
    fn ancestors_walk_to_root() {
        let (mut tree, ids) = tree_of(&["root", "a", "a1"]);
        tree.add_child(ids[0], ids[1]).unwrap();
        tree.add_child(ids[1], ids[2]).unwrap();
        assert_eq!(tree.ancestors(ids[2]), vec![ids[1], ids[0]]);
        assert!(tree.ancestors(ids[0]).is_empty());
    }

    #[test]
    fn invalid_ids_are_errors() {
        let (mut tree, ids) = tree_of(&["root"]);
        let mut other = SceneTree::new();
        let foreign = other.new_node("x");
        assert_eq!(
            tree.add_child(foreign, ids[0]),
            Err(SceneTreeError::NoSuchNode)
        );
        assert_eq!(
            tree.remove_child(ids[0], 0),
            Err(SceneTreeError::IndexOutOfBounds)
        );
    }
}
