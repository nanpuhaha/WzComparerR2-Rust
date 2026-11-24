//! Z-Map based avatar layering, anchor alignment, and assembly engine.

use super::character::CharacterModel;
use super::part::{AvatarPart, AvatarPartKind};
use crate::anchor::{
    align_body_part, align_hand_part, align_head, align_head_part, compute_world_brow, RenderBounds,
};
use crate::zmap::ZMapRegistry;
use wz_core::node::NodeId;

/// A fully positioned, anchored, and Z-ordered sprite layer ready for rendering or compositing.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AssembledLayer {
    /// Z-Map layer name (e.g. "body", "mailArm", "hairOverHead").
    pub layer_name: String,
    /// Calculated Z-index priority (lower renders behind, higher in front).
    pub z_index: i32,
    /// Originating part classification.
    pub part_kind: AvatarPartKind,
    /// Item or skin ID.
    pub part_id: u32,
    /// Top-left canvas rendering position (x, y) on the screen.
    pub position: (i32, i32),
    /// Sprite origin coordinate offset.
    pub origin: (i32, i32),
    /// Canvas width.
    pub width: u32,
    /// Canvas height.
    pub height: u32,
    /// Horizontal mirroring flag.
    pub flip_x: bool,
    /// Frame animation delay in milliseconds.
    pub delay: u32,
    /// WZ canvas node handle, if available.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub canvas_node: Option<NodeId>,
    /// Decoded or mix-dyed RGBA8 pixel buffer (width * height * 4).
    #[cfg_attr(feature = "serde", serde(skip))]
    pub rgba_data: Option<Vec<u8>>,
}

/// An assembled avatar frame containing all back-to-front layers and aggregate bounds.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AssembledFrame {
    /// All sprite layers sorted back-to-front by Z-index.
    pub layers: Vec<AssembledLayer>,
    /// Overall bounding rectangle (min_x, min_y, width, height) relative to avatar origin.
    pub bounds: (i32, i32, u32, u32),
    /// Frame delay in milliseconds.
    pub delay: u32,
}

impl AssembledFrame {
    /// Shifts all layer positions so that `bounds.0` and `bounds.1` become `(0, 0)`.
    /// Useful for cropped offscreen rendering and icon generation.
    pub fn normalize_positions(&mut self) {
        let (min_x, min_y, _, _) = self.bounds;
        for layer in &mut self.layers {
            layer.position.0 -= min_x;
            layer.position.1 -= min_y;
        }
        self.bounds.0 = 0;
        self.bounds.1 = 0;
    }
}

/// Avatar assembler that resolves vector anchors and sorts layers by Z-Map.
#[derive(Debug)]
pub struct AvatarAssembler<'a> {
    zmap: &'a ZMapRegistry,
}

impl<'a> AvatarAssembler<'a> {
    /// Create a new assembler with a reference Z-Map registry.
    pub fn new(zmap: &'a ZMapRegistry) -> Self {
        Self { zmap }
    }

    /// Assemble all parts into an ordered, positioned frame for the specified action and frame index.
    pub fn assemble(
        &self,
        character: &CharacterModel,
        parts: &[&AvatarPart],
        action: &str,
        frame_idx: usize,
    ) -> AssembledFrame {
        let mut assembled_layers = Vec::new();
        let flip_x = character.flip_x;

        // 1. Locate Body part and extract reference anchors
        let mut body_navel = (0, 0);
        let mut body_neck = (0, 0);
        let mut body_hand = (0, 0);

        for &part in parts {
            if part.kind == AvatarPartKind::Body {
                if let Some(frames) = part.actions.get(action) {
                    if let Some(frame) = frames.get(frame_idx).or_else(|| frames.first()) {
                        if let Some(&navel) = frame.map_points.get("navel") {
                            body_navel = navel;
                        }
                        if let Some(&neck) = frame.map_points.get("neck") {
                            body_neck = neck;
                        }
                        if let Some(&hand) = frame.map_points.get("hand") {
                            body_hand = hand;
                        }
                    }
                }
            }
        }

        // 2. Locate Head part and extract head neck/brow anchors
        let mut head_neck = (0, 0);
        let mut head_brow = (0, 0);

        for &part in parts {
            if part.kind == AvatarPartKind::Head {
                if let Some(frames) = part
                    .actions
                    .get(action)
                    .or_else(|| part.actions.get("stand1"))
                {
                    if let Some(frame) = frames.get(frame_idx).or_else(|| frames.first()) {
                        if let Some(&neck) = frame.map_points.get("neck") {
                            head_neck = neck;
                        }
                        if let Some(&brow) = frame.map_points.get("brow") {
                            head_brow = brow;
                        }
                    }
                }
            }
        }

        // Calculate world positions for root anchors
        let body_pos = (0, 0);
        let head_pos = align_head(body_pos, body_neck, head_neck);
        let world_brow = compute_world_brow(head_pos, head_brow);

        // Check if hat covers hair (vslot CpH1 or similar)
        let mut hide_hair_overhead = false;
        for &part in parts {
            if part.kind == AvatarPartKind::Cap {
                if let Some(ref vslot) = part.vslot {
                    if vslot.contains("CpH1") || vslot.contains("Cp") {
                        hide_hair_overhead = true;
                    }
                }
            }
        }

        let mut max_delay = 100u32;

        // 3. Resolve position and Z-index for each part's frame layers
        for &part in parts {
            // Expression lookup for Face part, action lookup for other parts
            let frames_opt = if part.kind == AvatarPartKind::Face {
                let expr_str = character.expression.as_str();
                part.actions
                    .get(expr_str)
                    .or_else(|| part.actions.get("default"))
            } else {
                part.actions
                    .get(action)
                    .or_else(|| part.actions.get("stand1"))
            };

            let Some(frames) = frames_opt else { continue };
            for frame in frames {
                if frame.delay > 0 {
                    max_delay = max_delay.max(frame.delay);
                }

                // Cap masking rule: suppress hairOverHead when wearing full cap
                if hide_hair_overhead && frame.layer == "hairOverHead" {
                    continue;
                }

                // Calculate anchor world position according to part classification
                let anchor_world = match part.kind {
                    AvatarPartKind::Body => body_pos,
                    AvatarPartKind::Head => head_pos,
                    AvatarPartKind::Hair
                    | AvatarPartKind::Face
                    | AvatarPartKind::Cap
                    | AvatarPartKind::AccessoryEye
                    | AvatarPartKind::AccessoryFace
                    | AvatarPartKind::AccessoryEar => {
                        align_head_part(world_brow, head_pos, body_neck, &frame.map_points)
                    }
                    AvatarPartKind::Coat
                    | AvatarPartKind::Pants
                    | AvatarPartKind::Longcoat
                    | AvatarPartKind::Shoes
                    | AvatarPartKind::Cape => {
                        let navel_pt = frame.map_points.get("navel").copied();
                        align_body_part(body_pos, body_navel, navel_pt)
                    }
                    AvatarPartKind::Weapon | AvatarPartKind::Shield | AvatarPartKind::Glove => {
                        align_hand_part(body_pos, body_hand, body_navel, &frame.map_points)
                    }
                    AvatarPartKind::Other => body_pos,
                };

                // Compute render bounds by applying origin offset
                let bounds = RenderBounds::new(
                    anchor_world,
                    frame.origin,
                    frame.width,
                    frame.height,
                    flip_x,
                );
                let z_index = self.zmap.z_index(&frame.layer);

                assembled_layers.push(AssembledLayer {
                    layer_name: frame.layer.clone(),
                    z_index,
                    part_kind: part.kind,
                    part_id: part.id,
                    position: (bounds.x, bounds.y),
                    origin: frame.origin,
                    width: bounds.width,
                    height: bounds.height,
                    flip_x,
                    delay: frame.delay,
                    canvas_node: frame.canvas_node,
                    rgba_data: frame.rgba_data.clone(),
                });
            }
        }

        // 4. Sort layers back to front by Z-index
        assembled_layers.sort_by_key(|l| l.z_index);

        // 5. Compute aggregate bounding box
        let bounds = if assembled_layers.is_empty() {
            (0, 0, 0, 0)
        } else {
            let mut min_x = i32::MAX;
            let mut min_y = i32::MAX;
            let mut max_x = i32::MIN;
            let mut max_y = i32::MIN;

            for layer in &assembled_layers {
                min_x = min_x.min(layer.position.0);
                min_y = min_y.min(layer.position.1);
                max_x = max_x.max(layer.position.0 + layer.width as i32);
                max_y = max_y.max(layer.position.1 + layer.height as i32);
            }

            let width = (max_x - min_x).max(0) as u32;
            let height = (max_y - min_y).max(0) as u32;
            (min_x, min_y, width, height)
        };

        AssembledFrame {
            layers: assembled_layers,
            bounds,
            delay: max_delay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::part::AvatarFrameData;
    use std::collections::HashMap;

    #[test]
    fn test_assemble_body_and_coat() {
        let zmap = ZMapRegistry::default();
        let assembler = AvatarAssembler::new(&zmap);
        let chara = CharacterModel::new();

        let mut body_points = HashMap::new();
        body_points.insert("navel".to_string(), (0, 0));
        body_points.insert("neck".to_string(), (0, -10));

        let body_frame = AvatarFrameData {
            layer: "body".to_string(),
            origin: (15, 20),
            map_points: body_points,
            delay: 100,
            width: 30,
            height: 40,
            rgba_data: None,
            canvas_node: None,
        };
        let mut body_actions = HashMap::new();
        body_actions.insert("stand1".to_string(), vec![body_frame]);
        let body_part = AvatarPart {
            id: 2000,
            kind: AvatarPartKind::Body,
            vslot: None,
            islot: None,
            actions: body_actions,
        };

        let mut coat_points = HashMap::new();
        coat_points.insert("navel".to_string(), (0, 0));
        let coat_frame = AvatarFrameData {
            layer: "mail".to_string(),
            origin: (10, 15),
            map_points: coat_points,
            delay: 100,
            width: 20,
            height: 30,
            rgba_data: None,
            canvas_node: None,
        };
        let mut coat_actions = HashMap::new();
        coat_actions.insert("stand1".to_string(), vec![coat_frame]);
        let coat_part = AvatarPart {
            id: 1040000,
            kind: AvatarPartKind::Coat,
            vslot: None,
            islot: None,
            actions: coat_actions,
        };

        let parts = [&body_part, &coat_part];
        let frame = assembler.assemble(&chara, &parts, "stand1", 0);

        assert_eq!(frame.layers.len(), 2);
        // Mail and body are both resolved and sorted
        assert!(frame.layers[0].z_index <= frame.layers[1].z_index);
    }
}
