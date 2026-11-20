//! Preamble block holding the file update manifest and CRC checksums.

use crate::error::{PatcherError, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

/// Update action for a single file entry in the patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum PatchAction {
    /// Modify an existing file via binary delta instructions
    Modify = 0,
    /// Add a brand-new file
    Add = 1,
    /// Delete an obsolete file
    Delete = 2,
}

impl PatchAction {
    pub fn from_u8(val: u8) -> Result<Self> {
        match val {
            0 => Ok(Self::Modify),
            1 => Ok(Self::Add),
            2 => Ok(Self::Delete),
            other => Err(PatcherError::PreambleError(format!(
                "Invalid action opcode: {}",
                other
            ))),
        }
    }
}

/// Metadata entry for a single target file within the patch preamble.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreambleEntry {
    /// Target relative path (e.g. "Base.wz", "Character/00002000.img", "MapleStory.exe")
    pub path: String,
    /// Action to execute
    pub action: PatchAction,
    /// Expected CRC32 checksum of the existing source file (for Modify / Delete)
    pub old_checksum: u32,
    /// Expected byte size of the existing source file
    pub old_size: u64,
    /// Expected CRC32 checksum after patch application (for Modify / Add)
    pub new_checksum: u32,
    /// Expected byte size after patch application
    pub new_size: u64,
}

/// Complete preamble manifest representing the patch contract.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchPreamble {
    pub entries: Vec<PreambleEntry>,
}

impl PatchPreamble {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn with_entries(entries: Vec<PreambleEntry>) -> Self {
        Self { entries }
    }

    pub fn add_entry(&mut self, entry: PreambleEntry) {
        self.entries.push(entry);
    }

    /// Read preamble manifest from binary stream.
    pub fn read_from<R: Read>(reader: &mut R) -> Result<Self> {
        let mut count_buf = [0u8; 4];
        reader.read_exact(&mut count_buf)?;
        let count = u32::from_le_bytes(count_buf) as usize;

        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            // Path length (u16) + UTF-8 bytes
            let mut path_len_buf = [0u8; 2];
            reader.read_exact(&mut path_len_buf)?;
            let path_len = u16::from_le_bytes(path_len_buf) as usize;
            let mut path_bytes = vec![0u8; path_len];
            reader.read_exact(&mut path_bytes)?;
            let path = String::from_utf8(path_bytes)
                .map_err(|e| PatcherError::PreambleError(format!("Invalid path UTF-8: {}", e)))?;

            // Action (u8)
            let mut action_buf = [0u8; 1];
            reader.read_exact(&mut action_buf)?;
            let action = PatchAction::from_u8(action_buf[0])?;

            // Checksums and sizes
            let mut meta_buf = [0u8; 24]; // old_crc(4) + old_size(8) + new_crc(4) + new_size(8)
            reader.read_exact(&mut meta_buf)?;
            let old_checksum = u32::from_le_bytes(meta_buf[0..4].try_into().map_err(|e| {
                PatcherError::PreambleError(format!("Invalid old_checksum slice: {e}"))
            })?);
            let old_size = u64::from_le_bytes(meta_buf[4..12].try_into().map_err(|e| {
                PatcherError::PreambleError(format!("Invalid old_size slice: {e}"))
            })?);
            let new_checksum = u32::from_le_bytes(meta_buf[12..16].try_into().map_err(|e| {
                PatcherError::PreambleError(format!("Invalid new_checksum slice: {e}"))
            })?);
            let new_size = u64::from_le_bytes(meta_buf[16..24].try_into().map_err(|e| {
                PatcherError::PreambleError(format!("Invalid new_size slice: {e}"))
            })?);

            entries.push(PreambleEntry {
                path,
                action,
                old_checksum,
                old_size,
                new_checksum,
                new_size,
            });
        }

        Ok(Self { entries })
    }

    /// Write preamble manifest to binary stream.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<()> {
        writer.write_all(&(self.entries.len() as u32).to_le_bytes())?;
        for entry in &self.entries {
            let path_bytes = entry.path.as_bytes();
            if path_bytes.len() > u16::MAX as usize {
                return Err(PatcherError::PreambleError(format!(
                    "Path too long: {}",
                    entry.path
                )));
            }
            writer.write_all(&(path_bytes.len() as u16).to_le_bytes())?;
            writer.write_all(path_bytes)?;
            writer.write_all(&[entry.action as u8])?;

            writer.write_all(&entry.old_checksum.to_le_bytes())?;
            writer.write_all(&entry.old_size.to_le_bytes())?;
            writer.write_all(&entry.new_checksum.to_le_bytes())?;
            writer.write_all(&entry.new_size.to_le_bytes())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preamble_round_trip() {
        let mut preamble = PatchPreamble::new();
        preamble.add_entry(PreambleEntry {
            path: "Base.wz".to_string(),
            action: PatchAction::Modify,
            old_checksum: 0x1234_5678,
            old_size: 1024,
            new_checksum: 0x9ABC_DEF0,
            new_size: 2048,
        });
        preamble.add_entry(PreambleEntry {
            path: "Character/Cap/01000000.img".to_string(),
            action: PatchAction::Add,
            old_checksum: 0,
            old_size: 0,
            new_checksum: 0xCAFE_BABE,
            new_size: 512,
        });

        let mut buf = Vec::new();
        preamble.write_to(&mut buf).unwrap();

        let mut cursor = std::io::Cursor::new(&buf);
        let decoded = PatchPreamble::read_from(&mut cursor).unwrap();
        assert_eq!(preamble, decoded);
    }
}
