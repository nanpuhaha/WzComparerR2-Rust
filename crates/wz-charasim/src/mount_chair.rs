//! Chair (Install), Mount (TamingMob), and Boss Mob modeling and avatar integration.

use std::collections::HashMap;

use super::avatar::{AssembledFrame, AssembledLayer, AvatarPartKind};

/// An assembled chair frame with back/front layers and avatar sitting anchor.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChairFrame {
    /// Sit anchor coordinate where character's navel/sit anchor aligns.
    pub sit_anchor: (i32, i32),
    /// Layers rendered behind the character avatar (z-order < 0).
    pub back_layers: Vec<AssembledLayer>,
    /// Layers rendered in front of the character avatar (z-order > 0).
    pub front_layers: Vec<AssembledLayer>,
    /// Frame duration in milliseconds.
    pub delay: u32,
}

/// Chair (Install) domain entity supporting sprite layers and Spine 2D skeletons.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChairModel {
    pub id: u32,
    pub name: String,
    pub is_spine: bool,
    pub frames: Vec<ChairFrame>,
    pub spine_skeleton_json: Option<String>,
    pub spine_atlas_text: Option<String>,
}

impl ChairModel {
    pub fn new(id: u32, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            is_spine: false,
            frames: Vec::new(),
            spine_skeleton_json: None,
            spine_atlas_text: None,
        }
    }

    /// Assemble the chair frame with an avatar character frame at the chair's `sit_anchor`.
    pub fn assemble_with_avatar(
        &self,
        frame_idx: usize,
        avatar_frame: &AssembledFrame,
    ) -> AssembledFrame {
        let chair_frame = self
            .frames
            .get(frame_idx)
            .cloned()
            .unwrap_or_else(|| ChairFrame {
                sit_anchor: (0, 0),
                back_layers: Vec::new(),
                front_layers: Vec::new(),
                delay: 100,
            });

        let mut combined_layers = Vec::new();

        // 1. Back chair layers
        for mut layer in chair_frame.back_layers {
            layer.z_index -= 10_000;
            layer.part_kind = AvatarPartKind::Body;
            combined_layers.push(layer);
        }

        // 2. Avatar layers offset by sit anchor
        let (sit_x, sit_y) = chair_frame.sit_anchor;
        for mut layer in avatar_frame.layers.clone() {
            layer.position.0 += sit_x;
            layer.position.1 += sit_y;
            combined_layers.push(layer);
        }

        // 3. Front chair layers
        for mut layer in chair_frame.front_layers {
            layer.z_index += 10_000;
            layer.part_kind = AvatarPartKind::Body;
            combined_layers.push(layer);
        }

        // Sort by z-index
        combined_layers.sort_by_key(|l| l.z_index);

        // Compute overall bounds
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for l in &combined_layers {
            min_x = min_x.min(l.position.0);
            min_y = min_y.min(l.position.1);
            max_x = max_x.max(l.position.0 + l.width as i32);
            max_y = max_y.max(l.position.1 + l.height as i32);
        }

        let bounds = if min_x <= max_x && min_y <= max_y {
            (min_x, min_y, (max_x - min_x) as u32, (max_y - min_y) as u32)
        } else {
            (0, 0, 1, 1)
        };

        AssembledFrame {
            layers: combined_layers,
            bounds,
            delay: chair_frame.delay,
        }
    }
}

/// A single frame of a mount (TamingMob).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MountFrame {
    /// Navel anchor coordinate to align with the character avatar's navel.
    pub navel_anchor: (i32, i32),
    pub back_layers: Vec<AssembledLayer>,
    pub front_layers: Vec<AssembledLayer>,
    pub delay: u32,
}

/// Mount (TamingMob) domain entity with multi-action animations and avatar binding.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MountModel {
    pub id: u32,
    pub name: String,
    pub is_spine: bool,
    pub actions: HashMap<String, Vec<MountFrame>>,
    pub spine_skeleton_json: Option<String>,
    pub spine_atlas_text: Option<String>,
}

impl MountModel {
    pub fn new(id: u32, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            is_spine: false,
            actions: HashMap::new(),
            spine_skeleton_json: None,
            spine_atlas_text: None,
        }
    }

    /// Assemble mount frame with character avatar frame aligned by navel anchor.
    pub fn assemble_with_avatar(
        &self,
        action: &str,
        frame_idx: usize,
        avatar_frame: &AssembledFrame,
    ) -> AssembledFrame {
        let default_frames = Vec::new();
        let action_frames = self.actions.get(action).unwrap_or(&default_frames);
        let mount_frame = action_frames
            .get(frame_idx)
            .cloned()
            .unwrap_or_else(|| MountFrame {
                navel_anchor: (0, 0),
                back_layers: Vec::new(),
                front_layers: Vec::new(),
                delay: 100,
            });

        let mut combined_layers = Vec::new();

        // 1. Mount back layers
        for mut layer in mount_frame.back_layers {
            layer.z_index -= 15_000;
            combined_layers.push(layer);
        }

        // 2. Avatar layers offset by navel anchor
        let (navel_x, navel_y) = mount_frame.navel_anchor;
        for mut layer in avatar_frame.layers.clone() {
            layer.position.0 += navel_x;
            layer.position.1 += navel_y;
            combined_layers.push(layer);
        }

        // 3. Mount front layers
        for mut layer in mount_frame.front_layers {
            layer.z_index += 15_000;
            combined_layers.push(layer);
        }

        combined_layers.sort_by_key(|l| l.z_index);

        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for l in &combined_layers {
            min_x = min_x.min(l.position.0);
            min_y = min_y.min(l.position.1);
            max_x = max_x.max(l.position.0 + l.width as i32);
            max_y = max_y.max(l.position.1 + l.height as i32);
        }

        let bounds = if min_x <= max_x && min_y <= max_y {
            (min_x, min_y, (max_x - min_x) as u32, (max_y - min_y) as u32)
        } else {
            (0, 0, 1, 1)
        };

        AssembledFrame {
            layers: combined_layers,
            bounds,
            delay: mount_frame.delay,
        }
    }
}

/// Boss Monster model supporting standard WZ multi-frame animations or Spine 2D skeletons.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BossMobModel {
    pub id: u32,
    pub name: String,
    pub is_spine: bool,
    pub actions: HashMap<String, Vec<AssembledFrame>>,
    pub spine_skeleton_json: Option<String>,
    pub spine_atlas_text: Option<String>,
}

impl BossMobModel {
    pub fn new(id: u32, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            is_spine: false,
            actions: HashMap::new(),
            spine_skeleton_json: None,
            spine_atlas_text: None,
        }
    }

    /// Retrieve an assembled frame for the specified boss mob action and frame index.
    pub fn get_frame(&self, action: &str, frame_idx: usize) -> Option<&AssembledFrame> {
        let frames = self.actions.get(action)?;
        frames.get(frame_idx)
    }

    /// Available action list (e.g. ["stand", "move", "attack1", "hit1", "die1"]).
    pub fn action_names(&self) -> Vec<String> {
        self.actions.keys().cloned().collect()
    }
}
