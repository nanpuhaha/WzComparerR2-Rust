//! Modular character avatar assembly, Z-Map sorting, and anchor alignment renderer.

use std::collections::HashMap;

use wz_core::node::Vec2;
use wz_model::character::ZMap;

use crate::batch::SpriteBatch;
use crate::origin::Origin;

/// A single renderable part of a character avatar frame (e.g. Body, Head, Hair, Arm, Mail).
#[derive(Debug, Clone, PartialEq)]
pub struct AvatarPart {
    pub name: String,
    /// Z-Map layer name (e.g. "body", "head", "mailArm", "hairOverHead").
    pub layer: String,
    /// Origin coordinate of the sprite canvas.
    pub origin: Origin,
    /// Dimensions of the canvas.
    pub width: u32,
    pub height: u32,
    /// Texture atlas UV coordinates.
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    /// Attachment anchors defined in the WZ frame (e.g. "navel", "neck", "brow", "hand").
    pub anchors: HashMap<String, Vec2>,
    /// Which anchor point this part binds to on its parent/body (default: None for body).
    pub parent_anchor: Option<String>,
}

impl AvatarPart {
    /// Create a new avatar part.
    pub fn new(
        name: impl Into<String>,
        layer: impl Into<String>,
        origin: Origin,
        width: u32,
        height: u32,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
    ) -> Self {
        Self {
            name: name.into(),
            layer: layer.into(),
            origin,
            width,
            height,
            uv_min,
            uv_max,
            anchors: HashMap::new(),
            parent_anchor: None,
        }
    }

    /// Add an attachment anchor to this part.
    pub fn with_anchor(mut self, name: impl Into<String>, pos: Vec2) -> Self {
        self.anchors.insert(name.into(), pos);
        self
    }

    /// Specify the anchor name used to bind this part to the root body.
    pub fn with_parent_anchor(mut self, anchor: impl Into<String>) -> Self {
        self.parent_anchor = Some(anchor.into());
        self
    }
}

/// A resolved part ready to be pushed to the sprite batch at an exact world position.
#[derive(Debug, Clone)]
pub struct ResolvedPart<'a> {
    pub part: &'a AvatarPart,
    pub position: [f32; 2],
    pub z_order: i32,
}

/// Character avatar frame assembler that aligns parts via anchor points and orders them by Z-Map.
pub struct AvatarFrameAssembler<'a> {
    z_map: &'a ZMap,
    body: &'a AvatarPart,
    parts: Vec<&'a AvatarPart>,
}

impl<'a> AvatarFrameAssembler<'a> {
    /// Create an assembler with a reference body and Z-Map.
    pub fn new(z_map: &'a ZMap, body: &'a AvatarPart) -> Self {
        Self {
            z_map,
            body,
            parts: Vec::new(),
        }
    }

    /// Add an equipment or modular body part to the frame.
    pub fn add_part(&mut self, part: &'a AvatarPart) {
        self.parts.push(part);
    }

    /// Compute the resolved world positions and Z-ordered sequence of all avatar parts.
    pub fn resolve(&self, base_pos: [f32; 2], flip_x: bool) -> Vec<ResolvedPart<'a>> {
        let mut resolved = Vec::with_capacity(self.parts.len() + 1);

        // Body is placed at base_pos
        let body_z = self.z_map.z_order_of(&self.body.layer);
        resolved.push(ResolvedPart {
            part: self.body,
            position: base_pos,
            z_order: body_z,
        });

        // Resolve each part using anchor delta:
        // part_pos = base_pos + (body_anchor - part_anchor)
        for &part in &self.parts {
            let z_order = self.z_map.z_order_of(&part.layer);
            let mut offset = [0.0f32, 0.0f32];

            if let Some(ref anchor_name) = part.parent_anchor {
                if let (Some(b_anchor), Some(p_anchor)) = (
                    self.body.anchors.get(anchor_name),
                    part.anchors.get(anchor_name),
                ) {
                    let dx = (b_anchor.x - p_anchor.x) as f32;
                    let dy = (b_anchor.y - p_anchor.y) as f32;
                    offset = if flip_x { [-dx, dy] } else { [dx, dy] };
                }
            }

            let part_pos = [base_pos[0] + offset[0], base_pos[1] + offset[1]];
            resolved.push(ResolvedPart {
                part,
                position: part_pos,
                z_order,
            });
        }

        // Sort by Z-order ascending (lower renders first/underneath)
        resolved.sort_by_key(|r| r.z_order);
        resolved
    }

    /// Render all resolved avatar parts directly into the `SpriteBatch`.
    pub fn draw(&self, base_pos: [f32; 2], flip_x: bool, batch: &mut SpriteBatch) {
        let resolved_parts = self.resolve(base_pos, flip_x);

        for item in resolved_parts {
            batch.draw_wz_canvas(
                item.position,
                item.part.width,
                item.part.height,
                item.part.origin,
                item.part.uv_min,
                item.part.uv_max,
                flip_x,
                false,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    }
}
