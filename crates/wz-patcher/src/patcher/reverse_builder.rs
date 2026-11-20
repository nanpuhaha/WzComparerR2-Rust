//! Reverse patcher builder and forward patch generator from directory states.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::crc::crc32;
use crate::error::Result;
use crate::format::{PatchAction, PatchHeader, PatchInstruction, PatchPreamble, PreambleEntry};
use crate::patcher::parser::{compress_instructions, ParsedPatch};

/// Minimum block length to consider for a CopyOld match.
const MIN_COPY_BLOCK: usize = 16;

/// Generates binary delta instructions between two byte buffers.
pub fn generate_delta_instructions(old_bytes: &[u8], new_bytes: &[u8]) -> Vec<PatchInstruction> {
    let mut instructions = Vec::new();
    let mut new_cursor = 0usize;

    // Build a lookup index for old_bytes: chunk(16) -> offset
    // To keep memory bounded, index every 16th byte
    let mut old_index: HashMap<&[u8], usize> = HashMap::new();
    if old_bytes.len() >= MIN_COPY_BLOCK {
        let mut i = 0;
        while i + MIN_COPY_BLOCK <= old_bytes.len() {
            old_index
                .entry(&old_bytes[i..i + MIN_COPY_BLOCK])
                .or_insert(i);
            i += 8; // step 8 bytes
        }
    }

    let mut pending_new = Vec::new();

    while new_cursor < new_bytes.len() {
        let remaining_new = new_bytes.len() - new_cursor;
        let mut best_match: Option<(usize, usize)> = None; // (old_offset, match_len)

        if remaining_new >= MIN_COPY_BLOCK {
            let probe = &new_bytes[new_cursor..new_cursor + MIN_COPY_BLOCK];
            if let Some(&old_start) = old_index.get(probe) {
                // Extend match forward as much as possible
                let mut match_len = MIN_COPY_BLOCK;
                while old_start + match_len < old_bytes.len()
                    && new_cursor + match_len < new_bytes.len()
                    && old_bytes[old_start + match_len] == new_bytes[new_cursor + match_len]
                {
                    match_len += 1;
                }
                best_match = Some((old_start, match_len));
            }
        }

        if let Some((old_start, match_len)) = best_match {
            // Flush any pending new bytes before emitting CopyOld
            if !pending_new.is_empty() {
                instructions.push(PatchInstruction::NewData {
                    length: pending_new.len() as u64,
                    data: std::mem::take(&mut pending_new),
                });
            }
            instructions.push(PatchInstruction::CopyOld {
                src_offset: old_start as u64,
                length: match_len as u64,
            });
            new_cursor += match_len;
        } else {
            pending_new.push(new_bytes[new_cursor]);
            new_cursor += 1;
        }
    }

    if !pending_new.is_empty() {
        instructions.push(PatchInstruction::NewData {
            length: pending_new.len() as u64,
            data: pending_new,
        });
    }

    instructions.push(PatchInstruction::EndOfFile);
    instructions
}

/// Builder that analyzes two versions of client assets and produces a .patch archive.
pub struct ReversePatcherBuilder;

impl ReversePatcherBuilder {
    /// Build a forward patch (transforming old_dir into new_dir).
    pub fn build_patch(
        old_dir: &Path,
        new_dir: &Path,
        version_from: u32,
        version_to: u32,
        notice: impl Into<String>,
    ) -> Result<ParsedPatch> {
        let old_files = collect_relative_files(old_dir)?;
        let new_files = collect_relative_files(new_dir)?;

        let all_paths: HashSet<String> =
            old_files.keys().chain(new_files.keys()).cloned().collect();
        let mut sorted_paths: Vec<String> = all_paths.into_iter().collect();
        sorted_paths.sort();

        let mut preamble = PatchPreamble::new();
        let mut payloads = HashMap::new();

        for rel_path in sorted_paths {
            let in_old = old_files.get(&rel_path);
            let in_new = new_files.get(&rel_path);

            match (in_old, in_new) {
                (Some(&(old_crc, old_size)), Some(&(new_crc, new_size))) => {
                    if old_crc == new_crc && old_size == new_size {
                        // Unmodified, skip
                        continue;
                    }
                    // Modified
                    let old_data = fs::read(old_dir.join(&rel_path))?;
                    let new_data = fs::read(new_dir.join(&rel_path))?;
                    let instructions = generate_delta_instructions(&old_data, &new_data);
                    let comp_payload = compress_instructions(&instructions)?;

                    preamble.add_entry(PreambleEntry {
                        path: rel_path.clone(),
                        action: PatchAction::Modify,
                        old_checksum: old_crc,
                        old_size,
                        new_checksum: new_crc,
                        new_size,
                    });
                    payloads.insert(rel_path, comp_payload);
                }
                (None, Some(&(new_crc, new_size))) => {
                    // Added
                    let new_data = fs::read(new_dir.join(&rel_path))?;
                    let instructions = vec![
                        PatchInstruction::NewData {
                            length: new_size,
                            data: new_data,
                        },
                        PatchInstruction::EndOfFile,
                    ];
                    let comp_payload = compress_instructions(&instructions)?;

                    preamble.add_entry(PreambleEntry {
                        path: rel_path.clone(),
                        action: PatchAction::Add,
                        old_checksum: 0,
                        old_size: 0,
                        new_checksum: new_crc,
                        new_size,
                    });
                    payloads.insert(rel_path, comp_payload);
                }
                (Some(&(old_crc, old_size)), None) => {
                    // Deleted
                    preamble.add_entry(PreambleEntry {
                        path: rel_path,
                        action: PatchAction::Delete,
                        old_checksum: old_crc,
                        old_size,
                        new_checksum: 0,
                        new_size: 0,
                    });
                }
                (None, None) => unreachable!(),
            }
        }

        let header = PatchHeader::new(version_from, version_to, notice);
        Ok(ParsedPatch {
            header,
            preamble,
            payloads,
        })
    }

    /// Build a reverse patch (rolling back new_dir to old_dir).
    pub fn build_reverse_patch(
        old_dir: &Path,
        new_dir: &Path,
        version_new: u32,
        version_old: u32,
        notice: impl Into<String>,
    ) -> Result<ParsedPatch> {
        // Reverse patch transforms new_dir into old_dir
        Self::build_patch(new_dir, old_dir, version_new, version_old, notice)
    }
}

/// Recursively collect relative paths of all files in directory along with (CRC32, size).
fn collect_relative_files(base_dir: &Path) -> Result<HashMap<String, (u32, u64)>> {
    let mut map = HashMap::new();
    if !base_dir.exists() {
        return Ok(map);
    }

    fn walk(
        dir: &Path,
        base_dir: &Path,
        map: &mut HashMap<String, (u32, u64)>,
    ) -> std::io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                walk(&path, base_dir, map)?;
            } else if path.is_file() {
                let rel = path
                    .strip_prefix(base_dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let bytes = fs::read(&path)?;
                let crc = crc32(&bytes);
                let size = bytes.len() as u64;
                map.insert(rel, (crc, size));
            }
        }
        Ok(())
    }

    walk(base_dir, base_dir, &mut map)?;
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_delta_instructions_exact_reconstruction() {
        let old = b"The quick brown fox jumps over the lazy dog. 1234567890ABCDEF.";
        let new = b"The quick brown fox LEAPS over the lazy dog! 1234567890ABCDEF added.";

        let insts = generate_delta_instructions(old, new);

        // Apply instructions manually
        let mut reconstructed = Vec::new();
        for inst in insts {
            match inst {
                PatchInstruction::CopyOld { src_offset, length } => {
                    let start = src_offset as usize;
                    let end = start + length as usize;
                    reconstructed.extend_from_slice(&old[start..end]);
                }
                PatchInstruction::NewData { length: _, data } => {
                    reconstructed.extend_from_slice(&data);
                }
                PatchInstruction::Skip { length } => {
                    reconstructed.resize(reconstructed.len() + length as usize, 0);
                }
                PatchInstruction::EndOfFile => break,
            }
        }

        assert_eq!(&reconstructed, new);
    }
}
