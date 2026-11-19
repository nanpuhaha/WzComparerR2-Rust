//! Hierarchical vector anchor alignment system for character parts.
//!
//! In MapleStory, avatar parts are not placed at arbitrary screen locations. Instead,
//! parts bind to hierarchical vector attachment points:
//!
//! 1. `body` defines base anchor points (`navel`, `neck`, `hand`).
//! 2. `head` matches its `neck` anchor with the body's `neck`, and defines a `brow` anchor.
//! 3. Face, hair, and cap accessories align with the calculated `brow` anchor.
//! 4. Shirts, pants, coats, and shoes align with the body's `navel` anchor.
//! 5. Weapons, shields, and gloves align with the body's `hand` or `navel` anchor.
//!
//! Each sprite's on-screen canvas position is offset by its internal `origin` coordinate.

use std::collections::HashMap;

/// A 2D integer coordinate point.
pub type Point2D = (i32, i32);

/// Standard attachment anchors provided by the character's base body frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BodyAnchors {
    /// Belly-button / waist anchor point for shirts, coats, pants, and belts.
    pub navel: Point2D,
    /// Neck joint anchor point for attaching the head.
    pub neck: Point2D,
    /// Hand grip anchor point for attaching gloves, weapons, and shields.
    pub hand: Point2D,
}

/// Attachment anchors provided by the character's head frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HeadAnchors {
    /// Head neck joint matching `BodyAnchors::neck`.
    pub neck: Point2D,
    /// Forehead / eyebrow anchor point for hair, eyes, face, and hats.
    pub brow: Point2D,
}

/// Calculate the root world position of the head frame.
///
/// Head alignment rule:
/// `head_pos = body_pos + (body_neck - head_neck)`
pub fn align_head(body_pos: Point2D, body_neck: Point2D, head_neck: Point2D) -> Point2D {
    (
        body_pos.0 + body_neck.0 - head_neck.0,
        body_pos.1 + body_neck.1 - head_neck.1,
    )
}

/// Calculate the world coordinate of the brow anchor.
///
/// `world_brow = head_pos + head_brow`
pub fn compute_world_brow(head_pos: Point2D, head_brow: Point2D) -> Point2D {
    (head_pos.0 + head_brow.0, head_pos.1 + head_brow.1)
}

/// Calculate the world placement position of a body-dependent part (coat, pants, cape, shoes).
///
/// Uses `navel` anchor matching:
/// `part_pos = body_pos + (body_navel - part_navel)`
pub fn align_body_part(
    body_pos: Point2D,
    body_navel: Point2D,
    part_navel: Option<Point2D>,
) -> Point2D {
    if let Some(navel) = part_navel {
        (
            body_pos.0 + body_navel.0 - navel.0,
            body_pos.1 + body_navel.1 - navel.1,
        )
    } else {
        body_pos
    }
}

/// Calculate the world placement position of a head-dependent part (hair, face, cap, ear, eye).
///
/// Uses `brow` anchor matching with fallback to `neck`:
/// `part_pos = world_brow - part_brow`
pub fn align_head_part(
    world_brow: Point2D,
    head_pos: Point2D,
    body_neck: Point2D,
    part_anchors: &HashMap<String, Point2D>,
) -> Point2D {
    if let Some(&brow) = part_anchors.get("brow") {
        (world_brow.0 - brow.0, world_brow.1 - brow.1)
    } else if let Some(&neck) = part_anchors.get("neck") {
        (
            head_pos.0 + body_neck.0 - neck.0,
            head_pos.1 + body_neck.1 - neck.1,
        )
    } else {
        head_pos
    }
}

/// Calculate the world placement position of a hand-dependent part (weapon, glove, shield).
///
/// Uses `hand` anchor matching with fallback to `navel`:
pub fn align_hand_part(
    body_pos: Point2D,
    body_hand: Point2D,
    body_navel: Point2D,
    part_anchors: &HashMap<String, Point2D>,
) -> Point2D {
    if let Some(&hand) = part_anchors.get("hand") {
        (
            body_pos.0 + body_hand.0 - hand.0,
            body_pos.1 + body_hand.1 - hand.1,
        )
    } else if let Some(&navel) = part_anchors.get("navel") {
        (
            body_pos.0 + body_navel.0 - navel.0,
            body_pos.1 + body_navel.1 - navel.1,
        )
    } else {
        body_pos
    }
}

/// Final on-screen bounding rectangle of a positioned and origin-offset sprite canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RenderBounds {
    /// Top-left X coordinate on canvas.
    pub x: i32,
    /// Top-left Y coordinate on canvas.
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl RenderBounds {
    /// Compute final render bounds from world anchor position, sprite origin, and dimensions.
    ///
    /// `render_x = world_x - origin_x`
    /// `render_y = world_y - origin_y`
    pub fn new(world_pos: Point2D, origin: Point2D, width: u32, height: u32, flip_x: bool) -> Self {
        let x = if flip_x {
            // When flipped horizontally, origin offsets from the right edge
            world_pos.0 - (width as i32 - origin.0)
        } else {
            world_pos.0 - origin.0
        };
        let y = world_pos.1 - origin.1;

        Self {
            x,
            y,
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_head_and_brow_alignment() {
        let body_pos = (100, 100);
        let body_neck = (0, -10);
        let head_neck = (0, 15);
        let head_brow = (0, -5);

        let head_pos = align_head(body_pos, body_neck, head_neck);
        assert_eq!(head_pos, (100, 75)); // 100 + (0 - 0), 100 + (-10 - 15) = 100, 75

        let world_brow = compute_world_brow(head_pos, head_brow);
        assert_eq!(world_brow, (100, 70)); // 75 + (-5) = 70
    }

    #[test]
    fn test_hair_brow_alignment() {
        let world_brow = (100, 70);
        let mut hair_anchors = HashMap::new();
        hair_anchors.insert("brow".to_string(), (2, -8));

        let hair_pos = align_head_part(world_brow, (100, 75), (0, -10), &hair_anchors);
        assert_eq!(hair_pos, (98, 78)); // 100 - 2 = 98, 70 - (-8) = 78
    }

    #[test]
    fn test_render_bounds_calculation() {
        let world_pos = (50, 60);
        let origin = (10, 20);
        let bounds = RenderBounds::new(world_pos, origin, 30, 40, false);

        assert_eq!(bounds.x, 40); // 50 - 10
        assert_eq!(bounds.y, 40); // 60 - 20
        assert_eq!(bounds.width, 30);
        assert_eq!(bounds.height, 40);
    }
}
