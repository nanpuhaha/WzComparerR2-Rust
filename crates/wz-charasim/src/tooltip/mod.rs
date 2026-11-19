//! Presentation-independent TooltipData engine for MapleStory entities.

pub mod data;
pub mod formatter;
pub mod gear;
pub mod item;
pub mod renderer;
pub mod set_item;
pub mod skill;
pub mod style;

pub use data::{
    JobRequirements, PotentialGrade, PotentialInfo, SoulWeaponInfo, StarforceInfo, StatEntry,
    TooltipCategory, TooltipData, TooltipIcon, TooltipLine, TooltipRequirements, TooltipSection,
    TooltipTextSegment, TooltipTitle,
};
pub use formatter::TooltipFormatter;
pub use gear::{format_attack_speed, format_equip_category, GearTooltipBuilder};
pub use item::{format_item_category, ItemTooltipBuilder};
pub use renderer::{TooltipNineSlice, TooltipRenderedImage, TooltipVisualRenderer};
pub use set_item::{SetEffectStep, SetItemDefinition, SetItemTooltipBuilder};
pub use skill::{format_skill_formula, SkillTooltipBuilder};
pub use style::{TooltipColor, TooltipColors};
