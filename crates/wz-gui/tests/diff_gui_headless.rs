//! Headless integration tests for the WZ Diff comparator tab in `wz-gui`.
//!
//! Verifies state management, filtering, summary generation, and report exports
//! without any windowing or graphical context.

use wz_core::node::Value;
use wz_core::tree::Tree;
use wz_diff::DiffKind;
use wz_gui::{DiffState, DiffStatus};

#[test]
fn test_diff_state_initializes_with_clean_defaults() {
    let state = DiffState::default();
    assert_eq!(state.status, DiffStatus::Idle);
    assert!(state.old_path.is_none());
    assert!(state.new_path.is_none());
    assert!(!state.can_run());
    assert!(state.result.is_none());
    assert!(state.markdown_report.is_none());
    assert!(state.json_report.is_none());
}

#[test]
fn test_diff_state_runs_tree_diff_and_generates_reports() {
    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("BaseRoot");
    let old_c1 = old_tree.add_child(old_root, "Unchanged");
    old_tree.get_mut(old_c1).value = Some(Value::Int(100));

    let old_c2 = old_tree.add_child(old_root, "ToRemove");
    old_tree.get_mut(old_c2).value = Some(Value::Int(50));

    let old_c3 = old_tree.add_child(old_root, "ToModify");
    old_tree.get_mut(old_c3).value = Some(Value::Int(10));

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("TargetRoot");
    let new_c1 = new_tree.add_child(new_root, "Unchanged");
    new_tree.get_mut(new_c1).value = Some(Value::Int(100));

    let new_c3 = new_tree.add_child(new_root, "ToModify");
    new_tree.get_mut(new_c3).value = Some(Value::Int(25));

    let new_c4 = new_tree.add_child(new_root, "AddedNode");
    new_tree.get_mut(new_c4).value = Some(Value::Text("new".to_string()));

    let mut state = DiffState::new();
    state.diff_trees_sync(
        &old_tree, old_root, &new_tree, new_root, "Root", "Old.wz", "New.wz",
    );

    assert_eq!(state.status, DiffStatus::Finished);
    let res = state
        .result
        .as_ref()
        .expect("Diff result must be generated");

    // Expected:
    // ToRemove -> Removed
    // ToModify -> Modified (delta: +15)
    // AddedNode -> Added
    assert_eq!(res.summary.total_changes, 3);
    assert_eq!(res.summary.added_nodes, 1);
    assert_eq!(res.summary.removed_nodes, 1);
    assert_eq!(res.summary.modified_nodes, 1);
    assert_eq!(res.summary.numeric_changes, 1);

    // Verify report generation
    let md = state
        .markdown_report
        .as_ref()
        .expect("Markdown report required");
    assert!(md.contains("Diff Report"));
    assert!(md.contains("Added"));
    assert!(md.contains("Removed"));
    assert!(md.contains("Modified"));

    let json = state.json_report.as_ref().expect("JSON report required");
    assert!(json.contains("\"total_changes\": 3"));

    // Verify filtering
    state.kind_filter = Some(DiffKind::Added);
    let added_entries = state.filtered_entries();
    assert_eq!(added_entries.len(), 1);
    assert_eq!(added_entries[0].1.kind, DiffKind::Added);

    state.kind_filter = Some(DiffKind::Removed);
    let removed_entries = state.filtered_entries();
    assert_eq!(removed_entries.len(), 1);
    assert_eq!(removed_entries[0].1.kind, DiffKind::Removed);

    state.kind_filter = None;
    state.filter_text = "Modify".to_string();
    let mod_entries = state.filtered_entries();
    assert_eq!(mod_entries.len(), 1);
    assert_eq!(mod_entries[0].1.kind, DiffKind::Modified);
}
