//! Avatar character simulator state and equipment manager.

use super::action::{CharacterAction, Expression};
use super::part::{AvatarPart, AvatarPartKind, EarType};
use crate::dye::MixDyeConfig;

/// State of a character avatar in the simulator.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CharacterModel {
    /// Skin body ID (e.g. 2000).
    pub skin_id: u32,
    /// Head ID (e.g. 12000).
    pub head_id: u32,
    /// Base hair ID (e.g. 30000).
    pub hair_id: u32,
    /// Mix dye configuration for hair.
    pub hair_mix: Option<MixDyeConfig>,
    /// Base face / lens ID (e.g. 20000).
    pub face_id: u32,
    /// Mix dye configuration for eyes / lens.
    pub face_mix: Option<MixDyeConfig>,
    /// Ear style.
    pub ear_type: EarType,
    /// Currently equipped gear and accessory parts.
    pub equips: Vec<AvatarPart>,
    /// Active character motion / action.
    pub action: CharacterAction,
    /// Active animation frame index.
    pub frame: usize,
    /// Active facial expression.
    pub expression: Expression,
    /// Horizontal mirroring (facing left/right).
    pub flip_x: bool,
}

impl Default for CharacterModel {
    fn default() -> Self {
        Self::new()
    }
}

impl CharacterModel {
    /// Create a new default character model (standard skin 2000, head 12000, hair 30000, face 20000).
    pub fn new() -> Self {
        Self {
            skin_id: 2000,
            head_id: 12000,
            hair_id: 30000,
            hair_mix: None,
            face_id: 20000,
            face_mix: None,
            ear_type: EarType::Human,
            equips: Vec::new(),
            action: CharacterAction::Stand1,
            frame: 0,
            expression: Expression::Default,
            flip_x: false,
        }
    }

    /// Set skin body ID.
    pub fn with_skin(mut self, skin_id: u32) -> Self {
        self.skin_id = skin_id;
        self
    }

    /// Set head ID.
    pub fn with_head(mut self, head_id: u32) -> Self {
        self.head_id = head_id;
        self
    }

    /// Set hair ID without mix dye.
    pub fn with_hair(mut self, hair_id: u32) -> Self {
        self.hair_id = hair_id;
        self.hair_mix = None;
        self
    }

    /// Set hair with custom mix dye configuration.
    pub fn with_hair_mix(mut self, base_id: u32, mix_id: u32, mix_ratio: f32) -> Self {
        self.hair_id = base_id;
        self.hair_mix = Some(MixDyeConfig::new(base_id, mix_id, mix_ratio));
        self
    }

    /// Set face ID without mix lens.
    pub fn with_face(mut self, face_id: u32) -> Self {
        self.face_id = face_id;
        self.face_mix = None;
        self
    }

    /// Set face with custom mix lens configuration.
    pub fn with_face_mix(mut self, base_id: u32, mix_id: u32, mix_ratio: f32) -> Self {
        self.face_id = base_id;
        self.face_mix = Some(MixDyeConfig::new(base_id, mix_id, mix_ratio));
        self
    }

    /// Set ear type.
    pub fn with_ear(mut self, ear_type: EarType) -> Self {
        self.ear_type = ear_type;
        self
    }

    /// Add or replace an equipment part.
    pub fn equip(&mut self, part: AvatarPart) {
        // Longcoat replaces Coat and Pants
        if part.kind == AvatarPartKind::Longcoat {
            self.equips
                .retain(|p| p.kind != AvatarPartKind::Coat && p.kind != AvatarPartKind::Pants);
        } else if part.kind == AvatarPartKind::Coat || part.kind == AvatarPartKind::Pants {
            self.equips.retain(|p| p.kind != AvatarPartKind::Longcoat);
        }

        // Replace existing part of same slot kind
        self.equips.retain(|p| p.kind != part.kind);
        self.equips.push(part);
    }

    /// Unequip part by kind.
    pub fn unequip(&mut self, kind: AvatarPartKind) {
        self.equips.retain(|p| p.kind != kind);
    }

    /// Get equipped part of a specific kind, if present.
    pub fn get_equip(&self, kind: AvatarPartKind) -> Option<&AvatarPart> {
        self.equips.iter().find(|p| p.kind == kind)
    }

    /// Set animation motion action.
    pub fn set_action(&mut self, action: CharacterAction) {
        self.action = action;
        self.frame = 0;
    }

    /// Set animation frame index.
    pub fn set_frame(&mut self, frame: usize) {
        self.frame = frame;
    }

    /// Set facial expression.
    pub fn set_expression(&mut self, expression: Expression) {
        self.expression = expression;
    }

    /// Toggle horizontal flip.
    pub fn set_flip_x(&mut self, flip_x: bool) {
        self.flip_x = flip_x;
    }
}
