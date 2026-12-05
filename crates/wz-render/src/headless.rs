//! Headless offscreen render target and GPU pixel buffer readback.

use std::path::Path;

use crate::error::{RenderError, Result};

/// An offscreen rendering destination that allows GPU rendering without any desktop window,
/// followed by CPU readback to raw RGBA8 pixels or PNG images.
pub struct OffscreenTarget {
    pub width: u32,
    pub height: u32,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    unpadded_bytes_per_row: u32,
    padded_bytes_per_row: u32,
}

impl OffscreenTarget {
    /// Create a new offscreen render target with dimensions `width x height`.
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(RenderError::InvalidDimensions { width, height });
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wz-render::OffscreenTexture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        // WGPU requires bytes_per_row in texture copy operations to be a multiple of 256
        let unpadded = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded.div_ceil(align) * align;

        Ok(Self {
            width,
            height,
            texture,
            view,
            unpadded_bytes_per_row: unpadded,
            padded_bytes_per_row: padded,
        })
    }

    /// Read back the rendered frame from the GPU texture to CPU memory as raw RGBA8 bytes.
    pub fn readback_pixels(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Vec<u8>> {
        let buffer_size = (self.padded_bytes_per_row * self.height) as u64;
        let output_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wz-render::ReadbackBuffer"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("wz-render::ReadbackEncoder"),
        });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &output_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );

        queue.submit(std::iter::once(encoder.finish()));

        // Map buffer for reading
        let buffer_slice = output_buffer.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        device.poll(wgpu::Maintain::Wait);

        receiver
            .recv()
            .map_err(|e| RenderError::ReadbackFailed(e.to_string()))?
            .map_err(|e| RenderError::ReadbackFailed(e.to_string()))?;

        let padded_data = buffer_slice.get_mapped_range();
        let mut unpadded_pixels = Vec::with_capacity((self.width * self.height * 4) as usize);

        for row in 0..self.height {
            let start = (row * self.padded_bytes_per_row) as usize;
            let end = start + (self.unpadded_bytes_per_row as usize);
            unpadded_pixels.extend_from_slice(&padded_data[start..end]);
        }

        drop(padded_data);
        output_buffer.unmap();

        Ok(unpadded_pixels)
    }

    /// Encode pixel data to PNG format in memory.
    pub fn encode_to_png(width: u32, height: u32, rgba_pixels: &[u8]) -> Result<Vec<u8>> {
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|e| RenderError::PngError(e.to_string()))?;
            writer
                .write_image_data(rgba_pixels)
                .map_err(|e| RenderError::PngError(e.to_string()))?;
        }
        Ok(png_bytes)
    }

    /// Save the readback pixels directly to a PNG file on disk.
    pub fn save_to_png(
        &self,
        path: impl AsRef<Path>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<()> {
        let pixels = self.readback_pixels(device, queue)?;
        let png_bytes = Self::encode_to_png(self.width, self.height, &pixels)?;
        std::fs::write(path, png_bytes)?;
        Ok(())
    }
}
