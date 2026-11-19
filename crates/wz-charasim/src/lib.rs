//! MapleStory avatar simulation, Z-Map assembly layering, mix dye blending,
//! and presentation-independent TooltipData engine for WzComparerR2-Rust.
//!
//! # Architecture
//!
//! - [`zmap`]: Official MapleStory `zmap.img` back-to-front layer ordering registry.
//! - [`dye`]: Mix dye (믹스염색) and mix lens RGBA color blending algorithms.
//! - [`anchor`]: Hierarchical vector anchor alignment (`navel`, `neck`, `brow`, `hand`).
//! - [`avatar`]: Modular avatar character simulator, frame assembler, and headless software compositor.
//! - [`tooltip`]: Presentation-independent `TooltipData` engine (Gear, Item, Skill, SetItem)
//!   with multi-format exporters (Plain text, Markdown, HTML, JSON).
//!
//! Designed to operate 100% headless across CLI, server, and WebAssembly targets.

#![warn(missing_debug_implementations)]

pub mod anchor;
pub mod avatar;
pub mod dye;
pub mod error;
pub mod tooltip;
pub mod zmap;

pub use anchor::{
    align_body_part, align_hand_part, align_head, align_head_part, compute_world_brow, BodyAnchors,
    HeadAnchors, RenderBounds,
};
pub use avatar::{
    AssembledFrame, AssembledLayer, AvatarAssembler, AvatarCompositor, AvatarFrameData, AvatarPart,
    AvatarPartKind, CharacterAction, CharacterModel, CompositedImage, EarType, Expression,
};
pub use dye::{
    blend_pixel, blend_rgba8, derive_color_variant_id, extract_color_index, ColorPreset,
    MixDyeConfig,
};
pub use error::{CharasimError, Result};
pub use tooltip::{
    GearTooltipBuilder, ItemTooltipBuilder, SetItemTooltipBuilder, SkillTooltipBuilder,
    TooltipData, TooltipFormatter,
};
pub use zmap::{ZMapRegistry, MAPLESTORY_ZMAP_LAYERS};

/// Version of this crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Crate name, for diagnostics.
pub const NAME: &str = "wz-charasim";
