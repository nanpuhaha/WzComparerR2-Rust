//! Parser for Nexon .patch archive files.

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use crate::error::{PatcherError, Result};
use crate::format::{PatchAction, PatchHeader, PatchInstruction, PatchPreamble};

/// In-memory parsed representation of a .patch file.
#[derive(Debug, Clone)]
pub struct ParsedPatch {
    pub header: PatchHeader,
    pub preamble: PatchPreamble,
    /// Compressed instruction payload bytes per relative file path.
    pub payloads: HashMap<String, Vec<u8>>,
}

impl ParsedPatch {
    /// Read and parse a patch file from stream.
    pub fn read_from<R: Read>(reader: &mut R) -> Result<Self> {
        let header = PatchHeader::read_from(reader)?;
        let preamble = PatchPreamble::read_from(reader)?;

        let mut payloads = HashMap::new();
        for entry in &preamble.entries {
            if entry.action == PatchAction::Delete {
                continue;
            }
            // Read 4-byte compressed length
            let mut len_buf = [0u8; 4];
            reader.read_exact(&mut len_buf)?;
            let comp_len = u32::from_le_bytes(len_buf) as usize;

            let mut comp_data = vec![0u8; comp_len];
            reader.read_exact(&mut comp_data)?;
            payloads.insert(entry.path.clone(), comp_data);
        }

        Ok(Self {
            header,
            preamble,
            payloads,
        })
    }

    /// Decompress and decode instructions for a specific target file path.
    pub fn get_instructions(&self, path: &str) -> Result<Vec<PatchInstruction>> {
        let comp_data = self.payloads.get(path).ok_or_else(|| {
            PatcherError::PreambleError(format!("No payload found for file: {}", path))
        })?;

        let mut decoder = ZlibDecoder::new(Cursor::new(comp_data));
        let mut decompressed = Vec::new();
        decoder
            .read_to_end(&mut decompressed)
            .map_err(|e| PatcherError::DecompressionFailed(e.to_string()))?;

        let mut cursor = Cursor::new(&decompressed);
        let mut instructions = Vec::new();
        loop {
            let inst = PatchInstruction::read_from(&mut cursor)?;
            let is_eof = inst == PatchInstruction::EndOfFile;
            instructions.push(inst);
            if is_eof {
                break;
            }
        }
        Ok(instructions)
    }

    /// Serialize the entire patch archive into a writable stream.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<()> {
        self.header.write_to(writer)?;
        self.preamble.write_to(writer)?;

        for entry in &self.preamble.entries {
            if entry.action == PatchAction::Delete {
                continue;
            }
            let comp_data = self.payloads.get(&entry.path).ok_or_else(|| {
                PatcherError::PreambleError(format!("Missing payload for entry: {}", entry.path))
            })?;
            writer.write_all(&(comp_data.len() as u32).to_le_bytes())?;
            writer.write_all(comp_data)?;
        }
        Ok(())
    }
}

/// Helper to compress and encode a slice of instructions.
pub fn compress_instructions(instructions: &[PatchInstruction]) -> Result<Vec<u8>> {
    let mut raw_buf = Vec::new();
    for inst in instructions {
        inst.write_to(&mut raw_buf)?;
    }

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&raw_buf)
        .map_err(|e| PatcherError::CompressionFailed(e.to_string()))?;
    encoder
        .finish()
        .map_err(|e| PatcherError::CompressionFailed(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::PreambleEntry;

    #[test]
    fn test_patch_parser_round_trip() {
        let header = PatchHeader::new(100, 101, "Test Patch");
        let mut preamble = PatchPreamble::new();
        preamble.add_entry(PreambleEntry {
            path: "Base.wz".to_string(),
            action: PatchAction::Modify,
            old_checksum: 0x1111_1111,
            old_size: 100,
            new_checksum: 0x2222_2222,
            new_size: 110,
        });

        let instructions = vec![
            PatchInstruction::CopyOld {
                src_offset: 0,
                length: 50,
            },
            PatchInstruction::NewData {
                length: 10,
                data: vec![0xAA; 10],
            },
            PatchInstruction::CopyOld {
                src_offset: 50,
                length: 50,
            },
            PatchInstruction::EndOfFile,
        ];
        let comp = compress_instructions(&instructions).unwrap();

        let mut payloads = HashMap::new();
        payloads.insert("Base.wz".to_string(), comp);

        let patch = ParsedPatch {
            header,
            preamble,
            payloads,
        };

        let mut buf = Vec::new();
        patch.write_to(&mut buf).unwrap();

        let mut cursor = Cursor::new(&buf);
        let parsed = ParsedPatch::read_from(&mut cursor).unwrap();

        assert_eq!(parsed.header, patch.header);
        assert_eq!(parsed.preamble, patch.preamble);
        let decoded_insts = parsed.get_instructions("Base.wz").unwrap();
        assert_eq!(decoded_insts, instructions);
    }
}
