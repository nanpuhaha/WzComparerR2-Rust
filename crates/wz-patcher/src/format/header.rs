//! Patch archive header definition.

use crate::error::{PatcherError, Result};
use std::io::{Read, Write};

/// Nexon official .patch header magic: "WzPatch\x1A"
pub const WZ_PATCH_MAGIC: [u8; 8] = [b'W', b'z', b'P', b'a', b't', b'c', b'h', 0x1A];

/// Header metadata for a MapleStory patch file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchHeader {
    /// Source client version (e.g. 100)
    pub version_from: u32,
    /// Target client version (e.g. 101)
    pub version_to: u32,
    /// Patch notes / release notice text
    pub notice: String,
}

impl PatchHeader {
    /// Create a new patch header.
    pub fn new(version_from: u32, version_to: u32, notice: impl Into<String>) -> Self {
        Self {
            version_from,
            version_to,
            notice: notice.into(),
        }
    }

    /// Read patch header from stream.
    pub fn read_from<R: Read>(reader: &mut R) -> Result<Self> {
        let mut magic = [0u8; 8];
        reader.read_exact(&mut magic)?;
        if magic != WZ_PATCH_MAGIC {
            return Err(PatcherError::InvalidMagic {
                expected: WZ_PATCH_MAGIC.to_vec(),
                found: magic.to_vec(),
            });
        }

        let mut ver_buf = [0u8; 8];
        reader.read_exact(&mut ver_buf)?;
        let version_from = u32::from_le_bytes([ver_buf[0], ver_buf[1], ver_buf[2], ver_buf[3]]);
        let version_to = u32::from_le_bytes([ver_buf[4], ver_buf[5], ver_buf[6], ver_buf[7]]);

        let mut len_buf = [0u8; 4];
        reader.read_exact(&mut len_buf)?;
        let notice_len = u32::from_le_bytes(len_buf) as usize;

        let mut notice_bytes = vec![0u8; notice_len];
        if notice_len > 0 {
            reader.read_exact(&mut notice_bytes)?;
        }
        let notice = String::from_utf8_lossy(&notice_bytes).to_string();

        Ok(Self {
            version_from,
            version_to,
            notice,
        })
    }

    /// Write patch header to stream.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<()> {
        writer.write_all(&WZ_PATCH_MAGIC)?;
        writer.write_all(&self.version_from.to_le_bytes())?;
        writer.write_all(&self.version_to.to_le_bytes())?;

        let notice_bytes = self.notice.as_bytes();
        writer.write_all(&(notice_bytes.len() as u32).to_le_bytes())?;
        writer.write_all(notice_bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_patch_header_round_trip() {
        let header = PatchHeader::new(1124, 1125, "KMST 1.1.25 Maintenance Patch");
        let mut buffer = Vec::new();
        header.write_to(&mut buffer).unwrap();

        let mut cursor = std::io::Cursor::new(&buffer);
        let decoded = PatchHeader::read_from(&mut cursor).unwrap();
        assert_eq!(header, decoded);
    }
}
