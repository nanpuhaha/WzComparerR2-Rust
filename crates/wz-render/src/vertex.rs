//! 2D Sprite vertex layout and attributes.

/// Vertex representation for batched 2D sprite and quad rendering.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable, PartialEq)]
pub struct SpriteVertex {
    /// 2D screen/world position [x, y].
    pub position: [f32; 2],
    /// Normalized texture coordinates [u, v].
    pub tex_coords: [f32; 2],
    /// Normalized RGBA color tint [r, g, b, a], default is opaque white [1, 1, 1, 1].
    pub color: [f32; 4],
}

impl SpriteVertex {
    /// Create a new sprite vertex.
    pub const fn new(position: [f32; 2], tex_coords: [f32; 2], color: [f32; 4]) -> Self {
        Self {
            position,
            tex_coords,
            color,
        }
    }

    /// Default vertex buffer layout descriptor for WGPU render pipelines.
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SpriteVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                // Location 0: position [x, y]
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                // Location 1: tex_coords [u, v]
                wgpu::VertexAttribute {
                    offset: std::mem::size_of::<[f32; 2]>() as wgpu::BufferAddress,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x2,
                },
                // Location 2: color [r, g, b, a]
                wgpu::VertexAttribute {
                    offset: (std::mem::size_of::<[f32; 2]>() * 2) as wgpu::BufferAddress,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        }
    }
}
