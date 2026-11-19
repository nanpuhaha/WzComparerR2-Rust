//! High-performance batched 2D sprite rendering.

use crate::origin::{
    compute_aligned_bounds, generate_quad_vertices, Origin, QuadBounds, QUAD_INDICES,
};
use crate::pipeline::SpritePipeline;
use crate::vertex::SpriteVertex;

/// Accumulates 2D quad geometry for batched rendering with minimal draw calls.
pub struct SpriteBatch {
    vertices: Vec<SpriteVertex>,
    indices: Vec<u32>,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    vertex_capacity: usize,
    index_capacity: usize,
}

impl Default for SpriteBatch {
    fn default() -> Self {
        Self::new()
    }
}

impl SpriteBatch {
    /// Create a new sprite batch with default capacities.
    pub fn new() -> Self {
        Self {
            vertices: Vec::with_capacity(1024),
            indices: Vec::with_capacity(1536),
            vertex_buffer: None,
            index_buffer: None,
            vertex_capacity: 0,
            index_capacity: 0,
        }
    }

    /// Number of accumulated vertices.
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Number of accumulated indices.
    pub fn index_count(&self) -> usize {
        self.indices.len()
    }

    /// Number of quads currently batched.
    pub fn quad_count(&self) -> usize {
        self.vertices.len() / 4
    }

    /// Clear all accumulated geometry while preserving allocations.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    /// Add a 4-vertex quad to the batch.
    pub fn push_quad(&mut self, quad: &[SpriteVertex; 4]) {
        let base_index = self.vertices.len() as u32;
        self.vertices.extend_from_slice(quad);
        for &offset in &QUAD_INDICES {
            self.indices.push(base_index + offset);
        }
    }

    /// Add arbitrary mesh vertices and indices to the batch.
    pub fn push_mesh(&mut self, vertices: &[SpriteVertex], indices: &[u32]) {
        let base_index = self.vertices.len() as u32;
        self.vertices.extend_from_slice(vertices);
        for &idx in indices {
            self.indices.push(base_index + idx);
        }
    }

    /// Draw a simple textured sprite quad with specified bounds and UV coordinates.
    pub fn draw_sprite(
        &mut self,
        bounds: QuadBounds,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        flip_x: bool,
        flip_y: bool,
        color: [f32; 4],
    ) {
        let vertices = generate_quad_vertices(bounds, uv_min, uv_max, flip_x, flip_y, color);
        self.push_quad(&vertices);
    }

    /// Draw a MapleStory WZ Canvas with automatic origin alignment and flipping.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_wz_canvas(
        &mut self,
        target_pos: [f32; 2],
        width: u32,
        height: u32,
        origin: Origin,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        flip_x: bool,
        flip_y: bool,
        color: [f32; 4],
    ) {
        let bounds = compute_aligned_bounds(target_pos, width, height, origin, flip_x, flip_y);
        self.draw_sprite(bounds, uv_min, uv_max, flip_x, flip_y, color);
    }

    /// Upload batched vertex and index data to GPU buffers.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.vertices.is_empty() {
            return;
        }

        // Manage vertex buffer capacity
        if self.vertex_buffer.is_none() || self.vertices.len() > self.vertex_capacity {
            self.vertex_capacity = self.vertices.len().next_power_of_two().max(1024);
            let size = (self.vertex_capacity * std::mem::size_of::<SpriteVertex>()) as u64;
            self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("wz-render::SpriteBatch::VertexBuffer"),
                size,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }

        // Manage index buffer capacity
        if self.index_buffer.is_none() || self.indices.len() > self.index_capacity {
            self.index_capacity = self.indices.len().next_power_of_two().max(1536);
            let size = (self.index_capacity * std::mem::size_of::<u32>()) as u64;
            self.index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("wz-render::SpriteBatch::IndexBuffer"),
                size,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }

        if let Some(ref vb) = self.vertex_buffer {
            queue.write_buffer(vb, 0, bytemuck::cast_slice(&self.vertices));
        }

        if let Some(ref ib) = self.index_buffer {
            queue.write_buffer(ib, 0, bytemuck::cast_slice(&self.indices));
        }
    }

    /// Issue the batched indexed draw call inside an active render pass.
    pub fn render<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        pipeline: &'a SpritePipeline,
        texture_bind_group: &'a wgpu::BindGroup,
    ) {
        if self.indices.is_empty() {
            return;
        }

        let Some(ref vb) = self.vertex_buffer else {
            return;
        };
        let Some(ref ib) = self.index_buffer else {
            return;
        };

        render_pass.set_pipeline(pipeline.render_pipeline());
        render_pass.set_bind_group(0, pipeline.camera_bind_group(), &[]);
        render_pass.set_bind_group(1, texture_bind_group, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..self.indices.len() as u32, 0, 0..1);
    }
}
