//! Markdown report formatter for WZ diff results.

use crate::node_diff::{DiffKind, WzDiffResult};
use crate::value_diff::ValueDiff;

/// Format a [`WzDiffResult`] into a clean, comprehensive Markdown report.
pub fn format_markdown(result: &WzDiffResult) -> String {
    let mut out = String::with_capacity(4096);

    // Title & Header
    out.push_str("# WZ Diff Report\n\n");
    out.push_str(&format!("- **Old Baseline**: `{}`\n", result.old_target));
    out.push_str(&format!("- **New Target**: `{}`\n\n", result.new_target));

    // Summary Statistics Table
    out.push_str("## Summary Statistics\n\n");
    out.push_str("| Metric | Count |\n");
    out.push_str("| :--- | :--- |\n");
    out.push_str(&format!(
        "| **Total Changes** | {} |\n",
        result.summary.total_changes
    ));
    out.push_str(&format!(
        "| Added Nodes | {} |\n",
        result.summary.added_nodes
    ));
    out.push_str(&format!(
        "| Removed Nodes | {} |\n",
        result.summary.removed_nodes
    ));
    out.push_str(&format!(
        "| Modified Nodes | {} |\n",
        result.summary.modified_nodes
    ));
    out.push_str(&format!(
        "| Numeric Attribute Deltas | {} |\n",
        result.summary.numeric_changes
    ));
    out.push_str(&format!(
        "| Asset Payload Changes | {} |\n\n",
        result.summary.asset_changes
    ));

    if result.entries.is_empty() {
        out.push_str("> [!NOTE]\n");
        out.push_str("> No differences detected between the two WZ targets.\n");
        return out;
    }

    // 1. Numeric Changes Section
    let numeric_entries: Vec<_> = result
        .entries
        .iter()
        .filter(|e| matches!(e.value_diff, Some(ValueDiff::Numeric(_))))
        .collect();

    if !numeric_entries.is_empty() {
        out.push_str("## Numerical Changes\n\n");
        out.push_str("| Path | Type | Old Value | New Value | Delta |\n");
        out.push_str("| :--- | :--- | :--- | :--- | :--- |\n");
        for entry in numeric_entries {
            let old_str = entry.old_value.as_deref().unwrap_or("-");
            let new_str = entry.new_value.as_deref().unwrap_or("-");
            let delta_str = entry
                .value_diff
                .as_ref()
                .map(|v| v.summary())
                .unwrap_or_else(|| "-".into());
            out.push_str(&format!(
                "| `{}` | `{}` | {} | {} | {} |\n",
                entry.path, entry.node_type, old_str, new_str, delta_str
            ));
        }
        out.push('\n');
    }

    // 2. Asset Changes Section
    let asset_entries: Vec<_> = result
        .entries
        .iter()
        .filter(|e| e.asset_diff.is_some())
        .collect();
    if !asset_entries.is_empty() {
        out.push_str("## Asset & Payload Changes (xxHash3)\n\n");
        out.push_str("| Path | Asset Type | Old Value | New Value | Change Details |\n");
        out.push_str("| :--- | :--- | :--- | :--- | :--- |\n");
        for entry in asset_entries {
            let old_str = entry.old_value.as_deref().unwrap_or("-");
            let new_str = entry.new_value.as_deref().unwrap_or("-");
            let details = entry
                .asset_diff
                .as_ref()
                .map(|a| a.summary())
                .unwrap_or_else(|| "-".into());
            out.push_str(&format!(
                "| `{}` | `{}` | {} | {} | {} |\n",
                entry.path, entry.node_type, old_str, new_str, details
            ));
        }
        out.push('\n');
    }

    // 3. Added Nodes Section
    let added_entries: Vec<_> = result
        .entries
        .iter()
        .filter(|e| e.kind == DiffKind::Added)
        .collect();
    if !added_entries.is_empty() {
        out.push_str("## Added Nodes\n\n");
        out.push_str("| Path | Type | Value |\n");
        out.push_str("| :--- | :--- | :--- |\n");
        for entry in added_entries {
            let val = entry.new_value.as_deref().unwrap_or("(property)");
            out.push_str(&format!(
                "| `{}` | `{}` | {} |\n",
                entry.path, entry.node_type, val
            ));
        }
        out.push('\n');
    }

    // 4. Removed Nodes Section
    let removed_entries: Vec<_> = result
        .entries
        .iter()
        .filter(|e| e.kind == DiffKind::Removed)
        .collect();
    if !removed_entries.is_empty() {
        out.push_str("## Removed Nodes\n\n");
        out.push_str("| Path | Type | Value |\n");
        out.push_str("| :--- | :--- | :--- |\n");
        for entry in removed_entries {
            let val = entry.old_value.as_deref().unwrap_or("(property)");
            out.push_str(&format!(
                "| `{}` | `{}` | {} |\n",
                entry.path, entry.node_type, val
            ));
        }
        out.push('\n');
    }

    // 5. Other Modifications (Strings, Booleans, UOL, etc.)
    let other_mods: Vec<_> = result
        .entries
        .iter()
        .filter(|e| {
            e.kind == DiffKind::Modified
                && e.asset_diff.is_none()
                && !matches!(e.value_diff, Some(ValueDiff::Numeric(_)))
        })
        .collect();

    if !other_mods.is_empty() {
        out.push_str("## Other Modified Properties\n\n");
        out.push_str("| Path | Type | Old Value | New Value | Details |\n");
        out.push_str("| :--- | :--- | :--- | :--- | :--- |\n");
        for entry in other_mods {
            let old_str = entry.old_value.as_deref().unwrap_or("-");
            let new_str = entry.new_value.as_deref().unwrap_or("-");
            let details = entry
                .value_diff
                .as_ref()
                .map(|v| v.summary())
                .unwrap_or_else(|| "-".into());
            out.push_str(&format!(
                "| `{}` | `{}` | {} | {} | {} |\n",
                entry.path, entry.node_type, old_str, new_str, details
            ));
        }
        out.push('\n');
    }

    out
}
