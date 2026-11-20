//! MapleStory domain model crate for WzComparerR2-Rust.
//!
//! Provides strongly-typed domain entities (Item, Equip, Skill, Mob, Npc, Quest, StringTable, Character),
//! UOL and canvas link resolution, coordinate alignment, formula evaluation, and Z-Map layering rules.
//!
//! Designed to operate 100% headless across CLI, server, and WebAssembly targets.

#![warn(missing_debug_implementations)]

pub mod character;
pub mod dialogue;
pub mod equip;
pub mod error;
pub mod formula;
pub mod item;
pub mod mob;
pub mod npc;
pub mod quest;
pub mod resolver;
pub mod skill;
pub mod string_table;
pub mod util;

pub use character::{AvatarPart, AvatarPartType, Character, ComposedSprite, PartFrame, ZMap};
pub use dialogue::{
    DialogueChoice, DialoguePage, DialogueScript, DialogueSession, PlayerContext, ScriptCondition,
    ScriptSegment, TextStyle, MAX_CHOICES_PER_PAGE, MAX_DIALOGUE_DEPTH,
};
pub use equip::{Equip, EquipCategory, EquipStats};
pub use error::{ModelError, Result};
pub use formula::{FormulaError, SkillFormulaEvaluator};
pub use item::{Item, ItemCategory};
pub use mob::Mob;
pub use npc::Npc;
pub use quest::{Quest, QuestRequirement, QuestReward};
pub use resolver::{LinkResolver, MAX_LINK_DEPTH};
pub use skill::{Skill, SkillLevelInfo};
pub use string_table::{StringEntry, StringTable};
pub use util::{format_bool, format_float, format_float_f32};

/// Version of this crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Crate name, for diagnostics.
pub const NAME: &str = "wz-model";
