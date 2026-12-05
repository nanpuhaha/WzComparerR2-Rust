//! Configuration and filtering options for the WZ diff engine.

use serde::{Deserialize, Serialize};

/// Options controlling how two WZ trees or structures are compared.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffOptions {
    /// Whether to calculate xxHash3 hashes for canvas/sound assets.
    pub compare_assets: bool,
    /// Whether to recurse into subproperties.
    pub compare_subproperties: bool,
    /// If true, only entries with numeric changes (Short, Int, Long, Float, Double, Vector) are recorded.
    pub numeric_only: bool,
    /// If true, only entries with asset changes (Canvas, Sound, Blob) are recorded.
    pub asset_only: bool,
    /// Optional path substring or prefix filter (e.g., "Item/0100" or "String").
    pub path_filter: Option<String>,
    /// Minimum child count threshold to spawn Rayon parallel tasks.
    pub parallel_threshold: usize,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            compare_assets: true,
            compare_subproperties: true,
            numeric_only: false,
            asset_only: false,
            path_filter: None,
            parallel_threshold: 16,
        }
    }
}

impl DiffOptions {
    /// Create new default options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set whether asset xxHash3 hashes should be computed.
    pub fn with_compare_assets(mut self, enabled: bool) -> Self {
        self.compare_assets = enabled;
        self
    }

    /// Set whether only numeric changes should be emitted.
    pub fn with_numeric_only(mut self, enabled: bool) -> Self {
        self.numeric_only = enabled;
        self
    }

    /// Set whether only asset changes should be emitted.
    pub fn with_asset_only(mut self, enabled: bool) -> Self {
        self.asset_only = enabled;
        self
    }

    /// Set a path filter.
    pub fn with_path_filter<S: Into<String>>(mut self, filter: S) -> Self {
        self.path_filter = Some(filter.into());
        self
    }

    /// Set the Rayon parallel child threshold.
    pub fn with_parallel_threshold(mut self, threshold: usize) -> Self {
        self.parallel_threshold = threshold;
        self
    }

    /// Test if a path matches the configured filter.
    pub fn matches_filter(&self, path: &str) -> bool {
        if let Some(ref filter) = self.path_filter {
            path.contains(filter)
        } else {
            true
        }
    }
}
