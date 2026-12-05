//! Avatar part extraction and frame representation from WZ trees.

use std::collections::HashMap;
use wz_core::node::{NodeId, Value, Vec2};
use wz_core::tree::Tree;

use crate::error::{CharasimError, Result};

/// Classification of avatar components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AvatarPartKind {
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
    AccessoryEye,
    AccessoryFace,
    AccessoryEar,
    Other,
}

impl AvatarPartKind {
    /// Classify an item or skin ID into its part kind.
    pub fn from_id(id: u32) -> Self {
        if (2000..3000).contains(&id) {
            return Self::Body;
        }
        if (10000..13000).contains(&id) {
            return Self::Head;
        }
        if (20000..30000).contains(&id) {
            return Self::Face;
        }
        if (30000..50000).contains(&id) {
            return Self::Hair;
        }
        let prefix = id / 10000;
        match prefix {
            100 => Self::Cap,
            101 => Self::AccessoryFace,
            102 => Self::AccessoryEye,
            103 => Self::AccessoryEar,
            104 => Self::Coat,
            105 => Self::Longcoat,
            106 => Self::Pants,
            107 => Self::Shoes,
            108 => Self::Glove,
            109 => Self::Shield,
            110 => Self::Cape,
            121..=170 => Self::Weapon,
            _ => Self::Other,
        }
    }
}

/// Character ear variation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EarType {
    #[default]
    Human,
    Elf,
    Lef,
    HighLef,
}

/// A single renderable frame of an avatar part layer.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AvatarFrameData {
    /// Layer priority identifier (e.g. "body", "mailArm", "hairOverHead").
    pub layer: String,
    /// Origin coordinate of the sprite canvas.
    pub origin: (i32, i32),
    /// Map navigation vector points (e.g. `navel`, `neck`, `brow`, `hand`).
    pub map_points: HashMap<String, (i32, i32)>,
    /// Frame duration in milliseconds (default 100ms).
    pub delay: u32,
    /// Width of the frame canvas (0 if not loaded).
    pub width: u32,
    /// Height of the frame canvas (0 if not loaded).
    pub height: u32,
    /// Pre-extracted or blended RGBA8 pixel data (width * height * 4).
    #[cfg_attr(feature = "serde", serde(skip))]
    pub rgba_data: Option<Vec<u8>>,
    /// Handle to canvas node in WZ tree.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub canvas_node: Option<NodeId>,
}

impl Default for AvatarFrameData {
    fn default() -> Self {
        Self {
            layer: "body".to_string(),
            origin: (0, 0),
            map_points: HashMap::new(),
            delay: 100,
            width: 0,
            height: 0,
            rgba_data: None,
            canvas_node: None,
        }
    }
}

/// A parsed avatar part entity with multi-action animation frame sequences.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AvatarPart {
    pub id: u32,
    pub kind: AvatarPartKind,
    /// Visual slot coverage tags (e.g. "CpH1", "Cp").
    pub vslot: Option<String>,
    /// Item slot tag (e.g. "Cp", "Ma").
    pub islot: Option<String>,
    /// Action animation names mapped to list of frame layers (e.g. "stand1" -> frames).
    pub actions: HashMap<String, Vec<AvatarFrameData>>,
}

impl AvatarPart {
    /// Create an empty avatar part.
    pub fn new(id: u32, kind: AvatarPartKind) -> Self {
        Self {
            id,
            kind,
            vslot: None,
            islot: None,
            actions: HashMap::new(),
        }
    }

    /// Parse an avatar part from a WZ `.img` root node (e.g. `00002000.img`, `01040000.img`).
    pub fn from_wz_node(tree: &Tree, img_node: NodeId) -> Result<Self> {
        let node_name = &tree.get(img_node).text;
        let id = node_name
            .trim_end_matches(".img")
            .parse::<u32>()
            .map_err(|_| {
                CharasimError::invalid(format!(
                    "Failed to parse avatar part ID from node: {}",
                    node_name
                ))
            })?;

        let kind = AvatarPartKind::from_id(id);
        let mut vslot = None;
        let mut islot = None;
        let mut actions = HashMap::new();

        // Parse `info` subproperty
        if let Some(info_id) = tree.child(img_node, "info") {
            for &child_id in &tree.get(info_id).children {
                let child = tree.get(child_id);
                match child.text.as_str() {
                    "vslot" => {
                        if let Some(Value::Text(s)) = &child.value {
                            vslot = Some(s.clone());
                        }
                    }
                    "islot" => {
                        if let Some(Value::Text(s)) = &child.value {
                            islot = Some(s.clone());
                        }
                    }
                    _ => {}
                }
            }
        }

        // Parse action directories
        for &action_node_id in &tree.get(img_node).children {
            let action_node = tree.get(action_node_id);
            let action_name = &action_node.text;

            if action_name == "info" {
                continue;
            }

            let mut frames = Vec::new();
            for &frame_node_id in &action_node.children {
                let frame_node = tree.get(frame_node_id);
                if frame_node.text.chars().all(|c| c.is_ascii_digit()) {
                    let mut layers = Self::extract_layers_from_frame(tree, frame_node_id);
                    frames.append(&mut layers);
                }
            }

            if !frames.is_empty() {
                actions.insert(action_name.clone(), frames);
            }
        }

        Ok(Self {
            id,
            kind,
            vslot,
            islot,
            actions,
        })
    }

    /// Extract visual layers from a frame node.
    fn extract_layers_from_frame(tree: &Tree, frame_id: NodeId) -> Vec<AvatarFrameData> {
        let mut layers = Vec::new();

        // Examine children of the numeric frame node (e.g. "body", "arm", "mail", etc.)
        for &layer_node_id in &tree.get(frame_id).children {
            let layer_node = tree.get(layer_node_id);
            let layer_name = &layer_node.text;

            let mut layer_z = layer_name.clone();
            let mut origin = (0, 0);
            let mut map_points = HashMap::new();
            let mut delay = 100;
            let mut width = 0;
            let mut height = 0;
            let mut canvas_node = None;

            if let Some(Value::Canvas(png_info)) = &layer_node.value {
                canvas_node = Some(layer_node_id);
                width = png_info.width as u32;
                height = png_info.height as u32;
            }

            for &prop_id in &layer_node.children {
                let prop = tree.get(prop_id);
                match prop.text.as_str() {
                    "z" => {
                        if let Some(Value::Text(z)) = &prop.value {
                            layer_z = z.clone();
                        }
                    }
                    "origin" => {
                        if let Some(Value::Vector(Vec2 { x, y })) = prop.value {
                            origin = (x, y);
                        }
                    }
                    "map" => {
                        for &map_id in &prop.children {
                            let map_node = tree.get(map_id);
                            if let Some(Value::Vector(Vec2 { x, y })) = map_node.value {
                                map_points.insert(map_node.text.clone(), (x, y));
                            }
                        }
                    }
                    "delay" => {
                        if let Some(d) = prop.value.as_ref().and_then(|v| v.as_i64()) {
                            delay = d as u32;
                        }
                    }
                    _ => {}
                }
            }

            if canvas_node.is_some() || !map_points.is_empty() || origin != (0, 0) {
                layers.push(AvatarFrameData {
                    layer: layer_z,
                    origin,
                    map_points,
                    delay,
                    width,
                    height,
                    rgba_data: None,
                    canvas_node,
                });
            }
        }

        layers
    }
}
