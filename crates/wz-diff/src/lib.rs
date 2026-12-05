//! High-performance parallel WZ tree diff and asset hash comparison engine.
//!
//! # Architecture and Guarantees
//! - **Parallelism**: Rayon-based parallel tree traversal and multi-threaded image diffing.
//! - **Asset Hashing**: High-speed xxHash3-64 verification for Canvas, Sound, and Raw blobs.
//! - **Parity**: Strict compliance with C# WzComparerR2 output conventions (floating-point
//!   formatting `0.0########`, True/False booleans, and UOL path reference preservation).
//! - **Headless**: 100% headless operation with zero platform or windowing dependencies.

#![warn(missing_debug_implementations)]

pub mod engine;
pub mod hash;
pub mod node_diff;
pub mod options;
pub mod report;
pub mod value_diff;

pub use engine::WzDiffer;
pub use hash::{format_hash64, hash_xxh3_64, hash_xxh3_64_with_seed};
pub use node_diff::{AssetDiff, DiffEntry, DiffKind, DiffSummary, WzDiffResult};
pub use options::DiffOptions;
pub use report::{format_markdown, from_json, to_json, to_json_pretty};
pub use value_diff::{compare_values, NumericDelta, ValueDiff, Vec2Wrapper};

use wz_core::node::NodeId;
use wz_core::structure::Structure;
use wz_core::tree::Tree;

/// Quick helper to diff two trees with default options.
pub fn diff_trees(
    old_tree: &Tree,
    old_root: NodeId,
    new_tree: &Tree,
    new_root: NodeId,
    base_path: &str,
) -> Vec<DiffEntry> {
    WzDiffer::new().diff_trees(old_tree, old_root, new_tree, new_root, base_path)
}

/// Quick helper to diff two structures with default options.
pub fn diff_structures(
    old_wz: &mut Structure,
    new_wz: &mut Structure,
    old_name: &str,
    new_name: &str,
) -> WzDiffResult {
    WzDiffer::new().diff_structures(old_wz, new_wz, old_name, new_name)
}
