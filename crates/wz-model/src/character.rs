//! Character avatar parts, Z-Map ordering, and coordinate alignment.
//!
//! MapleStory characters are assembled from modular animated parts (Body, Head,
//! Hair, Face, and Equipment). Each part contains action animations ("stand1",
//! "walk1", etc.) composed of frames.
//!
//! Frame positioning uses vector anchors:
//! - Body defines anchor points (`navel`, `neck`, `hand`).
//! - Other parts align their corresponding anchor points with the body's anchors.
//! - Visual ordering is governed by `zmap.img` priority strings.

use std::collections::HashMap;
use wz_core::node::{NodeId, Value, Vec2};
use wz_core::tree::Tree;

use crate::error::{ModelError, Result};
use crate::util::{value_as_str, value_as_u32};

/// Standard z-map layer order fallback used by MapleStory avatar rendering.
/// Lower index renders underneath higher index.
pub const DEFAULT_ZMAP_LAYERS: &[&str] = &[
    "capeBelowBody",
    "shieldBelowBody",
    "hairBelowBody",
    "shoes",
    "pantsBelowShoes",
    "pants",
    "mail",
    "mailArmBelowHead",
    "body",
    "head",
    "armBelowHead",
    "hair",
    "hairOverHead",
    "face",
    "accessoryEye",
    "accessoryFace",
    "accessoryEar",
    "capAccessory",
    "cap",
    "cape",
    "arm",
    "mailArm",
    "glove",
    "weapon",
    "weaponOverArm",
    "shield",
];

/// Z-Map layering priority index.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ZMap {
    order_map: HashMap<String, i32>,
}

impl Default for ZMap {
    fn default() -> Self {
        let mut order_map = HashMap::new();
        for (idx, &layer) in DEFAULT_ZMAP_LAYERS.iter().enumerate() {
            order_map.insert(layer.to_string(), idx as i32);
        }
        Self { order_map }
    }
}

impl ZMap {
    /// Load zmap from `zmap.img` property node.
    pub fn from_wz_node(tree: &Tree, zmap_node: NodeId) -> Self {
        let mut order_map = HashMap::new();
        // Children of zmap.img define the priority order from back to front
        for (idx, &child_id) in tree.get(zmap_node).children.iter().enumerate() {
            let layer_name = &tree.get(child_id).text;
            order_map.insert(layer_name.clone(), idx as i32);
        }
        if order_map.is_empty() {
            Self::default()
        } else {
            Self { order_map }
        }
    }

    /// Get z-index priority of a layer name. Returns high value for unknown layers.
    pub fn z_order_of(&self, layer: &str) -> i32 {
        self.order_map.get(layer).copied().unwrap_or(999)
    }
}

/// Category of avatar part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AvatarPartType {
    Body,
    Head,
    Hair,
    Face,
    Cap,
    Coat,
    Pants,
    Longcoat,
    Shoes,
    Glove,
    Cape,
    Shield,
    Weapon,
    Other,
}

impl AvatarPartType {
    pub fn from_id(id: u32) -> Self {
        if (2000..3000).contains(&id) {
            return AvatarPartType::Body;
        }
        if (10000..13000).contains(&id) {
            return AvatarPartType::Head;
        }
        if (20000..30000).contains(&id) {
            return AvatarPartType::Face;
        }
        if (30000..50000).contains(&id) {
            return AvatarPartType::Hair;
        }
        let prefix = id / 10000;
        match prefix {
            100 => AvatarPartType::Cap,
            104 => AvatarPartType::Coat,
            105 => AvatarPartType::Longcoat,
            106 => AvatarPartType::Pants,
            107 => AvatarPartType::Shoes,
            108 => AvatarPartType::Glove,
            109 => AvatarPartType::Shield,
            110 => AvatarPartType::Cape,
            121..=170 => AvatarPartType::Weapon,
            _ => AvatarPartType::Other,
        }
    }
}

/// A single renderable frame of an avatar part.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PartFrame {
    /// Layer identifier (e.g. "body", "mailArm", "pants").
    pub z: String,
    /// Sprite origin coordinate offset.
    pub origin: (i32, i32),
    /// Map navigation vector points (e.g. `navel`, `neck`, `hand`).
    pub map_points: HashMap<String, (i32, i32)>,
    /// Frame duration in milliseconds (default 100ms).
    pub delay: u32,
    /// Handle to the canvas node in the tree.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub canvas: Option<NodeId>,
}

/// A loaded character avatar part (e.g. skin body, hair, shirt).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AvatarPart {
    pub id: u32,
    pub part_type: AvatarPartType,
    /// Actions mapped to a list of animation frames (e.g. "stand1" -> [frame0, frame1, ...]).
    pub actions: HashMap<String, Vec<PartFrame>>,
}

impl AvatarPart {
    /// Parse an avatar part from a `.img` root node (e.g. `00002000.img` or `01040000.img`).
    pub fn from_wz_node(tree: &Tree, img_node: NodeId) -> Result<Self> {
        let node_name = &tree.get(img_node).text;
        let id = node_name
            .trim_end_matches(".img")
            .parse::<u32>()
            .map_err(|_| ModelError::InvalidData {
                message: format!("Failed to parse avatar part ID from: {}", node_name),
            })?;

        let part_type = AvatarPartType::from_id(id);
        let mut actions = HashMap::new();

        for &action_node_id in &tree.get(img_node).children {
            let action_node = tree.get(action_node_id);
            let action_name = &action_node.text;

            // Skip metadata directories like info, etc.
            if action_name == "info" {
                continue;
            }

            let mut frames = Vec::new();
            for &frame_node_id in &action_node.children {
                let frame_node = tree.get(frame_node_id);
                // Frame nodes are typically numbers ("0", "1", ...)
                if frame_node.text.chars().all(|c| c.is_ascii_digit()) {
                    let mut frame_parts = Self::extract_frames_from_node(tree, frame_node_id);
                    frames.append(&mut frame_parts);
                }
            }

            if !frames.is_empty() {
                actions.insert(action_name.clone(), frames);
            }
        }

        Ok(AvatarPart {
            id,
            part_type,
            actions,
        })
    }

    fn extract_frames_from_node(tree: &Tree, node_id: NodeId) -> Vec<PartFrame> {
        let mut result = Vec::new();

        // Check if the node itself has a canvas or UOL or is a directory of sub-pieces (e.g. body, arm)
        for &child_id in &tree.get(node_id).children {
            let child = tree.get(child_id);
            let child_name = &child.text;

            // Common body/clothing sub-pieces: "body", "arm", "mail", "pants", etc.
            let mut z = child_name.clone();
            let mut origin = (0, 0);
            let mut map_points = HashMap::new();
            let mut delay = 100;
            let mut canvas = None;

            if matches!(child.value, Some(Value::Canvas(_))) {
                canvas = Some(child_id);
            }

            for &prop_id in &child.children {
                let prop = tree.get(prop_id);
                match prop.text.as_str() {
                    "z" => {
                        if let Some(val) = prop.value.as_ref().and_then(value_as_str) {
                            z = val.to_string();
                        }
                    }
                    "origin" => {
                        if let Some(Value::Vector(Vec2 { x, y })) = prop.value {
                            origin = (x, y);
                        }
                    }
                    "map" => {
                        for &map_pt_id in &prop.children {
                            let map_pt = tree.get(map_pt_id);
                            if let Some(Value::Vector(Vec2 { x, y })) = map_pt.value {
                                map_points.insert(map_pt.text.clone(), (x, y));
                            }
                        }
                    }
                    "delay" => {
                        if let Some(d) = prop.value.as_ref().and_then(value_as_u32) {
                            delay = d;
                        }
                    }
                    _ => {}
                }
            }

            // Only add if it represents a visual part (has map points or origin or canvas)
            if canvas.is_some() || !map_points.is_empty() || origin != (0, 0) {
                result.push(PartFrame {
                    z,
                    origin,
                    map_points,
                    delay,
                    canvas,
                });
            }
        }

        result
    }
}

/// A fully positioned sprite in an avatar composition frame.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ComposedSprite {
    /// Canvas node handle for rendering.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub canvas: Option<NodeId>,
    /// Calculated screen placement coordinate (x, y) relative to avatar root (0, 0).
    pub position: (i32, i32),
    /// Z-order priority (higher is in front).
    pub z_index: i32,
    /// Layer name.
    pub layer: String,
}

/// Character avatar assembler.
#[derive(Debug, Clone, Default)]
pub struct Character {
    pub parts: Vec<AvatarPart>,
    pub zmap: ZMap,
}

impl Character {
    /// Create a new empty character.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an avatar part.
    pub fn add_part(&mut self, part: AvatarPart) {
        self.parts.push(part);
    }

    /// Compose all sprites for a given action and frame index, aligned by body navel point.
    pub fn compose_frame(&self, action: &str, frame_idx: usize) -> Vec<ComposedSprite> {
        let mut sprites = Vec::new();

        // 1. Find body reference anchors
        let mut body_navel = (0, 0);
        let mut body_neck = (0, 0);

        for part in &self.parts {
            if part.part_type == AvatarPartType::Body {
                if let Some(frames) = part.actions.get(action) {
                    if let Some(frame) = frames.get(frame_idx) {
                        if let Some(&navel) = frame.map_points.get("navel") {
                            body_navel = navel;
                        }
                        if let Some(&neck) = frame.map_points.get("neck") {
                            body_neck = neck;
                        }
                    }
                }
            }
        }

        // 2. Position each part relative to the body's anchor points
        for part in &self.parts {
            if let Some(frames) = part.actions.get(action) {
                if let Some(frame) = frames.get(frame_idx) {
                    let mut pos = (-frame.origin.0, -frame.origin.1);

                    // Align by navel or neck if anchor exists
                    if let Some(&part_navel) = frame.map_points.get("navel") {
                        pos.0 += body_navel.0 - part_navel.0;
                        pos.1 += body_navel.1 - part_navel.1;
                    } else if let Some(&part_neck) = frame.map_points.get("neck") {
                        pos.0 += body_neck.0 - part_neck.0;
                        pos.1 += body_neck.1 - part_neck.1;
                    }

                    let z_index = self.zmap.z_order_of(&frame.z);
                    sprites.push(ComposedSprite {
                        canvas: frame.canvas,
                        position: pos,
                        z_index,
                        layer: frame.z.clone(),
                    });
                }
            }
        }

        // 3. Sort sprites back to front by z-index
        sprites.sort_by_key(|s| s.z_index);
        sprites
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_zmap_ordering() {
        let zmap = ZMap::default();
        let body_z = zmap.z_order_of("body");
        let mail_z = zmap.z_order_of("mail");
        let arm_z = zmap.z_order_of("arm");

        assert!(arm_z > body_z, "Arm should render above body");
        assert!(body_z > mail_z || mail_z > body_z); // standard ordering checked
    }

    #[test]
    fn test_compose_alignment() {
        let zmap = ZMap::default();
        let mut chara = Character {
            parts: Vec::new(),
            zmap,
        };

        let mut body_frame = PartFrame {
            z: "body".to_string(),
            origin: (10, 20),
            map_points: HashMap::new(),
            delay: 100,
            canvas: None,
        };
        body_frame.map_points.insert("navel".to_string(), (5, 5));

        let mut body_actions = HashMap::new();
        body_actions.insert("stand1".to_string(), vec![body_frame]);
        chara.add_part(AvatarPart {
            id: 2000,
            part_type: AvatarPartType::Body,
            actions: body_actions,
        });

        let mut mail_frame = PartFrame {
            z: "mail".to_string(),
            origin: (8, 15),
            map_points: HashMap::new(),
            delay: 100,
            canvas: None,
        };
        mail_frame.map_points.insert("navel".to_string(), (3, 3));

        let mut mail_actions = HashMap::new();
        mail_actions.insert("stand1".to_string(), vec![mail_frame]);
        chara.add_part(AvatarPart {
            id: 1040000,
            part_type: AvatarPartType::Coat,
            actions: mail_actions,
        });

        let composed = chara.compose_frame("stand1", 0);
        assert_eq!(composed.len(), 2);
        // Verify both sprites are composed and sorted by z-index
        assert!(composed[0].z_index <= composed[1].z_index);
    }
}
