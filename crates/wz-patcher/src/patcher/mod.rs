//! Patch parsing, analysis, binary merging, and reverse patch generation.

pub mod analyzer;
pub mod engine;
pub mod parser;
pub mod reverse_builder;

pub use analyzer::{PatchAnalyzer, PatchEntrySummary, PatchSummary};
pub use engine::{PatchEngine, PatchProgress, PatchReport};
pub use parser::{compress_instructions, ParsedPatch};
pub use reverse_builder::{generate_delta_instructions, ReversePatcherBuilder};
