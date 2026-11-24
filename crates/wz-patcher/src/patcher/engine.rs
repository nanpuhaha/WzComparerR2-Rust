//! Binary patch merge engine with fast-fail verification and atomic file updates.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::crc::crc32;
use crate::error::{PatcherError, Result};
use crate::format::{PatchAction, PatchInstruction};
use crate::patcher::parser::ParsedPatch;
use crate::patcher::reverse_builder::ReversePatcherBuilder;

/// Validate that a relative patch path does not attempt path traversal or absolute access.
pub fn validate_patch_path(path_str: &str) -> Result<()> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return Err(PatcherError::InvalidFormat("Empty patch path".into()));
    }
    // Block Windows drive prefix (e.g. C:, D:) or colons across all platforms
    if trimmed.contains(':') {
        return Err(PatcherError::InvalidFormat(format!(
            "Drive prefix or colon forbidden: {}",
            trimmed
        )));
    }
    // Block traversal sequences and root slashes
    if trimmed.contains("..") || trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(PatcherError::InvalidFormat(format!(
            "Illegal path components: {}",
            trimmed
        )));
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return Err(PatcherError::InvalidFormat(format!(
            "Absolute patch path forbidden: {}",
            trimmed
        )));
    }
    for component in p.components() {
        match component {
            std::path::Component::ParentDir => {
                return Err(PatcherError::InvalidFormat(format!(
                    "Path traversal forbidden: {}",
                    trimmed
                )));
            }
            std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                return Err(PatcherError::InvalidFormat(format!(
                    "Root or prefix patch path forbidden: {}",
                    trimmed
                )));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Progress callback notification data.
#[derive(Debug, Clone)]
pub struct PatchProgress {
    /// Zero-based index of current file being processed.
    pub current_index: usize,
    /// Total number of files to process.
    pub total_files: usize,
    /// Relative path of current file.
    pub file_path: String,
    /// Current action.
    pub action: PatchAction,
    /// Overall completion percentage (0.0 to 100.0).
    pub percentage: f32,
}

/// Execution summary report of a completed patch operation.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PatchReport {
    pub version_from: u32,
    pub version_to: u32,
    pub files_modified: usize,
    pub files_added: usize,
    pub files_deleted: usize,
    pub total_bytes_written: u64,
}

/// Binary merge engine executing .patch instructions on target directory.
pub struct PatchEngine<'a> {
    patch: &'a ParsedPatch,
}

impl<'a> PatchEngine<'a> {
    /// Create a new engine for the given parsed patch.
    pub fn new(patch: &'a ParsedPatch) -> Self {
        Self { patch }
    }

    /// Run fast-fail pre-check on target directory without modifying any files.
    ///
    /// Validates that all prerequisite files exist and match their expected
    /// pre-patch CRC32 checksums and sizes.
    pub fn validate_pre_conditions(&self, target_dir: &Path) -> Result<()> {
        let mut mismatches = Vec::new();

        for entry in &self.patch.preamble.entries {
            validate_patch_path(&entry.path)?;
            let file_path = target_dir.join(&entry.path);

            match entry.action {
                PatchAction::Modify | PatchAction::Delete => {
                    if !file_path.exists() {
                        mismatches.push(format!("Missing required file: {}", entry.path));
                        continue;
                    }

                    let metadata = match fs::metadata(&file_path) {
                        Ok(m) => m,
                        Err(e) => {
                            mismatches.push(format!("Failed to stat {}: {}", entry.path, e));
                            continue;
                        }
                    };

                    if metadata.len() != entry.old_size {
                        mismatches.push(format!(
                            "Size mismatch for {}: expected {} bytes, found {} bytes",
                            entry.path,
                            entry.old_size,
                            metadata.len()
                        ));
                        continue;
                    }

                    // Compute CRC32
                    let mut file = match File::open(&file_path) {
                        Ok(f) => f,
                        Err(e) => {
                            mismatches.push(format!("Failed to open {}: {}", entry.path, e));
                            continue;
                        }
                    };
                    let mut bytes = Vec::with_capacity(metadata.len() as usize);
                    if let Err(e) = file.read_to_end(&mut bytes) {
                        mismatches.push(format!("Failed to read {}: {}", entry.path, e));
                        continue;
                    }

                    let actual_crc = crc32(&bytes);
                    if actual_crc != entry.old_checksum {
                        mismatches.push(format!(
                            "CRC mismatch for {}: expected 0x{:08X}, got 0x{:08X}",
                            entry.path, entry.old_checksum, actual_crc
                        ));
                    }
                }
                PatchAction::Add => {
                    // New files need no pre-condition check
                }
            }
        }

        if !mismatches.is_empty() {
            return Err(PatcherError::FastFailValidationFailed {
                count: mismatches.len(),
                details: mismatches.join("\n"),
            });
        }

        Ok(())
    }

    /// Apply the patch to the target directory.
    pub fn apply<F>(&self, target_dir: &Path, mut on_progress: F) -> Result<PatchReport>
    where
        F: FnMut(PatchProgress),
    {
        // 1. Fast-fail validation
        self.validate_pre_conditions(target_dir)?;

        let mut files_modified = 0;
        let mut files_added = 0;
        let mut files_deleted = 0;
        let mut total_bytes_written = 0u64;

        let total_files = self.patch.preamble.entries.len();

        for (idx, entry) in self.patch.preamble.entries.iter().enumerate() {
            validate_patch_path(&entry.path)?;
            let percentage = ((idx as f32) / (total_files as f32)) * 100.0;
            on_progress(PatchProgress {
                current_index: idx,
                total_files,
                file_path: entry.path.clone(),
                action: entry.action,
                percentage,
            });

            let dest_path = target_dir.join(&entry.path);

            match entry.action {
                PatchAction::Delete => {
                    if dest_path.exists() {
                        fs::remove_file(&dest_path)?;
                    }
                    files_deleted += 1;
                }
                PatchAction::Add | PatchAction::Modify => {
                    if let Some(parent) = dest_path.parent() {
                        fs::create_dir_all(parent)?;
                    }

                    let instructions = self.patch.get_instructions(&entry.path)?;
                    let file_name = dest_path.file_name().unwrap_or_default().to_string_lossy();
                    let tmp_path = dest_path.with_file_name(format!("{}.patch_tmp", file_name));

                    // Execute instructions into temporary file
                    let mut old_file_opt = if entry.action == PatchAction::Modify {
                        Some(BufReader::new(File::open(&dest_path)?))
                    } else {
                        None
                    };

                    let mut tmp_file = BufWriter::new(File::create(&tmp_path)?);
                    let mut written_bytes = 0u64;

                    for inst in instructions {
                        match inst {
                            PatchInstruction::CopyOld { src_offset, length } => {
                                let old_file = old_file_opt.as_mut().ok_or_else(|| {
                                    PatcherError::SourceFileNotFound(dest_path.clone())
                                })?;
                                old_file.seek(SeekFrom::Start(src_offset))?;

                                let mut remaining = length;
                                let mut buffer = vec![0u8; 64 * 1024]; // 64 KB buffer
                                while remaining > 0 {
                                    let to_read = (buffer.len() as u64).min(remaining) as usize;
                                    old_file.read_exact(&mut buffer[..to_read])?;
                                    tmp_file.write_all(&buffer[..to_read])?;
                                    remaining -= to_read as u64;
                                }
                                written_bytes += length;
                            }
                            PatchInstruction::NewData { length, data } => {
                                tmp_file.write_all(&data)?;
                                written_bytes += length;
                            }
                            PatchInstruction::Skip { length } => {
                                let zeros = vec![0u8; (64 * 1024).min(length as usize)];
                                let mut remaining = length;
                                while remaining > 0 {
                                    let chunk = (zeros.len() as u64).min(remaining) as usize;
                                    tmp_file.write_all(&zeros[..chunk])?;
                                    remaining -= chunk as u64;
                                }
                                written_bytes += length;
                            }
                            PatchInstruction::EndOfFile => break,
                        }
                    }

                    tmp_file.flush()?;
                    drop(tmp_file);
                    drop(old_file_opt);

                    // Post-validation of temp file
                    let metadata = fs::metadata(&tmp_path)?;
                    if metadata.len() != entry.new_size {
                        let _ = fs::remove_file(&tmp_path);
                        return Err(PatcherError::SizeMismatch {
                            file: entry.path.clone(),
                            expected: entry.new_size,
                            actual: metadata.len(),
                        });
                    }

                    let file_bytes = fs::read(&tmp_path)?;
                    let actual_crc = crc32(&file_bytes);
                    if actual_crc != entry.new_checksum {
                        let _ = fs::remove_file(&tmp_path);
                        return Err(PatcherError::ChecksumMismatch {
                            file: entry.path.clone(),
                            expected: entry.new_checksum,
                            actual: actual_crc,
                        });
                    }

                    // Atomic replace
                    fs::rename(&tmp_path, &dest_path)?;

                    total_bytes_written += written_bytes;
                    if entry.action == PatchAction::Modify {
                        files_modified += 1;
                    } else {
                        files_added += 1;
                    }
                }
            }
        }

        on_progress(PatchProgress {
            current_index: total_files,
            total_files,
            file_path: "Complete".to_string(),
            action: PatchAction::Modify,
            percentage: 100.0,
        });

        Ok(PatchReport {
            version_from: self.patch.header.version_from,
            version_to: self.patch.header.version_to,
            files_modified,
            files_added,
            files_deleted,
            total_bytes_written,
        })
    }

    /// Apply the patch to the target directory while atomically generating a rollback reverse patch first.
    pub fn apply_with_rollback<F>(
        &self,
        target_dir: &Path,
        rollback_output: &Path,
        progress: F,
    ) -> Result<PatchReport>
    where
        F: FnMut(PatchProgress),
    {
        // 1. Generate rollback patch from pre-patch state
        let rollback_notice = format!(
            "Rollback patch: v{} to v{}",
            self.patch.header.version_to, self.patch.header.version_from
        );
        let rollback_patch = ReversePatcherBuilder::build_reverse_from_forward_patch(
            self.patch,
            target_dir,
            rollback_notice,
        )?;

        // 2. Persist rollback patch to disk
        if let Some(parent) = rollback_output.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut f = File::create(rollback_output)?;
        rollback_patch.write_to(&mut f)?;
        drop(f);

        // 3. Apply the forward patch
        self.apply(target_dir, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{PatchHeader, PatchPreamble, PreambleEntry};
    use crate::patcher::parser::compress_instructions;
    use std::collections::HashMap;

    #[test]
    fn test_patch_engine_apply_end_to_end() {
        let temp_dir = std::env::temp_dir().join(format!("wz_patch_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        // 1. Create initial files
        let base_content = b"MapleStory Base File Content v100";
        fs::write(temp_dir.join("Base.wz"), base_content).unwrap();
        let base_old_crc = crc32(base_content);
        let base_old_size = base_content.len() as u64;

        let to_delete_content = b"Obsolete file";
        fs::write(temp_dir.join("Old.wz"), to_delete_content).unwrap();
        let delete_old_crc = crc32(to_delete_content);
        let delete_old_size = to_delete_content.len() as u64;

        // Target new content for Base.wz:
        // Keep first 10 bytes: "MapleStory"
        // Replace middle with " Updated v101"
        // Keep last 8 bytes: " Content"
        let mut expected_new_base = Vec::new();
        expected_new_base.extend_from_slice(&base_content[0..10]);
        expected_new_base.extend_from_slice(b" Updated v101");
        expected_new_base.extend_from_slice(b" Content");
        let base_new_crc = crc32(&expected_new_base);
        let base_new_size = expected_new_base.len() as u64;

        // New file
        let new_file_content = b"Brand new character image data";
        let new_file_crc = crc32(new_file_content);
        let new_file_size = new_file_content.len() as u64;

        // 2. Build instructions
        let base_instructions = vec![
            PatchInstruction::CopyOld {
                src_offset: 0,
                length: 10,
            },
            PatchInstruction::NewData {
                length: 13,
                data: b" Updated v101".to_vec(),
            },
            PatchInstruction::NewData {
                length: 8,
                data: b" Content".to_vec(),
            },
            PatchInstruction::EndOfFile,
        ];
        let new_file_instructions = vec![
            PatchInstruction::NewData {
                length: new_file_size,
                data: new_file_content.to_vec(),
            },
            PatchInstruction::EndOfFile,
        ];

        let mut payloads = HashMap::new();
        payloads.insert(
            "Base.wz".to_string(),
            compress_instructions(&base_instructions).unwrap(),
        );
        payloads.insert(
            "New.wz".to_string(),
            compress_instructions(&new_file_instructions).unwrap(),
        );

        let preamble = PatchPreamble::with_entries(vec![
            PreambleEntry {
                path: "Base.wz".to_string(),
                action: PatchAction::Modify,
                old_checksum: base_old_crc,
                old_size: base_old_size,
                new_checksum: base_new_crc,
                new_size: base_new_size,
            },
            PreambleEntry {
                path: "New.wz".to_string(),
                action: PatchAction::Add,
                old_checksum: 0,
                old_size: 0,
                new_checksum: new_file_crc,
                new_size: new_file_size,
            },
            PreambleEntry {
                path: "Old.wz".to_string(),
                action: PatchAction::Delete,
                old_checksum: delete_old_crc,
                old_size: delete_old_size,
                new_checksum: 0,
                new_size: 0,
            },
        ]);

        let patch = ParsedPatch {
            header: PatchHeader::new(100, 101, "Test End to End"),
            preamble,
            payloads,
        };

        // 3. Apply patch
        let engine = PatchEngine::new(&patch);
        let report = engine.apply(&temp_dir, |_| {}).unwrap();

        assert_eq!(report.files_modified, 1);
        assert_eq!(report.files_added, 1);
        assert_eq!(report.files_deleted, 1);

        // 4. Verify filesystem
        assert_eq!(
            fs::read(temp_dir.join("Base.wz")).unwrap(),
            expected_new_base
        );
        assert_eq!(fs::read(temp_dir.join("New.wz")).unwrap(), new_file_content);
        assert!(!temp_dir.join("Old.wz").exists());

        // Cleanup
        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_patch_engine_rejects_path_traversal() {
        assert!(validate_patch_path("valid/sub/file.wz").is_ok());
        assert!(validate_patch_path("Item.wz").is_ok());

        assert!(validate_patch_path("").is_err());
        assert!(validate_patch_path("   ").is_err());
        assert!(validate_patch_path("../Item.wz").is_err());
        assert!(validate_patch_path("a/../../Item.wz").is_err());
        assert!(validate_patch_path("/etc/passwd").is_err());
        assert!(validate_patch_path(r"C:\Windows\System32").is_err());
        assert!(validate_patch_path(r"..\escaped.wz").is_err());
    }
}
