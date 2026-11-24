//! Dynamic 2D Texture Atlas packer and WGPU texture manager.

use crate::error::{RenderError, Result};

/// A region allocated within the texture atlas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Normalized UV top-left [u_min, v_min].
    pub uv_min: [f32; 2],
    /// Normalized UV bottom-right [u_max, v_max].
    pub uv_max: [f32; 2],
}

/// Dynamic 2D shelf-based texture atlas for packing multiple Canvas sprites into a single GPU texture.
pub struct TextureAtlas {
    size: u32,
    padding: u32,
    current_x: u32,
    current_y: u32,
    row_height: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl TextureAtlas {
    /// Default atlas dimension (2048x2048).
    pub const DEFAULT_SIZE: u32 = 2048;
    /// Default padding between sprites to prevent bilinear texture bleeding.
    pub const DEFAULT_PADDING: u32 = 1;

    /// Create a new texture atlas with the given device and dimension.
    pub fn new(device: &wgpu::Device, size: u32, padding: u32) -> Result<Self> {
        if size == 0 {
            return Err(RenderError::InvalidDimensions {
                width: size,
                height: size,
            });
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wz-render::TextureAtlas"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            size,
            padding,
            current_x: padding,
            current_y: padding,
            row_height: 0,
            texture,
            view,
        })
    }

    /// Allocate a rectangle of size `width x height` in the atlas.
    pub fn allocate(&mut self, width: u32, height: u32) -> Result<AtlasRegion> {
        if width == 0 || height == 0 {
            return Err(RenderError::InvalidDimensions { width, height });
        }

        let needed_w = width + self.padding;
        let needed_h = height + self.padding;

        if needed_w > self.size || needed_h > self.size {
            return Err(RenderError::AtlasFull {
                requested_width: width,
                requested_height: height,
                atlas_size: self.size,
            });
        }

        // Check if we need to wrap to the next shelf/row
        if self.current_x + needed_w > self.size {
            self.current_x = self.padding;
            self.current_y += self.row_height + self.padding;
            self.row_height = 0;
        }

        // Check if we ran out of vertical space
        if self.current_y + needed_h > self.size {
            return Err(RenderError::AtlasFull {
                requested_width: width,
                requested_height: height,
                atlas_size: self.size,
            });
        }

        let alloc_x = self.current_x;
        let alloc_y = self.current_y;

        self.current_x += needed_w;
        if needed_h > self.row_height {
            self.row_height = needed_h;
        }

        let atlas_size_f = self.size as f32;
        let uv_min = [alloc_x as f32 / atlas_size_f, alloc_y as f32 / atlas_size_f];
        let uv_max = [
            (alloc_x + width) as f32 / atlas_size_f,
            (alloc_y + height) as f32 / atlas_size_f,
        ];

        Ok(AtlasRegion {
            x: alloc_x,
            y: alloc_y,
            width,
            height,
            uv_min,
            uv_max,
        })
    }

    /// Upload RGBA8 pixel data into the allocated region of the atlas.
    pub fn upload(
        &self,
        queue: &wgpu::Queue,
        region: &AtlasRegion,
        rgba_pixels: &[u8],
    ) -> Result<()> {
        let expected_bytes = (region.width as usize) * (region.height as usize) * 4;
        if rgba_pixels.len() < expected_bytes {
            return Err(RenderError::TextError(format!(
                "insufficient pixel buffer: expected {} bytes, got {}",
                expected_bytes,
                rgba_pixels.len()
            )));
        }

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: region.x,
                    y: region.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &rgba_pixels[..expected_bytes],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * region.width),
                rows_per_image: Some(region.height),
            },
            wgpu::Extent3d {
                width: region.width,
                height: region.height,
                depth_or_array_layers: 1,
            },
        );

        Ok(())
    }

    /// Convenience helper to allocate and upload RGBA8 pixel data in one step.
    pub fn allocate_and_upload(
        &mut self,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba_pixels: &[u8],
    ) -> Result<AtlasRegion> {
        let region = self.allocate(width, height)?;
        self.upload(queue, &region, rgba_pixels)?;
        Ok(region)
    }

    /// Get the underlying WGPU texture.
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    /// Get the texture view suitable for binding to a shader.
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Dimension of the square atlas in pixels.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Clear / reset the shelf allocation pointer (useful when recreating frames).
    pub fn clear(&mut self) {
        self.current_x = self.padding;
        self.current_y = self.padding;
        self.row_height = 0;
    }
}
