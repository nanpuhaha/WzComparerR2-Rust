//! Node diff models and asset change representations.
//!
//! Models Added, Removed, and Modified nodes, carrying xxHash3 asset hashes
//! and numeric/text changes.

use serde::{Deserialize, Serialize};

use crate::value_diff::ValueDiff;

/// Kind of structural or content change for a WZ node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffKind {
    /// Node was present only in the new tree.
    Added,
    /// Node was present only in the old tree.
    Removed,
    /// Node was present in both trees, but its value, asset, or properties changed.
    Modified,
}

impl DiffKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Removed => "Removed",
            Self::Modified => "Modified",
        }
    }
}

/// Detailed difference for an asset (Canvas, Sound, or Raw blob).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "asset_type", content = "details")]
pub enum AssetDiff {
    Canvas {
        old_dimensions: Option<(i32, i32)>,
        new_dimensions: Option<(i32, i32)>,
        old_format: Option<String>,
        new_format: Option<String>,
        old_hash: Option<String>,
        new_hash: Option<String>,
        hash_matched: bool,
    },
    Sound {
        old_data_len: Option<u32>,
        new_data_len: Option<u32>,
        old_ms: Option<u32>,
        new_ms: Option<u32>,
        old_hash: Option<String>,
        new_hash: Option<String>,
        hash_matched: bool,
    },
    Blob {
        old_len: Option<u32>,
        new_len: Option<u32>,
        old_hash: Option<String>,
        new_hash: Option<String>,
        hash_matched: bool,
    },
}

impl AssetDiff {
    /// Concise description of the asset change.
    pub fn summary(&self) -> String {
        match self {
            Self::Canvas {
                old_dimensions,
                new_dimensions,
                old_hash,
                new_hash,
                hash_matched,
                ..
            } => {
                let dim_str = match (old_dimensions, new_dimensions) {
                    (Some(o), Some(n)) if o != n => {
                        format!("size {}x{} -> {}x{}, ", o.0, o.1, n.0, n.1)
                    }
                    _ => String::new(),
                };
                if *hash_matched {
                    format!("{dim_str}asset identical")
                } else {
                    let o_h = old_hash.as_deref().unwrap_or("none");
                    let n_h = new_hash.as_deref().unwrap_or("none");
                    format!("{dim_str}hash changed ({o_h} -> {n_h})")
                }
            }
            Self::Sound {
                old_ms,
                new_ms,
                old_hash,
                new_hash,
                hash_matched,
                ..
            } => {
                let ms_str = match (old_ms, new_ms) {
                    (Some(o), Some(n)) if o != n => format!("duration {o}ms -> {n}ms, "),
                    _ => String::new(),
                };
                if *hash_matched {
                    format!("{ms_str}audio identical")
                } else {
                    let o_h = old_hash.as_deref().unwrap_or("none");
                    let n_h = new_hash.as_deref().unwrap_or("none");
                    format!("{ms_str}hash changed ({o_h} -> {n_h})")
                }
            }
            Self::Blob {
                old_hash,
                new_hash,
                hash_matched,
                ..
            } => {
                if *hash_matched {
                    "blob identical".into()
                } else {
                    let o_h = old_hash.as_deref().unwrap_or("none");
                    let n_h = new_hash.as_deref().unwrap_or("none");
                    format!("blob hash changed ({o_h} -> {n_h})")
                }
            }
        }
    }
}

/// A single diff entry recorded for a node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffEntry {
    /// Full path of the node within the WZ hierarchy.
    pub path: String,
    /// Kind of change.
    pub kind: DiffKind,
    /// Node value type or "property".
    pub node_type: String,
    /// String representation of the old value, if applicable.
    pub old_value: Option<String>,
    /// String representation of the new value, if applicable.
    pub new_value: Option<String>,
    /// Value diff with numerical delta, if applicable.
    pub value_diff: Option<ValueDiff>,
    /// Asset-specific diff, if applicable.
    pub asset_diff: Option<AssetDiff>,
}

impl DiffEntry {
    /// Create an Added entry.
    pub fn added<S: Into<String>>(path: S, node_type: S, value: Option<String>) -> Self {
        Self {
            path: path.into(),
            kind: DiffKind::Added,
            node_type: node_type.into(),
            old_value: None,
            new_value: value,
            value_diff: None,
            asset_diff: None,
        }
    }

    /// Create a Removed entry.
    pub fn removed<S: Into<String>>(path: S, node_type: S, value: Option<String>) -> Self {
        Self {
            path: path.into(),
            kind: DiffKind::Removed,
            node_type: node_type.into(),
            old_value: value,
            new_value: None,
            value_diff: None,
            asset_diff: None,
        }
    }

    /// Create a Modified entry.
    pub fn modified<S: Into<String>>(
        path: S,
        node_type: S,
        old_value: Option<String>,
        new_value: Option<String>,
        value_diff: Option<ValueDiff>,
        asset_diff: Option<AssetDiff>,
    ) -> Self {
        Self {
            path: path.into(),
            kind: DiffKind::Modified,
            node_type: node_type.into(),
            old_value,
            new_value,
            value_diff,
            asset_diff,
        }
    }

    /// Get a human-readable change description.
    pub fn change_description(&self) -> String {
        if let Some(ref val_diff) = self.value_diff {
            val_diff.summary()
        } else if let Some(ref asset_diff) = self.asset_diff {
            asset_diff.summary()
        } else {
            match self.kind {
                DiffKind::Added => format!("Added [{}]", self.new_value.as_deref().unwrap_or("")),
                DiffKind::Removed => {
                    format!("Removed [{}]", self.old_value.as_deref().unwrap_or(""))
                }
                DiffKind::Modified => {
                    let old_str = self.old_value.as_deref().unwrap_or("");
                    let new_str = self.new_value.as_deref().unwrap_or("");
                    format!("{old_str} -> {new_str}")
                }
            }
        }
    }
}

/// Statistics and aggregate counts for the diff run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffSummary {
    pub added_nodes: usize,
    pub removed_nodes: usize,
    pub modified_nodes: usize,
    pub numeric_changes: usize,
    pub asset_changes: usize,
    pub total_changes: usize,
}

impl DiffSummary {
    /// Recompute totals from a slice of entries.
    pub fn from_entries(entries: &[DiffEntry]) -> Self {
        let mut summary = DiffSummary::default();
        for entry in entries {
            match entry.kind {
                DiffKind::Added => summary.added_nodes += 1,
                DiffKind::Removed => summary.removed_nodes += 1,
                DiffKind::Modified => summary.modified_nodes += 1,
            }
            if let Some(ValueDiff::Numeric(_)) = &entry.value_diff {
                summary.numeric_changes += 1;
            }
            if entry.asset_diff.is_some() {
                summary.asset_changes += 1;
            }
        }
        summary.total_changes = entries.len();
        summary
    }
}

/// Comprehensive diff report containing all discovered differences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WzDiffResult {
    /// Label or path of the baseline (old) WZ.
    pub old_target: String,
    /// Label or path of the target (new) WZ.
    pub new_target: String,
    /// Aggregated change counts.
    pub summary: DiffSummary,
    /// Detailed list of all differences.
    pub entries: Vec<DiffEntry>,
}

impl WzDiffResult {
    /// Create a new diff result with recomputed summary.
    pub fn new<S: Into<String>>(old_target: S, new_target: S, entries: Vec<DiffEntry>) -> Self {
        let summary = DiffSummary::from_entries(&entries);
        Self {
            old_target: old_target.into(),
            new_target: new_target.into(),
            summary,
            entries,
        }
    }
}
