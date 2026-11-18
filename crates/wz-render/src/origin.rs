//! MapleStory WZ Canvas origin coordinate alignment and sprite quad calculation.

use crate::vertex::SpriteVertex;
use wz_core::node::Vec2;

/// Origin anchor point of a WZ Canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Origin {
    pub x: i32,
    pub y: i32,
}

impl Origin {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

impl From<Vec2> for Origin {
    fn from(v: Vec2) -> Self {
        Self { x: v.x, y: v.y }
    }
}

/// A 2D axis-aligned bounding box for a rendered quad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadBounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl QuadBounds {
    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    pub fn width(&self) -> f32 {
        self.max_x - self.min_x
    }

    pub fn height(&self) -> f32 {
        self.max_y - self.min_y
    }
}

/// Compute the aligned world bounding box for a WZ Canvas given its target position and origin.
///
/// In MapleStory:
/// - Default alignment: `min_x = target_x - origin.x`, `min_y = target_y - origin.y`
/// - With horizontal flip (`flip_x`): `min_x = target_x - (width - origin.x)`
/// - With vertical flip (`flip_y`): `min_y = target_y - (height - origin.y)`
pub fn compute_aligned_bounds(
    target_pos: [f32; 2],
    width: u32,
    height: u32,
    origin: Origin,
    flip_x: bool,
    flip_y: bool,
) -> QuadBounds {
    let w = width as f32;
    let h = height as f32;
    let ox = origin.x as f32;
    let oy = origin.y as f32;

    let min_x = if flip_x {
        target_pos[0] - (w - ox)
    } else {
        target_pos[0] - ox
    };

    let min_y = if flip_y {
        target_pos[1] - (h - oy)
    } else {
        target_pos[1] - oy
    };

    QuadBounds {
        min_x,
        min_y,
        max_x: min_x + w,
        max_y: min_y + h,
    }
}

/// Generate four vertices for an aligned quad, applying UV mapping and flipping.
pub fn generate_quad_vertices(
    bounds: QuadBounds,
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    flip_x: bool,
    flip_y: bool,
    color: [f32; 4],
) -> [SpriteVertex; 4] {
    let (u0, u1) = if flip_x {
        (uv_max[0], uv_min[0])
    } else {
        (uv_min[0], uv_max[0])
    };

    let (v0, v1) = if flip_y {
        (uv_max[1], uv_min[1])
    } else {
        (uv_min[1], uv_max[1])
    };

    [
        // Top-Left (0)
        SpriteVertex::new([bounds.min_x, bounds.min_y], [u0, v0], color),
        // Top-Right (1)
        SpriteVertex::new([bounds.max_x, bounds.min_y], [u1, v0], color),
        // Bottom-Right (2)
        SpriteVertex::new([bounds.max_x, bounds.max_y], [u1, v1], color),
        // Bottom-Left (3)
        SpriteVertex::new([bounds.min_x, bounds.max_y], [u0, v1], color),
    ]
}

/// Default quad index sequence for two triangles (counter-clockwise or clockwise).
pub const QUAD_INDICES: [u32; 6] = [0, 1, 2, 2, 3, 0];
