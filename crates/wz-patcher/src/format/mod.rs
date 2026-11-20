//! Format definitions for Nexon .patch archives.

pub mod header;
pub mod instruction;
pub mod preamble;

pub use header::{PatchHeader, WZ_PATCH_MAGIC};
pub use instruction::{
    PatchInstruction, OPCODE_COPY_OLD, OPCODE_END_OF_FILE, OPCODE_NEW_DATA, OPCODE_SKIP,
};
pub use preamble::{PatchAction, PatchPreamble, PreambleEntry};
