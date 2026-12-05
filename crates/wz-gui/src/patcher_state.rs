//! State management for the GUI Patcher and RePacker tab.

use std::path::PathBuf;
use wz_patcher::{ParsedPatch, PatchReport, PatchSummary};

/// State for the desktop Patcher and RePacker interface.
#[derive(Default)]
pub struct PatcherState {
    /// Path to selected .patch file.
    pub patch_path: Option<PathBuf>,
    /// Target MapleStory game directory to patch.
    pub target_dir: Option<PathBuf>,
    /// Loaded parsed patch archive.
    pub parsed_patch: Option<ParsedPatch>,
    /// Summary statistics and file manifests.
    pub summary: Option<PatchSummary>,

    /// Status message or error log.
    pub status_message: String,
    /// Whether an operation (parse, check, apply, repack) is running.
    pub is_processing: bool,
    /// Progress percentage (0.0 to 1.0).
    pub progress: f32,
    /// Name of currently processed file.
    pub current_file: String,

    /// Result of fast-fail pre-check (Some(true) = passed, Some(false) = failed).
    pub pre_check_result: Option<bool>,
    /// Report of applied patch.
    pub apply_report: Option<PatchReport>,

    /// Search/filter string for file manifest table.
    pub filter_text: String,

    // RePacker Section State
    pub repack_input: Option<PathBuf>,
    pub repack_output: Option<PathBuf>,
    pub repack_version: u32,
    pub repack_status: String,
}

impl PatcherState {
    pub fn new() -> Self {
        Self {
            repack_version: 776,
            ..Default::default()
        }
    }

    /// Load and analyze a .patch file from disk.
    pub fn load_patch(&mut self, path: PathBuf) {
        self.status_message = format!("Loading patch: {}", path.display());
        match std::fs::File::open(&path) {
            Ok(mut file) => match ParsedPatch::read_from(&mut file) {
                Ok(patch) => {
                    let analyzer = wz_patcher::PatchAnalyzer::new(&patch);
                    let summary = analyzer.analyze();
                    self.status_message = format!(
                        "Successfully loaded patch v{} -> v{} ({} files)",
                        summary.version_from, summary.version_to, summary.total_entries
                    );
                    self.summary = Some(summary);
                    self.parsed_patch = Some(patch);
                    self.patch_path = Some(path);
                    self.pre_check_result = None;
                    self.apply_report = None;
                }
                Err(e) => {
                    self.status_message = format!("Failed to parse patch: {e}");
                }
            },
            Err(e) => {
                self.status_message = format!("Failed to open file: {e}");
            }
        }
    }

    /// Run fast-fail pre-condition check.
    pub fn run_pre_check(&mut self) {
        let (patch, target) = match (&self.parsed_patch, &self.target_dir) {
            (Some(p), Some(t)) => (p, t),
            (None, _) => {
                self.status_message = "Please select and load a .patch file first.".to_string();
                return;
            }
            (_, None) => {
                self.status_message = "Please specify a target game directory.".to_string();
                return;
            }
        };

        let engine = wz_patcher::PatchEngine::new(patch);
        match engine.validate_pre_conditions(target) {
            Ok(()) => {
                self.status_message =
                    "Pre-check passed: All target files match expected prerequisite CRCs!"
                        .to_string();
                self.pre_check_result = Some(true);
            }
            Err(e) => {
                self.status_message = format!("Pre-check failed:\n{e}");
                self.pre_check_result = Some(false);
            }
        }
    }

    /// Apply the loaded patch.
    pub fn apply_patch(&mut self) {
        let (patch, target) = match (&self.parsed_patch, &self.target_dir) {
            (Some(p), Some(t)) => (p, t),
            _ => return,
        };

        let engine = wz_patcher::PatchEngine::new(patch);
        self.is_processing = true;

        match engine.apply(target, |p| {
            self.progress = p.percentage / 100.0;
            self.current_file = p.file_path;
        }) {
            Ok(report) => {
                self.status_message = format!(
                    "Patch applied successfully! Modified: {}, Added: {}, Deleted: {}",
                    report.files_modified, report.files_added, report.files_deleted
                );
                self.apply_report = Some(report);
            }
            Err(e) => {
                self.status_message = format!("Patch application failed:\n{e}");
            }
        }

        self.is_processing = false;
    }

    /// Repack a source WZ file to disk.
    pub fn repack_wz(&mut self) {
        let (input, output) = match (&self.repack_input, &self.repack_output) {
            (Some(i), Some(o)) => (i, o),
            (None, _) => {
                self.repack_status = "Please select a source WZ file to repack.".to_string();
                return;
            }
            (_, None) => {
                self.repack_status = "Please select an output WZ destination path.".to_string();
                return;
            }
        };

        self.repack_status = format!("Loading {}...", input.display());
        let structure = match wz_core::Structure::load(input) {
            Ok(s) => s,
            Err(e) => {
                self.repack_status = format!("Failed to load source WZ: {e}");
                return;
            }
        };

        self.repack_status = format!(
            "Repacking to {} (ver: {})...",
            output.display(),
            self.repack_version
        );
        match wz_patcher::RePacker::save_to_disk(&structure, output, self.repack_version) {
            Ok(()) => {
                self.repack_status =
                    format!("Successfully saved repacked WZ to {}", output.display());
            }
            Err(e) => {
                self.repack_status = format!("Repacking failed: {e}");
            }
        }
    }
}
