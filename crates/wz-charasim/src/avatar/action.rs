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


/// Weapon classification based on MapleStory weapon ID ranges and categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum WeaponType {
    BareHand,
    OneHandedSword,
    OneHandedAxe,
    OneHandedBlunt,
    Dagger,
    Katara,
    Cane,
    Wand,
    Staff,
    TwoHandedSword,
    TwoHandedAxe,
    TwoHandedBlunt,
    Spear,
    Polearm,
    Bow,
    Crossbow,
    Claw,
    Knuckle,
    Gun,
    DualBowgun,
    HandCannon,
    SoulShooter,
    Desperado,
    EnergySword,
    Chain,
    GauntletRevolver,
    AncientBow,
    CashWeapon,
    Unknown(u32),
}

impl WeaponType {
    /// Classify weapon ID into `WeaponType`.
    pub fn from_id(id: u32) -> Self {
        if id == 0 {
            return Self::BareHand;
        }
        let prefix = id / 10000;
        match prefix {
            121 | 130 => Self::OneHandedSword,
            122 | 131 => Self::OneHandedAxe,
            123 | 132 => Self::OneHandedBlunt,
            124 | 133 => Self::Dagger,
            126 | 134 => Self::Katara,
            127 | 136 => Self::Cane,
            128 | 137 => Self::Wand,
            129 | 138 => Self::Staff,
            140 => Self::TwoHandedSword,
            141 => Self::TwoHandedAxe,
            142 => Self::TwoHandedBlunt,
            143 => Self::Spear,
            144 => Self::Polearm,
            145 => Self::Bow,
            146 => Self::Crossbow,
            147 => Self::Claw,
            148 => Self::Knuckle,
            149 => Self::Gun,
            152 => Self::DualBowgun,
            153 => Self::HandCannon,
            154 => Self::SoulShooter,
            155 => Self::Desperado,
            156 => Self::EnergySword,
            157 => Self::Chain,
            158 => Self::GauntletRevolver,
            159 => Self::AncientBow,
            170 => Self::CashWeapon,
            _ => Self::Unknown(id),
        }
    }

    /// Returns `true` if this weapon is held with two hands by default.
    pub fn is_two_handed(&self) -> bool {
        matches!(
            self,
            Self::TwoHandedSword
                | Self::TwoHandedAxe
                | Self::TwoHandedBlunt
                | Self::Spear
                | Self::Polearm
                | Self::Crossbow
                | Self::Knuckle
                | Self::HandCannon
                | Self::Desperado
                | Self::GauntletRevolver
        )
    }

    /// User-friendly display name in Korean.
    pub fn name_ko(&self) -> &'static str {
        match self {
            Self::BareHand => "맨손",
            Self::OneHandedSword => "한손검",
            Self::OneHandedAxe => "한손도끼",
            Self::OneHandedBlunt => "한손둔기",
            Self::Dagger => "단검",
            Self::Katara => "블레이드",
            Self::Cane => "케인",
            Self::Wand => "완드",
            Self::Staff => "스태프",
            Self::TwoHandedSword => "두손검",
            Self::TwoHandedAxe => "두손도끼",
            Self::TwoHandedBlunt => "두손둔기",
            Self::Spear => "창",
            Self::Polearm => "폴암",
            Self::Bow => "활",
            Self::Crossbow => "석궁",
            Self::Claw => "아대",
            Self::Knuckle => "너클",
            Self::Gun => "건",
            Self::DualBowgun => "듀얼 보우건",
            Self::HandCannon => "핸드캐논",
            Self::SoulShooter => "소울슈터",
            Self::Desperado => "데스페라도",
            Self::EnergySword => "에너지소드",
            Self::Chain => "체인",
            Self::GauntletRevolver => "건틀렛 리볼버",
            Self::AncientBow => "에인션트 보우",
            Self::CashWeapon => "캐시 무기",
            Self::Unknown(_) => "기타 무기",
        }
    }
}

/// Dynamic weapon-to-action motion mapping engine.
#[derive(Debug, Clone, Copy, Default)]
pub struct WeaponActionMapper;

impl WeaponActionMapper {
    /// Return the standard standing action for the given weapon type.
    pub fn default_stand_action(weapon: WeaponType) -> CharacterAction {
        if weapon.is_two_handed() {
            CharacterAction::Stand2
        } else {
            CharacterAction::Stand1
        }
    }

    /// Return the standard walking action for the given weapon type.
    pub fn default_walk_action(weapon: WeaponType) -> CharacterAction {
        if weapon.is_two_handed() {
            CharacterAction::Walk2
        } else {
            CharacterAction::Walk1
        }
    }

    /// Return all compatible in-game actions for the given weapon type.
    pub fn available_actions(weapon: WeaponType) -> Vec<CharacterAction> {
        let mut actions = vec![
            CharacterAction::Stand1,
            CharacterAction::Stand2,
            CharacterAction::Walk1,
            CharacterAction::Walk2,
            CharacterAction::Prone,
            CharacterAction::Fly,
            CharacterAction::Jump,
            CharacterAction::Sit,
            CharacterAction::Ladder,
            CharacterAction::Rope,
            CharacterAction::Alert,
            CharacterAction::Heal,
        ];

        match weapon {
            WeaponType::OneHandedSword | WeaponType::OneHandedAxe | WeaponType::OneHandedBlunt => {
                actions.extend([
                    CharacterAction::SwingT1,
                    CharacterAction::SwingT2,
                    CharacterAction::SwingT3,
                    CharacterAction::SwingTF,
                    CharacterAction::StabO1,
                    CharacterAction::StabO2,
                    CharacterAction::StabOF,
                ]);
            }
            WeaponType::TwoHandedSword | WeaponType::TwoHandedAxe | WeaponType::TwoHandedBlunt => {
                actions.extend([
                    CharacterAction::SwingP1,
                    CharacterAction::SwingP2,
                    CharacterAction::SwingT1,
                    CharacterAction::SwingT2,
                    CharacterAction::SwingTF,
                ]);
            }
            WeaponType::Dagger | WeaponType::Katara => {
                actions.extend([
                    CharacterAction::SwingO1,
                    CharacterAction::SwingO2,
                    CharacterAction::SwingO3,
                    CharacterAction::SwingOF,
                    CharacterAction::StabO1,
                    CharacterAction::StabO2,
                    CharacterAction::StabOF,
                ]);
            }
            WeaponType::Spear | WeaponType::Polearm => {
                actions.extend([
                    CharacterAction::SwingT1,
                    CharacterAction::SwingT2,
                    CharacterAction::SwingT3,
                    CharacterAction::SwingTF,
                    CharacterAction::SwingP1,
                    CharacterAction::SwingP2,
                    CharacterAction::StabT1,
                    CharacterAction::StabT2,
                    CharacterAction::StabTF,
                ]);
            }
            WeaponType::Bow | WeaponType::DualBowgun | WeaponType::AncientBow => {
                actions.extend([CharacterAction::Shoot1, CharacterAction::SwingT1]);
            }
            WeaponType::Crossbow => {
                actions.extend([CharacterAction::Shoot2, CharacterAction::SwingT1]);
            }
            WeaponType::Claw => {
                actions.extend([CharacterAction::SwingO1, CharacterAction::SwingO2]);
            }
            WeaponType::Knuckle => {
                actions.extend([
                    CharacterAction::SwingO1,
                    CharacterAction::SwingO2,
                    CharacterAction::SwingO3,
                    CharacterAction::SwingOF,
                ]);
            }
            WeaponType::Gun | WeaponType::HandCannon => {
                actions.extend([
                    CharacterAction::Shoot1,
                    CharacterAction::Shoot2,
                    CharacterAction::ShootF,
                ]);
            }
            WeaponType::Wand | WeaponType::Staff => {
                actions.extend([
                    CharacterAction::SwingO1,
                    CharacterAction::SwingO2,
                    CharacterAction::Shoot2,
                ]);
            }
            WeaponType::CashWeapon => {
                actions.extend([
                    CharacterAction::SwingT1,
                    CharacterAction::SwingT2,
                    CharacterAction::SwingT3,
                    CharacterAction::SwingTF,
                    CharacterAction::SwingP1,
                    CharacterAction::SwingP2,
                    CharacterAction::SwingO1,
                    CharacterAction::SwingO2,
                    CharacterAction::SwingO3,
                    CharacterAction::SwingOF,
                    CharacterAction::StabO1,
                    CharacterAction::StabO2,
                    CharacterAction::StabOF,
                    CharacterAction::StabT1,
                    CharacterAction::StabT2,
                    CharacterAction::StabTF,
                    CharacterAction::Shoot1,
                    CharacterAction::Shoot2,
                    CharacterAction::ShootF,
                ]);
            }
            _ => {
                actions.extend([
                    CharacterAction::SwingO1,
                    CharacterAction::SwingO2,
                    CharacterAction::SwingO3,
                    CharacterAction::SwingOF,
                ]);
            }
        }

        actions
    }

    /// Extract explicit `stand` and `walk` motion preferences from a weapon's WZ `info` node.
    pub fn parse_weapon_motion_from_node(
        tree: &wz_core::tree::Tree,
        weapon_img_node: wz_core::node::NodeId,
    ) -> (Option<CharacterAction>, Option<CharacterAction>) {
        let mut stand = None;
        let mut walk = None;

        if let Some(info_id) = tree.child(weapon_img_node, "info") {
            for &child_id in &tree.get(info_id).children {
                let name = tree.get(child_id).text.as_str();
                if name == "stand" {
                    if let Some(val) = tree.get(child_id).value.as_ref() {
                        let num = match val {
                            wz_core::node::Value::Int(n) => *n,
                            wz_core::node::Value::Short(n) => *n as i32,
                            _ => 0,
                        };
                        stand = match num {
                            1 => Some(CharacterAction::Stand1),
                            2 => Some(CharacterAction::Stand2),
                            _ => None,
                        };
                    }
                } else if name == "walk" {
                    if let Some(val) = tree.get(child_id).value.as_ref() {
                        let num = match val {
                            wz_core::node::Value::Int(n) => *n,
                            wz_core::node::Value::Short(n) => *n as i32,
                            _ => 0,
                        };
                        walk = match num {
                            1 => Some(CharacterAction::Walk1),
                            2 => Some(CharacterAction::Walk2),
                            _ => None,
                        };
                    }
                }
            }
        }

        (stand, walk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_weapon_action_mapping() {
        let one_hand_sword = WeaponType::from_id(1302000);
        assert_eq!(one_hand_sword, WeaponType::OneHandedSword);
        assert!(!one_hand_sword.is_two_handed());
        assert_eq!(
            WeaponActionMapper::default_stand_action(one_hand_sword),
            CharacterAction::Stand1
        );
        assert_eq!(
            WeaponActionMapper::default_walk_action(one_hand_sword),
            CharacterAction::Walk1
        );

        let two_hand_sword = WeaponType::from_id(1402000);
        assert_eq!(two_hand_sword, WeaponType::TwoHandedSword);
        assert!(two_hand_sword.is_two_handed());
        assert_eq!(
            WeaponActionMapper::default_stand_action(two_hand_sword),
            CharacterAction::Stand2
        );
        assert_eq!(
            WeaponActionMapper::default_walk_action(two_hand_sword),
            CharacterAction::Walk2
        );

        let actions = WeaponActionMapper::available_actions(two_hand_sword);
        assert!(actions.contains(&CharacterAction::SwingP1));
        assert!(actions.contains(&CharacterAction::Stand2));

        let bow = WeaponType::from_id(1452000);
        let bow_actions = WeaponActionMapper::available_actions(bow);
        assert!(bow_actions.contains(&CharacterAction::Shoot1));
    }
}
