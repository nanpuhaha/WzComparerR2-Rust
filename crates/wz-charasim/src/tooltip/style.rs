//! Tooltip color palettes and styling tokens matching WzComparerR2.

/// Standard 24-bit RGB color representation for tooltip text and borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TooltipColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl TooltipColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Hexadecimal color string formatted as `#RRGGBB`.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Convert from RGB integer `0xRRGGBB`.
    pub const fn from_u32(val: u32) -> Self {
        Self {
            r: ((val >> 16) & 0xFF) as u8,
            g: ((val >> 8) & 0xFF) as u8,
            b: (val & 0xFF) as u8,
        }
    }
}

/// Standard color tokens replicating WzComparerR2 tooltip rendering.
#[derive(Debug)]
pub struct TooltipColors;

impl TooltipColors {
    /// Pure white (#FFFFFF) - standard body text.
    pub const WHITE: TooltipColor = TooltipColor::new(255, 255, 255);
    /// Orange (#FFAA00) - item title, primary highlight.
    pub const ORANGE: TooltipColor = TooltipColor::new(255, 170, 0);
    /// Bonus flame option green (#66FF00) - authentic in-game additional options.
    pub const BONUS_GREEN: TooltipColor = TooltipColor::new(102, 255, 0);
    /// Alias for backward compatibility.
    pub const BONUS_CYAN: TooltipColor = TooltipColor::new(102, 255, 255);
    /// Scroll upgrade blue/cyan (#66FFFF).
    pub const SCROLL_CYAN: TooltipColor = TooltipColor::new(102, 255, 255);
    /// Yellow (#FFFF00) - scroll upgrades & star force enhancement.
    pub const UPGRADE_YELLOW: TooltipColor = TooltipColor::new(255, 255, 0);
    /// Star force enhancement gold (#FFCC00).
    pub const STARFORCE_YELLOW: TooltipColor = TooltipColor::new(255, 204, 0);
    /// Lime Green (#99FF00) - set items, additional stats.
    pub const SET_GREEN: TooltipColor = TooltipColor::new(153, 255, 0);
    /// Red (#FF4444) - requirement unmet, warning, negative stats.
    pub const WARNING_RED: TooltipColor = TooltipColor::new(255, 68, 68);
    /// Medium Gray (#888888) - descriptions, disabled requirements.
    pub const GRAY: TooltipColor = TooltipColor::new(136, 136, 136);
    /// Dark Gray (#444444) - separator lines, inactive set effects.
    pub const DARK_GRAY: TooltipColor = TooltipColor::new(68, 68, 68);

    // Potential Grade Colors
    /// Rare potential rank (#6699FF).
    pub const POTENTIAL_RARE: TooltipColor = TooltipColor::new(102, 153, 255);
    /// Epic potential rank (#9933FF).
    pub const POTENTIAL_EPIC: TooltipColor = TooltipColor::new(153, 51, 255);
    /// Unique potential rank (#FFCC00).
    pub const POTENTIAL_UNIQUE: TooltipColor = TooltipColor::new(255, 204, 0);
    /// Legendary potential rank (#00FF33).
    pub const POTENTIAL_LEGENDARY: TooltipColor = TooltipColor::new(0, 255, 51);
    /// Special / Cash label (#CC66FF).
    pub const SPECIAL_PURPLE: TooltipColor = TooltipColor::new(204, 102, 255);
}
