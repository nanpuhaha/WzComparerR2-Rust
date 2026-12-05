use wz_core::node::Vec2;
use wz_render::origin::{
    compute_aligned_bounds, generate_quad_vertices, Origin, QuadBounds, QUAD_INDICES,
};

#[test]
fn test_default_origin_alignment() {
    // A 32x32 canvas with origin at (16, 32) (centered horizontally, anchored at bottom)
    // placed at world position (100, 200).
    let bounds = compute_aligned_bounds([100.0, 200.0], 32, 32, Origin::new(16, 32), false, false);

    // Expected: min_x = 100 - 16 = 84, min_y = 200 - 32 = 168
    // max_x = 84 + 32 = 116, max_y = 168 + 32 = 200
    assert_eq!(bounds.min_x, 84.0);
    assert_eq!(bounds.min_y, 168.0);
    assert_eq!(bounds.max_x, 116.0);
    assert_eq!(bounds.max_y, 200.0);
    assert_eq!(bounds.width(), 32.0);
    assert_eq!(bounds.height(), 32.0);
}

#[test]
fn test_flip_x_origin_alignment() {
    // When flipping horizontally, MapleStory mirrors the origin offset across the sprite width:
    // min_x = target_x - (width - origin.x)
    let bounds = compute_aligned_bounds(
        [100.0, 200.0],
        32,
        32,
        Origin::new(10, 32),
        true, // flip_x
        false,
    );

    // width - origin.x = 32 - 10 = 22
    // min_x = 100 - 22 = 78
    assert_eq!(bounds.min_x, 78.0);
    assert_eq!(bounds.max_x, 110.0);
    assert_eq!(bounds.min_y, 168.0);
}

#[test]
fn test_flip_y_origin_alignment() {
    let bounds = compute_aligned_bounds(
        [100.0, 200.0],
        32,
        40,
        Origin::new(16, 10),
        false,
        true, // flip_y
    );

    // height - origin.y = 40 - 10 = 30
    // min_y = 200 - 30 = 170
    assert_eq!(bounds.min_x, 84.0);
    assert_eq!(bounds.min_y, 170.0);
    assert_eq!(bounds.max_y, 210.0);
}

#[test]
fn test_quad_vertices_generation() {
    let bounds = QuadBounds::new(10.0, 20.0, 50.0, 60.0);
    let uv_min = [0.0, 0.0];
    let uv_max = [1.0, 1.0];
    let color = [1.0, 0.5, 0.25, 1.0];

    let verts = generate_quad_vertices(bounds, uv_min, uv_max, false, false, color);

    // Vertex 0: Top-Left
    assert_eq!(verts[0].position, [10.0, 20.0]);
    assert_eq!(verts[0].tex_coords, [0.0, 0.0]);
    assert_eq!(verts[0].color, color);

    // Vertex 1: Top-Right
    assert_eq!(verts[1].position, [50.0, 20.0]);
    assert_eq!(verts[1].tex_coords, [1.0, 0.0]);

    // Vertex 2: Bottom-Right
    assert_eq!(verts[2].position, [50.0, 60.0]);
    assert_eq!(verts[2].tex_coords, [1.0, 1.0]);

    // Vertex 3: Bottom-Left
    assert_eq!(verts[3].position, [10.0, 60.0]);
    assert_eq!(verts[3].tex_coords, [0.0, 1.0]);
}

#[test]
fn test_quad_vertices_flip_uvs() {
    let bounds = QuadBounds::new(0.0, 0.0, 10.0, 10.0);
    let uv_min = [0.1, 0.2];
    let uv_max = [0.8, 0.9];
    let color = [1.0; 4];

    // Horizontal flip swaps u0 and u1
    let verts = generate_quad_vertices(bounds, uv_min, uv_max, true, false, color);
    assert_eq!(verts[0].tex_coords, [0.8, 0.2]); // Top-Left gets u_max
    assert_eq!(verts[1].tex_coords, [0.1, 0.2]); // Top-Right gets u_min
}

#[test]
fn test_origin_from_vec2() {
    let v = Vec2 { x: 123, y: -456 };
    let origin: Origin = v.into();
    assert_eq!(origin.x, 123);
    assert_eq!(origin.y, -456);
}

#[test]
fn test_quad_indices() {
    assert_eq!(QUAD_INDICES, [0, 1, 2, 2, 3, 0]);
}
