//! Action and expression animations for MapleStory character avatars.

use std::fmt;

/// Standard character motions / actions in MapleStory.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CharacterAction {
    Stand1,
    Stand2,
    Walk1,
    Walk2,
    Prone,
    Fly,
    Jump,
    Sit,
    Ladder,
    Rope,
    Alert,
    Heal,
    SwingT1,
    SwingT2,
    SwingT3,
    SwingTF,
    SwingP1,
    SwingP2,
    SwingO1,
    SwingO2,
    SwingO3,
    SwingOF,
    StabO1,
    StabO2,
    StabOF,
    StabT1,
    StabT2,
    StabTF,
    Shoot1,
    Shoot2,
    ShootF,
    Custom(String),
}

impl CharacterAction {
    /// Action node name in WZ structure (e.g. "stand1", "walk1").
    pub fn as_str(&self) -> &str {
        match self {
            Self::Stand1 => "stand1",
            Self::Stand2 => "stand2",
            Self::Walk1 => "walk1",
            Self::Walk2 => "walk2",
            Self::Prone => "prone",
            Self::Fly => "fly",
            Self::Jump => "jump",
            Self::Sit => "sit",
            Self::Ladder => "ladder",
            Self::Rope => "rope",
            Self::Alert => "alert",
            Self::Heal => "heal",
            Self::SwingT1 => "swingT1",
            Self::SwingT2 => "swingT2",
            Self::SwingT3 => "swingT3",
            Self::SwingTF => "swingTF",
            Self::SwingP1 => "swingP1",
            Self::SwingP2 => "swingP2",
            Self::SwingO1 => "swingO1",
            Self::SwingO2 => "swingO2",
            Self::SwingO3 => "swingO3",
            Self::SwingOF => "swingOF",
            Self::StabO1 => "stabO1",
            Self::StabO2 => "stabO2",
            Self::StabOF => "stabOF",
            Self::StabT1 => "stabT1",
            Self::StabT2 => "stabT2",
            Self::StabTF => "stabTF",
            Self::Shoot1 => "shoot1",
            Self::Shoot2 => "shoot2",
            Self::ShootF => "shootF",
            Self::Custom(s) => s.as_str(),
        }
    }

    /// Parse an action string name.
    pub fn from_name(name: &str) -> Self {
        match name {
            "stand1" => Self::Stand1,
            "stand2" => Self::Stand2,
            "walk1" => Self::Walk1,
            "walk2" => Self::Walk2,
            "prone" => Self::Prone,
            "fly" => Self::Fly,
            "jump" => Self::Jump,
            "sit" => Self::Sit,
            "ladder" => Self::Ladder,
            "rope" => Self::Rope,
            "alert" => Self::Alert,
            "heal" => Self::Heal,
            "swingT1" => Self::SwingT1,
            "swingT2" => Self::SwingT2,
            "swingT3" => Self::SwingT3,
            "swingTF" => Self::SwingTF,
            "swingP1" => Self::SwingP1,
            "swingP2" => Self::SwingP2,
            "swingO1" => Self::SwingO1,
            "swingO2" => Self::SwingO2,
            "swingO3" => Self::SwingO3,
            "swingOF" => Self::SwingOF,
            "stabO1" => Self::StabO1,
            "stabO2" => Self::StabO2,
            "stabOF" => Self::StabOF,
            "stabT1" => Self::StabT1,
            "stabT2" => Self::StabT2,
            "stabTF" => Self::StabTF,
            "shoot1" => Self::Shoot1,
            "shoot2" => Self::Shoot2,
            "shootF" => Self::ShootF,
            _ => Self::Custom(name.to_string()),
        }
    }
}

impl fmt::Display for CharacterAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Standard facial expressions in MapleStory.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Expression {
    Default,
    Blink,
    Hit,
    Smile,
    Troubled,
    Cry,
    Angry,
    Bewildered,
    Stunned,
    Dam,
    Glitter,
    Despair,
    Craving,
    QBlue,
    Shine,
    Hum,
    Bowing,
    Hot,
    Pain,
    Custom(String),
}

impl Expression {
    /// Facial expression node name in WZ structure.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Default => "default",
            Self::Blink => "blink",
            Self::Hit => "hit",
            Self::Smile => "smile",
            Self::Troubled => "troubled",
            Self::Cry => "cry",
            Self::Angry => "angry",
            Self::Bewildered => "bewildered",
            Self::Stunned => "stunned",
            Self::Dam => "dam",
            Self::Glitter => "glitter",
            Self::Despair => "despair",
            Self::Craving => "craving",
            Self::QBlue => "qBlue",
            Self::Shine => "shine",
            Self::Hum => "hum",
            Self::Bowing => "bowing",
            Self::Hot => "hot",
            Self::Pain => "pain",
            Self::Custom(s) => s.as_str(),
        }
    }

    /// Parse an expression string name.
    pub fn from_name(name: &str) -> Self {
        match name {
            "default" => Self::Default,
            "blink" => Self::Blink,
            "hit" => Self::Hit,
            "smile" => Self::Smile,
            "troubled" => Self::Troubled,
            "cry" => Self::Cry,
            "angry" => Self::Angry,
            "bewildered" => Self::Bewildered,
            "stunned" => Self::Stunned,
            "dam" => Self::Dam,
            "glitter" => Self::Glitter,
            "despair" => Self::Despair,
            "craving" => Self::Craving,
            "qBlue" => Self::QBlue,
            "shine" => Self::Shine,
            "hum" => Self::Hum,
            "bowing" => Self::Bowing,
            "hot" => Self::Hot,
            "pain" => Self::Pain,
            _ => Self::Custom(name.to_string()),
        }
    }
}

impl fmt::Display for Expression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}
