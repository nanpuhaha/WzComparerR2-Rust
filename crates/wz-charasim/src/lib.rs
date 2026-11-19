//! MapleStory avatar simulation, Z-Map assembly layering, mix dye blending,
//! live WZ catalog search, and in-game visual 9-slice TooltipData engine for WzComparerR2-Rust.
//!
//! # Architecture
//!
//! - [`catalog`]: Indexed search for Character/Item/String WZ data and asset loaders.
//! - [`zmap`]: Official MapleStory `zmap.img` layer ordering registry with dynamic WZ binding.
//! - [`dye`]: Mix dye (믹스염색) and mix lens RGBA color blending algorithms.
//! - [`anchor`]: Hierarchical vector anchor alignment (`navel`, `neck`, `brow`, `hand`).
//! - [`avatar`]: Modular avatar character simulator, weapon action mapping, and compositor.
//! - [`tooltip`]: Presentation-independent `TooltipData` engine and in-game 9-slice visual renderer.
//!
//! Designed to operate 100% headless across CLI, server, and WebAssembly targets.

#![warn(missing_debug_implementations)]

pub mod anchor;
pub mod avatar;
pub mod catalog;
pub mod dye;
pub mod error;
pub mod mount_chair;
pub mod tooltip;
pub mod zmap;

pub use anchor::{
    align_body_part, align_hand_part, align_head, align_head_part, compute_world_brow, BodyAnchors,
    HeadAnchors, RenderBounds,
};
pub use avatar::{
    AssembledFrame, AssembledLayer, AvatarAssembler, AvatarCompositor, AvatarFrameData, AvatarPart,
    AvatarPartKind, CharacterAction, CharacterModel, CompositedImage, EarType, Expression,
    WeaponActionMapper, WeaponType,
};
pub use catalog::{CatalogEntry, WzCatalog};
pub use dye::{
    blend_pixel, blend_rgba8, derive_color_variant_id, extract_color_index, ColorPreset,
    MixDyeConfig,
};
pub use error::{CharasimError, Result};
pub use mount_chair::{BossMobModel, ChairFrame, ChairModel, MountFrame, MountModel};
pub use tooltip::{
    GearTooltipBuilder, ItemTooltipBuilder, SetItemTooltipBuilder, SkillTooltipBuilder,
    TooltipData, TooltipFormatter, TooltipNineSlice, TooltipRenderedImage, TooltipVisualRenderer,
};
pub use zmap::{ZMapRegistry, MAPLESTORY_ZMAP_LAYERS};

/// Version of this crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Crate name, for diagnostics.
pub const NAME: &str = "wz-charasim";
