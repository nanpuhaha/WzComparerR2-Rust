//! State management for the WZ Diff comparison tool in `wz-gui`.
//!
//! Decoupled from the egui presentation layer to allow 100% headless unit and integration testing.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use wz_core::node::NodeId;
use wz_core::structure::Structure;
use wz_core::tree::Tree;
use wz_diff::{
    format_markdown, to_json_pretty, DiffEntry, DiffKind, DiffOptions, DiffSummary, WzDiffResult,
    WzDiffer,
};

/// Status of the active or completed diff operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffStatus {
    Idle,
    Running(String),
    Finished,
    Error(String),
}

/// Headless state container for the WZ Diff comparator tab.
pub struct DiffState {
    /// Path to the base (old) WZ archive or directory.
    pub old_path: Option<PathBuf>,
    /// Path to the target (new) WZ archive or directory.
    pub new_path: Option<PathBuf>,
    /// Configurable options passed to `WzDiffer`.
    pub options: DiffOptions,
    /// Current execution status.
    pub status: DiffStatus,
    /// Result produced by the diff run.
    pub result: Option<WzDiffResult>,
    /// Index of the selected entry in the filtered view.
    pub selected_entry_index: Option<usize>,
    /// Search filter query for node paths.
    pub filter_text: String,
    /// Filter by diff classification (Added, Removed, Modified).
    pub kind_filter: Option<DiffKind>,
    /// Formatted Markdown report string for export.
    pub markdown_report: Option<String>,
    /// Formatted JSON report string for export.
    pub json_report: Option<String>,
    /// Thread handle for asynchronous diffing.
    worker_slot: Arc<Mutex<Option<Result<WzDiffResult, String>>>>,
    is_async_running: Arc<Mutex<bool>>,
}

impl Default for DiffState {
    fn default() -> Self {
        Self {
            old_path: None,
            new_path: None,
            options: DiffOptions::default(),
            status: DiffStatus::Idle,
            result: None,
            selected_entry_index: None,
            filter_text: String::new(),
            kind_filter: None,
            markdown_report: None,
            json_report: None,
            worker_slot: Arc::new(Mutex::new(None)),
            is_async_running: Arc::new(Mutex::new(false)),
        }
    }
}

impl std::fmt::Debug for DiffState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiffState")
            .field("old_path", &self.old_path)
            .field("new_path", &self.new_path)
            .field("options", &self.options)
            .field("status", &self.status)
            .field(
                "result_entries",
                &self.result.as_ref().map(|r| r.entries.len()),
            )
            .field("selected_entry_index", &self.selected_entry_index)
            .field("filter_text", &self.filter_text)
            .field("kind_filter", &self.kind_filter)
            .finish()
    }
}

impl DiffState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the base (old) WZ path.
    pub fn set_old_path(&mut self, path: PathBuf) {
        self.old_path = Some(path);
    }

    /// Sets the target (new) WZ path.
    pub fn set_new_path(&mut self, path: PathBuf) {
        self.new_path = Some(path);
    }

    /// Checks if both paths are selected and ready for comparison.
    pub fn can_run(&self) -> bool {
        self.old_path.is_some() && self.new_path.is_some() && !self.is_running()
    }

    /// Whether a diff comparison is currently in progress.
    pub fn is_running(&self) -> bool {
        if let Ok(running) = self.is_async_running.lock() {
            *running
        } else {
            false
        }
    }

    /// Check and process any finished asynchronous diff results.
    pub fn process_events(&mut self) {
        let res = {
            let mut slot = match self.worker_slot.lock() {
                Ok(s) => s,
                Err(_) => return,
            };
            slot.take()
        };

        if let Some(res) = res {
            if let Ok(mut running) = self.is_async_running.lock() {
                *running = false;
            }
            match res {
                Ok(diff_res) => {
                    self.set_result(diff_res);
                    self.status = DiffStatus::Finished;
                }
                Err(err) => {
                    self.status = DiffStatus::Error(err);
                }
            }
        }
    }

    /// Directly compare two WZ structures synchronously (for headless testing and fast paths).
    pub fn diff_structures_sync(
        &mut self,
        old_wz: &mut Structure,
        new_wz: &mut Structure,
        old_name: &str,
        new_name: &str,
    ) {
        self.status = DiffStatus::Running("Diffing structures...".to_string());
        let differ = WzDiffer::with_options(self.options.clone());
        let res = differ.diff_structures(old_wz, new_wz, old_name, new_name);
        self.set_result(res);
        self.status = DiffStatus::Finished;
    }

    /// Directly compare two WZ trees synchronously.
    #[allow(clippy::too_many_arguments)]
    pub fn diff_trees_sync(
        &mut self,
        old_tree: &Tree,
        old_root: NodeId,
        new_tree: &Tree,
        new_root: NodeId,
        base_path: &str,
        old_name: &str,
        new_name: &str,
    ) {
        self.status = DiffStatus::Running("Diffing trees...".to_string());
        let differ = WzDiffer::with_options(self.options.clone());
        let entries = differ.diff_trees(old_tree, old_root, new_tree, new_root, base_path);
        let summary = DiffSummary::from_entries(&entries);
        let res = WzDiffResult {
            old_target: old_name.to_string(),
            new_target: new_name.to_string(),
            entries,
            summary,
        };
        self.set_result(res);
        self.status = DiffStatus::Finished;
    }

    /// Starts a background asynchronous diff using the configured `old_path` and `new_path`.
    pub fn start_async_diff(&mut self) {
        let old_p = match &self.old_path {
            Some(p) => p.clone(),
            None => {
                self.status = DiffStatus::Error("Old path not selected".to_string());
                return;
            }
        };
        let new_p = match &self.new_path {
            Some(p) => p.clone(),
            None => {
                self.status = DiffStatus::Error("New path not selected".to_string());
                return;
            }
        };

        if let Ok(mut running) = self.is_async_running.lock() {
            *running = true;
        }
        self.status = DiffStatus::Running("Opening WZ archives and comparing...".to_string());
        self.result = None;
        self.selected_entry_index = None;
        self.markdown_report = None;
        self.json_report = None;

        let slot = Arc::clone(&self.worker_slot);
        let running_flag = Arc::clone(&self.is_async_running);
        let options = self.options.clone();

        thread::spawn(move || {
            let run = || -> Result<WzDiffResult, String> {
                let mut old_st =
                    Structure::load(&old_p).map_err(|e| format!("Failed to open base WZ: {e}"))?;
                let mut new_st = Structure::load(&new_p)
                    .map_err(|e| format!("Failed to open target WZ: {e}"))?;

                let old_name = old_p
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or("base.wz");
                let new_name = new_p
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or("target.wz");

                let differ = WzDiffer::with_options(options);
                Ok(differ.diff_structures(&mut old_st, &mut new_st, old_name, new_name))
            };

            let res = run();
            if let Ok(mut s) = slot.lock() {
                *s = Some(res);
            }
            if let Ok(mut r) = running_flag.lock() {
                *r = false;
            }
        });
    }

    /// Sets the result and precomputes the exported reports.
    pub fn set_result(&mut self, res: WzDiffResult) {
        self.markdown_report = Some(format_markdown(&res));
        self.json_report = to_json_pretty(&res).ok();
        self.selected_entry_index = if res.entries.is_empty() {
            None
        } else {
            Some(0)
        };
        self.result = Some(res);
    }

    /// Returns a filtered slice of (original_index, &DiffEntry).
    pub fn filtered_entries(&self) -> Vec<(usize, &DiffEntry)> {
        let res = match &self.result {
            Some(r) => r,
            None => return Vec::new(),
        };

        let filter_lower = self.filter_text.trim().to_lowercase();

        res.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                if let Some(kind) = self.kind_filter {
                    if entry.kind != kind {
                        return false;
                    }
                }
                if !filter_lower.is_empty() {
                    let path_match = entry.path.to_lowercase().contains(&filter_lower);
                    if !path_match {
                        return false;
                    }
                }
                true
            })
            .collect()
    }

    /// Returns the currently selected DiffEntry, if any.
    pub fn selected_entry(&self) -> Option<&DiffEntry> {
        let idx = self.selected_entry_index?;
        self.result.as_ref()?.entries.get(idx)
    }

    /// Selects an entry by its original index.
    pub fn select_entry(&mut self, index: usize) {
        if let Some(res) = &self.result {
            if index < res.entries.len() {
                self.selected_entry_index = Some(index);
            }
        }
    }
}
