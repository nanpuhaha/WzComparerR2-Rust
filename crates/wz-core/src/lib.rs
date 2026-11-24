//! Pure-Rust reader and dumper for MapleStory WZ archives.
//!
//! This is a port of [WZ-Dumper](https://github.com/AlphaKave/WZ-Dumper), which
//! in turn built on WzComparerR2's `WzLib`. The goal is byte-for-byte
//! equivalent dumps without a .NET runtime, usable on any platform Rust
//! supports — including `wasm32`.
//!
//! # Layout
//!
//! | layer | module | role |
//! |---|---|---|
//! | wire format | [`crypto`], [`reader`], [`header`] | obfuscation, scalars, headers |
//! | containers | [`archive`], [`pkg1`], [`pkg2`], [`image`], [`ms`], [`snow2`] | directory trees, property trees, MS bundles |
//! | tree | [`node`], [`tree`], [`structure`] | the loaded, navigable model |
//! | payloads | [`png`], [`sound`] | texture decoding, audio extraction |
//! | output | [`dump`] | XML / JSON / asset writing |
//!
//! # Quick start
//!
//! ```no_run
//! use wz_core::{dumper::{DumpOptions, Format, LinkType}, Structure};
//!
//! let mut wz = Structure::load("Base.wz")?;
//! println!("{} images, key {}", wz.image_count, wz.key.name());
//!
//! let mut dumper = DumpOptions {
//!     output_root: std::path::PathBuf::from("out"),
//!     format: Format::Xml,
//!     link_type: LinkType::Copy,
//!     extract_assets: true,
//!     ..Default::default()
//! }
//! .into_dumper(&mut wz);
//! dumper.dump_all()?;
//! # Ok::<(), wz_core::Error>(())
//! ```

#![warn(missing_debug_implementations)]

pub(crate) mod archive;
pub mod audit;
pub mod bc7;
pub(crate) mod bc7_tables;
pub mod cache;
pub mod container;
pub mod crypto;
pub mod dumper;
pub mod error;
pub mod header;
pub mod image;
pub mod ms;
pub mod node;
pub mod pkg1;
pub mod pkg2;
pub mod png;
pub mod reader;
pub mod snow2;
pub mod sound;
pub mod structure;
pub mod tree;

pub use audit::{AuditEngine, AuditFailure, AuditOptions, AuditReport};
pub use cache::{CacheStats, CacheWeight, MemoryCache, SharedMemoryCache};
pub use container::{
    default_maple_path, existing_default_maple_path, is_shard, load_directory, plan_inputs,
    raise_fd_limit, InputPlan, PlannedInput,
};
pub use crypto::KeyType;
pub use dumper::{DumpOptions, Dumper, Format, LinkType};
pub use error::{Error, Result};
pub use node::{NodeEntry, NodeId, Value, ValueKind};
pub use reader::Slice;
pub use structure::{FileKind, ImageMeta, Session, Structure};

/// Version of this crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Crate name, for diagnostics.
pub const NAME: &str = "wz-core";
