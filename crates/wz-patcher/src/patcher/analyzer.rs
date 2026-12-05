//! Patch file statistical analyzer and summary report generator.

use crate::format::PatchAction;
use crate::patcher::parser::ParsedPatch;
use serde::{Deserialize, Serialize};

/// Statistical summary of a patch archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchSummary {
    pub version_from: u32,
    pub version_to: u32,
    pub notice: String,
    pub total_entries: usize,
    pub modified_count: usize,
    pub added_count: usize,
    pub deleted_count: usize,
    pub old_total_size: u64,
    pub new_total_size: u64,
    pub total_compressed_payload_size: u64,
    pub compression_ratio: f64,
    pub entries: Vec<PatchEntrySummary>,
}

/// Summary for an individual entry in the patch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchEntrySummary {
    pub path: String,
    pub action: String,
    pub old_size: u64,
    pub new_size: u64,
    pub size_delta: i64,
    pub old_checksum: String,
    pub new_checksum: String,
}

/// Analyzer providing insights into .patch content without modifying disk files.
pub struct PatchAnalyzer<'a> {
    patch: &'a ParsedPatch,
}

impl<'a> PatchAnalyzer<'a> {
    pub fn new(patch: &'a ParsedPatch) -> Self {
        Self { patch }
    }

    /// Analyze patch structure and compute statistics.
    pub fn analyze(&self) -> PatchSummary {
        let mut modified_count = 0;
        let mut added_count = 0;
        let mut deleted_count = 0;
        let mut old_total_size = 0u64;
        let mut new_total_size = 0u64;

        let mut entries = Vec::with_capacity(self.patch.preamble.entries.len());

        for entry in &self.patch.preamble.entries {
            match entry.action {
                PatchAction::Modify => modified_count += 1,
                PatchAction::Add => added_count += 1,
                PatchAction::Delete => deleted_count += 1,
            }

            old_total_size += entry.old_size;
            new_total_size += entry.new_size;

            let size_delta = (entry.new_size as i64) - (entry.old_size as i64);
            let action_str = match entry.action {
                PatchAction::Modify => "MODIFY",
                PatchAction::Add => "ADD",
                PatchAction::Delete => "DELETE",
            };

            entries.push(PatchEntrySummary {
                path: entry.path.clone(),
                action: action_str.to_string(),
                old_size: entry.old_size,
                new_size: entry.new_size,
                size_delta,
                old_checksum: format!("0x{:08X}", entry.old_checksum),
                new_checksum: format!("0x{:08X}", entry.new_checksum),
            });
        }

        let total_compressed_payload_size: u64 = self
            .patch
            .payloads
            .values()
            .map(|data| data.len() as u64)
            .sum();

        let compression_ratio = if new_total_size > 0 {
            (total_compressed_payload_size as f64) / (new_total_size as f64) * 100.0
        } else {
            0.0
        };

        PatchSummary {
            version_from: self.patch.header.version_from,
            version_to: self.patch.header.version_to,
            notice: self.patch.header.notice.clone(),
            total_entries: self.patch.preamble.entries.len(),
            modified_count,
            added_count,
            deleted_count,
            old_total_size,
            new_total_size,
            total_compressed_payload_size,
            compression_ratio,
            entries,
        }
    }

    /// Render human-readable markdown report of the patch.
    pub fn to_markdown(&self) -> String {
        let summary = self.analyze();
        let mut md = String::new();

        md.push_str(&format!(
            "# Patch Summary: v{} -> v{}\n\n",
            summary.version_from, summary.version_to
        ));
        if !summary.notice.is_empty() {
            md.push_str(&format!("> **Notice**: {}\n\n", summary.notice));
        }

        md.push_str("## Overview\n\n");
        md.push_str(&format!("- **Total Files**: {}\n", summary.total_entries));
        md.push_str(&format!("- **Modified**: {}\n", summary.modified_count));
        md.push_str(&format!("- **Added**: {}\n", summary.added_count));
        md.push_str(&format!("- **Deleted**: {}\n", summary.deleted_count));
        md.push_str(&format!(
            "- **Old Size**: {:.2} MB ({} bytes)\n",
            summary.old_total_size as f64 / (1024.0 * 1024.0),
            summary.old_total_size
        ));
        md.push_str(&format!(
            "- **New Size**: {:.2} MB ({} bytes)\n",
            summary.new_total_size as f64 / (1024.0 * 1024.0),
            summary.new_total_size
        ));
        md.push_str(&format!(
            "- **Compressed Payload Size**: {:.2} MB ({} bytes)\n",
            summary.total_compressed_payload_size as f64 / (1024.0 * 1024.0),
            summary.total_compressed_payload_size
        ));
        md.push_str(&format!(
            "- **Compression Ratio**: {:.2}%\n\n",
            summary.compression_ratio
        ));

        md.push_str("## File Changes\n\n");
        md.push_str("| File Path | Action | Old Size | New Size | Delta | New CRC32 |\n");
        md.push_str("| :--- | :---: | :---: | :---: | :---: | :---: |\n");
        for e in &summary.entries {
            let delta_sign = if e.size_delta > 0 { "+" } else { "" };
            md.push_str(&format!(
                "| `{}` | {} | {} | {} | {}{} | `{}` |\n",
                e.path, e.action, e.old_size, e.new_size, delta_sign, e.size_delta, e.new_checksum
            ));
        }

        md
    }
}
