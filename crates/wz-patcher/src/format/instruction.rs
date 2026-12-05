//! Binary delta instructions (patch parts).

use crate::error::{PatcherError, Result};
use std::io::{Read, Write};

/// Opcode constants
pub const OPCODE_COPY_OLD: u8 = 0x01;
pub const OPCODE_NEW_DATA: u8 = 0x02;
pub const OPCODE_SKIP: u8 = 0x03;
pub const OPCODE_END_OF_FILE: u8 = 0xFF;

/// Binary delta instruction specifying how to construct target bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchInstruction {
    /// Copy unchanged data from source file at `src_offset` for `length` bytes.
    CopyOld { src_offset: u64, length: u64 },
    /// Insert new data payload directly.
    NewData { length: u64, data: Vec<u8> },
    /// Fill target with zeros or skip forward.
    Skip { length: u64 },
    /// Marks the end of instructions for the current file.
    EndOfFile,
}

impl PatchInstruction {
    /// Read one instruction from stream.
    pub fn read_from<R: Read>(reader: &mut R) -> Result<Self> {
        let mut opcode_buf = [0u8; 1];
        reader.read_exact(&mut opcode_buf)?;
        match opcode_buf[0] {
            OPCODE_COPY_OLD => {
                let mut buf = [0u8; 16];
                reader.read_exact(&mut buf)?;
                let src_offset = u64::from_le_bytes([
                    buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
                ]);
                let length = u64::from_le_bytes([
                    buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
                ]);
                Ok(Self::CopyOld { src_offset, length })
            }
            OPCODE_NEW_DATA => {
                let mut len_buf = [0u8; 8];
                reader.read_exact(&mut len_buf)?;
                let length = u64::from_le_bytes(len_buf);
                let mut data = vec![0u8; length as usize];
                reader.read_exact(&mut data)?;
                Ok(Self::NewData { length, data })
            }
            OPCODE_SKIP => {
                let mut len_buf = [0u8; 8];
                reader.read_exact(&mut len_buf)?;
                let length = u64::from_le_bytes(len_buf);
                Ok(Self::Skip { length })
            }
            OPCODE_END_OF_FILE => Ok(Self::EndOfFile),
            other => Err(PatcherError::UnsupportedInstruction(other)),
        }
    }

    /// Write one instruction to stream.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<()> {
        match self {
            Self::CopyOld { src_offset, length } => {
                writer.write_all(&[OPCODE_COPY_OLD])?;
                writer.write_all(&src_offset.to_le_bytes())?;
                writer.write_all(&length.to_le_bytes())?;
            }
            Self::NewData { length, data } => {
                writer.write_all(&[OPCODE_NEW_DATA])?;
                writer.write_all(&length.to_le_bytes())?;
                writer.write_all(data)?;
            }
            Self::Skip { length } => {
                writer.write_all(&[OPCODE_SKIP])?;
                writer.write_all(&length.to_le_bytes())?;
            }
            Self::EndOfFile => {
                writer.write_all(&[OPCODE_END_OF_FILE])?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_instructions_round_trip() {
        let instructions = vec![
            PatchInstruction::CopyOld {
                src_offset: 100,
                length: 50,
            },
            PatchInstruction::NewData {
                length: 4,
                data: vec![1, 2, 3, 4],
            },
            PatchInstruction::Skip { length: 16 },
            PatchInstruction::EndOfFile,
        ];

        let mut buf = Vec::new();
        for inst in &instructions {
            inst.write_to(&mut buf).unwrap();
        }

        let mut cursor = std::io::Cursor::new(&buf);
        let mut decoded = Vec::new();
        loop {
            let inst = PatchInstruction::read_from(&mut cursor).unwrap();
            let is_eof = inst == PatchInstruction::EndOfFile;
            decoded.push(inst);
            if is_eof {
                break;
            }
        }

        assert_eq!(instructions, decoded);
    }
}
