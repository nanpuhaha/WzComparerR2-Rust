//! Data model for presentation-independent MapleStory tooltips.
//!
//! TooltipData cleanly separates business rules and parsing from visual presentation.
//! Downstream frontends (egui, CLI terminal, HTML web, or Markdown documentation)
//! can consume the strongly-typed structures directly.

use super::style::{TooltipColor, TooltipColors};
use wz_core::node::NodeId;

/// Category of entity described by the tooltip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TooltipCategory {
    Gear,
    Item,
    Skill,
    SetItem,
    Recipe,
}

/// A formatted fragment of text within a tooltip line.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TooltipTextSegment {
    pub text: String,
    pub color: TooltipColor,
    pub bold: bool,
    pub italic: bool,
}

impl TooltipTextSegment {
    /// Create a plain unstyled white text segment.
    pub fn plain<S: Into<String>>(text: S) -> Self {
        Self {
            text: text.into(),
            color: TooltipColors::WHITE,
            bold: false,
            italic: false,
        }
    }

    /// Create a styled text segment with explicit color.
    pub fn colored<S: Into<String>>(text: S, color: TooltipColor) -> Self {
        Self {
            text: text.into(),
            color,
            bold: false,
            italic: false,
        }
    }

    /// Create a bold styled text segment with explicit color.
    pub fn bold<S: Into<String>>(text: S, color: TooltipColor) -> Self {
        Self {
            text: text.into(),
            color,
            bold: true,
            italic: false,
        }
    }
}

/// A single horizontal line in a tooltip containing one or more styled segments.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TooltipLine {
    pub segments: Vec<TooltipTextSegment>,
}

impl TooltipLine {
    /// Create an empty tooltip line.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a line with a single plain text segment.
    pub fn plain<S: Into<String>>(text: S) -> Self {
        Self {
            segments: vec![TooltipTextSegment::plain(text)],
        }
    }

    /// Create a line with a single colored text segment.
    pub fn colored<S: Into<String>>(text: S, color: TooltipColor) -> Self {
        Self {
            segments: vec![TooltipTextSegment::colored(text, color)],
        }
    }

    /// Append a styled text segment to this line.
    pub fn push_segment(&mut self, segment: TooltipTextSegment) {
        self.segments.push(segment);
    }

    /// Combine all segment texts into plain unstyled string.
    pub fn plain_text(&self) -> String {
        self.segments.iter().map(|s| s.text.as_str()).collect()
    }
}

/// A logical visual section in the tooltip, optionally separated by horizontal lines.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TooltipSection {
    pub title: Option<String>,
    pub lines: Vec<TooltipLine>,
    pub has_separator_above: bool,
}

impl TooltipSection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_separator() -> Self {
        Self {
            title: None,
            lines: Vec::new(),
            has_separator_above: true,
        }
    }

    pub fn add_line(&mut self, line: TooltipLine) {
        self.lines.push(line);
    }
}

/// Item or skill header title with scroll upgrade suffix and color styling.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TooltipTitle {
    pub name: String,
    pub sub_name: Option<String>,
    /// Number of successful scroll upgrades (e.g. (+7)).
    pub upgrade_count: u8,
    pub color: TooltipColor,
}

/// Primary icon metadata for item or skill tooltips.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TooltipIcon {
    #[cfg_attr(feature = "serde", serde(skip))]
    pub node_id: Option<NodeId>,
    #[cfg_attr(feature = "serde", serde(skip))]
    pub rgba_data: Option<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub is_cash: bool,
    #[cfg_attr(feature = "serde", serde(skip))]
    pub soul_icon: Option<NodeId>,
}

/// Job requirement flags decoded from MapleStory `reqJob` bitmask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct JobRequirements {
    pub beginner: bool,
    pub warrior: bool,
    pub magician: bool,
    pub bowman: bool,
    pub thief: bool,
    pub pirate: bool,
}

impl JobRequirements {
    /// Decode `reqJob` bitmask (0 = all, 1 = warrior, 2 = magician, 4 = bowman, 8 = thief, 16 = pirate).
    pub fn from_bitmask(req_job: u16) -> Self {
        if req_job == 0 {
            return Self {
                beginner: true,
                warrior: true,
                magician: true,
                bowman: true,
                thief: true,
                pirate: true,
            };
        }
        Self {
            beginner: false,
            warrior: (req_job & 1) != 0,
            magician: (req_job & 2) != 0,
            bowman: (req_job & 4) != 0,
            thief: (req_job & 8) != 0,
            pirate: (req_job & 16) != 0,
        }
    }
}

/// Stat, level, and job requirements to equip an item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TooltipRequirements {
    pub req_level: u16,
    pub level_reduction: u16,
    pub req_str: u16,
    pub req_dex: u16,
    pub req_int: u16,
    pub req_luk: u16,
    pub req_pop: u16,
    pub jobs: JobRequirements,
}

/// Star force enhancement status and limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StarforceInfo {
    /// Currently enhanced star count.
    pub stars: u8,
    /// Maximum available stars for this item level and slot.
    pub max_stars: u8,
    /// Superior equipment flag (high stats per star).
    pub is_superior: bool,
}

/// Breakdown of an individual numerical equipment stat (Base + Bonus + Upgrade + Starforce = Total).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StatEntry {
    pub stat_name: String,
    pub base: i32,
    pub bonus: i32,
    pub upgrade: i32,
    pub starforce: i32,
    pub total: i32,
    pub is_rate: bool,
}

impl StatEntry {
    pub fn new<S: Into<String>>(
        stat_name: S,
        base: i32,
        bonus: i32,
        upgrade: i32,
        starforce: i32,
        is_rate: bool,
    ) -> Self {
        let total = base + bonus + upgrade + starforce;
        Self {
            stat_name: stat_name.into(),
            base,
            bonus,
            upgrade,
            starforce,
            total,
            is_rate,
        }
    }

    /// Check if this stat has any enhancement (bonus, scroll, or starforce).
    pub fn has_enhancements(&self) -> bool {
        self.bonus != 0 || self.upgrade != 0 || self.starforce != 0
    }
}

/// Potential rank grade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PotentialGrade {
    Rare,
    Epic,
    Unique,
    Legendary,
}

impl PotentialGrade {
    pub fn name_en(self) -> &'static str {
        match self {
            Self::Rare => "Rare",
            Self::Epic => "Epic",
            Self::Unique => "Unique",
            Self::Legendary => "Legendary",
        }
    }

    pub fn name_ko(self) -> &'static str {
        match self {
            Self::Rare => "레어",
            Self::Epic => "에픽",
            Self::Unique => "유니크",
            Self::Legendary => "레전드리",
        }
    }

    pub fn color(self) -> TooltipColor {
        match self {
            Self::Rare => TooltipColors::POTENTIAL_RARE,
            Self::Epic => TooltipColors::POTENTIAL_EPIC,
            Self::Unique => TooltipColors::POTENTIAL_UNIQUE,
            Self::Legendary => TooltipColors::POTENTIAL_LEGENDARY,
        }
    }
}

/// Potential or Additional Potential details.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PotentialInfo {
    pub grade: PotentialGrade,
    pub lines: Vec<String>,
}

/// Soul weapon enchantment details.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SoulWeaponInfo {
    pub name: String,
    pub charge_power: i32,
    pub option_text: String,
    pub skill_name: Option<String>,
}

/// Set item relationship summary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetItemSummary {
    pub set_name: String,
    pub total_parts: usize,
    pub active_parts: usize,
}

/// Fully structured, presentation-independent tooltip document.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TooltipData {
    /// Item or skill ID.
    pub id: u32,
    /// Classification category.
    pub category: TooltipCategory,
    /// Header title.
    pub title: TooltipTitle,
    /// Icon graphic metadata.
    pub icon: TooltipIcon,
    /// Special cash label (e.g. "Special Label", "Master Label").
    pub label: Option<String>,
    /// Requirements section (for gears and items).
    pub requirements: Option<TooltipRequirements>,
    /// Star force enhancement status.
    pub starforce: Option<StarforceInfo>,
    /// Numerical stats breakdown.
    pub stats: Vec<StatEntry>,
    /// Equipment category description (e.g. "한벌옷", "모자", "두손검").
    pub gear_type_name: Option<String>,
    /// Weapon attack speed description (e.g. "빠름 (4)").
    pub attack_speed_text: Option<String>,
    /// Potential details.
    pub potential: Option<PotentialInfo>,
    /// Additional Potential details.
    pub additional_potential: Option<PotentialInfo>,
    /// Soul weapon details.
    pub soul_weapon: Option<SoulWeaponInfo>,
    /// Set item details.
    pub set_item: Option<SetItemSummary>,
    /// Item description or flavor text.
    pub desc: Option<String>,
    /// Untradable flag.
    pub is_trade_block: bool,
    /// Cannot be sold to NPC store.
    pub is_not_sale: bool,
    /// Scissors cuttable count remaining.
    pub cuttable_count: Option<u8>,
    /// Arbitrary formatted text sections.
    pub sections: Vec<TooltipSection>,
}

impl TooltipData {
    /// Create a new minimal TooltipData instance.
    pub fn new(id: u32, category: TooltipCategory, title: TooltipTitle) -> Self {
        Self {
            id,
            category,
            title,
            icon: TooltipIcon::default(),
            label: None,
            requirements: None,
            starforce: None,
            stats: Vec::new(),
            gear_type_name: None,
            attack_speed_text: None,
            potential: None,
            additional_potential: None,
            soul_weapon: None,
            set_item: None,
            desc: None,
            is_trade_block: false,
            is_not_sale: false,
            cuttable_count: None,
            sections: Vec::new(),
        }
    }
}
