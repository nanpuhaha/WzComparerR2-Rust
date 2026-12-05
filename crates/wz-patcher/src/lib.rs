//! # wz-patcher
//!
//! MapleStory official patch (.patch) parser, statistical analyzer, binary delta
//! merge engine, reverse patch generator, and WZ property serializer / repacker.
//!
//! 100% pure Rust, cross-platform, headless compatible.

pub mod crc;
pub mod error;
pub mod format;
pub mod patcher;
pub mod repacker;

pub use crc::{crc32, Crc32Hasher};
pub use error::{PatcherError, Result};
pub use format::{
    PatchAction, PatchHeader, PatchInstruction, PatchPreamble, PreambleEntry, WZ_PATCH_MAGIC,
};
pub use patcher::{
    apply_instructions_to_buffer, generate_delta_instructions, ParsedPatch, PatchAnalyzer,
    PatchEngine, PatchEntrySummary, PatchProgress, PatchReport, PatchSummary, ReversePatcher,
    ReversePatcherBuilder,
};
pub use repacker::{
    build_pkg1_archive, build_pkg1_archive_with_key, DataDirOptions, DataDirectorySaver,
    DataSaveReport, PackageNode, PropertySerializer, RePacker, DEFAULT_HEADER_LEN,
};
