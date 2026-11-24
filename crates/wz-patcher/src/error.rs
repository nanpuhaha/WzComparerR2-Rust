//! Error types for patcher and repacker operations.

use std::path::PathBuf;
use thiserror::Error;

/// Result alias for patcher operations.
pub type Result<T> = std::result::Result<T, PatcherError>;

/// Errors encountered during patch parsing, application, or WZ repacking.
#[derive(Debug, Error)]
pub enum PatcherError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Corrupt patch header: {0}")]
    CorruptHeader(String),

    #[error("Invalid patch format: {0}")]
    InvalidFormat(String),

    #[error("Invalid patch magic signature: expected {expected:?}, found {found:?}")]
    InvalidMagic { expected: Vec<u8>, found: Vec<u8> },

    #[error("Preamble parsing error: {0}")]
    PreambleError(String),

    #[error(
        "Fast-fail pre-check failed: {count} prerequisite files mismatch or missing:\n{details}"
    )]
    FastFailValidationFailed { count: usize, details: String },

    #[error("Checksum mismatch for '{file}': expected 0x{expected:08X}, got 0x{actual:08X}")]
    ChecksumMismatch {
        file: String,
        expected: u32,
        actual: u32,
    },

    #[error("File size mismatch for '{file}': expected {expected} bytes, got {actual} bytes")]
    SizeMismatch {
        file: String,
        expected: u64,
        actual: u64,
    },

    #[error("Zlib decompression error: {0}")]
    DecompressionFailed(String),

    #[error("Zlib compression error: {0}")]
    CompressionFailed(String),

    #[error("Unsupported patch instruction opcode: 0x{0:02X}")]
    UnsupportedInstruction(u8),

    #[error("Source file not found: {0}")]
    SourceFileNotFound(PathBuf),

    #[error("WZ property serialization error: {0}")]
    SerializationError(String),

    #[error("WZ repacking / archive creation error: {0}")]
    RePackerError(String),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
