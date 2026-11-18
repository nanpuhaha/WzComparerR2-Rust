//! MapleStory domain model crate for WzComparerR2-Rust.
//!
//! Provides strongly-typed domain entities (Item, Equip, Skill, StringTable, Character),
//! UOL and canvas link resolution, coordinate alignment, and Z-Map layering rules.
//!
//! Designed to operate 100% headless across CLI, server, and WebAssembly targets.

#![warn(missing_debug_implementations)]

pub mod character;
pub mod equip;
pub mod error;
pub mod item;
pub mod resolver;
pub mod skill;
pub mod string_table;
pub mod util;

pub use character::{AvatarPart, AvatarPartType, Character, ComposedSprite, PartFrame, ZMap};
pub use equip::{Equip, EquipCategory, EquipStats};
pub use error::{ModelError, Result};
pub use item::{Item, ItemCategory};
pub use resolver::{LinkResolver, MAX_LINK_DEPTH};
pub use skill::{Skill, SkillLevelInfo};
pub use string_table::{StringEntry, StringTable};
pub use util::{format_bool, format_float, format_float_f32};

/// Version of this crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Crate name, for diagnostics.
pub const NAME: &str = "wz-model";
