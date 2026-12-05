//! High-performance wgpu hardware-accelerated 2D Map simulator and renderer.

use std::collections::HashMap;
use std::sync::Arc;
use wz_core::Structure;
use wz_render::atlas::{AtlasRegion, TextureAtlas};
use wz_render::batch::SpriteBatch;
use wz_render::camera::Camera2D;
use wz_render::headless::OffscreenTarget;
use wz_render::pipeline::{SpritePipeline, WgpuContext};
use wz_render::vertex::SpriteVertex;

use crate::asset_loader::MapAssetLoader;
use crate::error::{MapError, Result};
use crate::model::{BackType, MapData};
use crate::renderer::MapRenderOptions;

/// Hardware-accelerated wgpu 2D Map Renderer.
///
/// Converts CPU software rendering to full GPU hardware acceleration, achieving 60fps+
/// panning and zooming, multi-level parallax scrolling, and headless offscreen rendering.
pub struct MapGpuRenderer {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
    pipeline: SpritePipeline,
    batch: SpriteBatch,
    atlas: TextureAtlas,
    texture_bind_group: wgpu::BindGroup,
    offscreen: Option<OffscreenTarget>,
    sprite_cache: HashMap<String, AtlasRegion>,
    white_pixel_region: AtlasRegion,
    elapsed_time_secs: f32,
}

impl MapGpuRenderer {
    /// Initialize a new GPU map renderer from existing device and queue.
    pub fn new(device: Arc<wgpu::Device>, queue: Arc<wgpu::Queue>) -> Result<Self> {
        let pipeline = SpritePipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8UnormSrgb);
        let mut atlas = TextureAtlas::new(
            &device,
            TextureAtlas::DEFAULT_SIZE,
            TextureAtlas::DEFAULT_PADDING,
        )
        .map_err(MapError::Render)?;

        // Allocate and upload a 2x2 white pixel for drawing solid debug lines (footholds, bounds)
        let white_pixels = [255u8; 16];
        let white_pixel_region = atlas
            .allocate_and_upload(&queue, 2, 2, &white_pixels)
            .map_err(MapError::Render)?;

        let texture_bind_group = pipeline.create_texture_bind_group(&device, atlas.view());

        Ok(Self {
            device,
            queue,
            pipeline,
            batch: SpriteBatch::new(),
            atlas,
            texture_bind_group,
            offscreen: None,
            sprite_cache: HashMap::new(),
            white_pixel_region,
            elapsed_time_secs: 0.0,
        })
    }

    /// Initialize a headless GPU map renderer without a window surface.
    ///
    /// Uses native wgpu hardware adapter or software fallback for CI/CLI tools.
    pub fn new_headless() -> Result<Self> {
        let wgpu_ctx = WgpuContext::new_headless().map_err(MapError::Render)?;
        Self::new(Arc::new(wgpu_ctx.device), Arc::new(wgpu_ctx.queue))
    }

    /// Advance simulation / scroll time.
    pub fn update_time(&mut self, dt_secs: f32) {
        self.elapsed_time_secs += dt_secs;
    }

    /// Set absolute elapsed time.
    pub fn set_time(&mut self, time_secs: f32) {
        self.elapsed_time_secs = time_secs;
    }

    /// Clear all cached atlas sprites and reset geometry batch.
    pub fn clear_cache(&mut self) -> Result<()> {
        self.sprite_cache.clear();
        self.atlas.clear();
        self.white_pixel_region = self
            .atlas
            .allocate_and_upload(&self.queue, 2, 2, &[255u8; 16])
            .map_err(MapError::Render)?;
        self.texture_bind_group = self
            .pipeline
            .create_texture_bind_group(&self.device, self.atlas.view());
        Ok(())
    }

    /// Ensure a sprite is cached in the GPU texture atlas, uploading if needed.
    fn ensure_sprite(
        &mut self,
        cache_key: &str,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<AtlasRegion> {
        if let Some(reg) = self.sprite_cache.get(cache_key) {
            return Ok(*reg);
        }

        // Try allocating in current atlas
        let alloc_res = self
            .atlas
            .allocate_and_upload(&self.queue, width, height, rgba);
        match alloc_res {
            Ok(reg) => {
                self.sprite_cache.insert(cache_key.to_string(), reg);
                Ok(reg)
            }
            Err(wz_render::error::RenderError::AtlasFull { .. }) => {
                // If atlas is full, reset and re-allocate
                self.clear_cache()?;
                let reg = self
                    .atlas
                    .allocate_and_upload(&self.queue, width, height, rgba)
                    .map_err(MapError::Render)?;
                self.sprite_cache.insert(cache_key.to_string(), reg);
                Ok(reg)
            }
            Err(e) => Err(MapError::Render(e)),
        }
    }

    /// Push an axis-aligned textured quad into the GPU batch.
    #[allow(clippy::too_many_arguments)]
    fn push_sprite_quad(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        reg: &AtlasRegion,
        flip_x: bool,
        alpha: f32,
    ) {
        let (u_left, u_right) = if flip_x {
            (reg.uv_max[0], reg.uv_min[0])
        } else {
            (reg.uv_min[0], reg.uv_max[0])
        };
        let v_top = reg.uv_min[1];
        let v_bottom = reg.uv_max[1];

        let col = [1.0, 1.0, 1.0, alpha.clamp(0.0, 1.0)];

        let quad = [
            SpriteVertex {
                position: [x, y],
                tex_coords: [u_left, v_top],
                color: col,
            },
            SpriteVertex {
                position: [x + width, y],
                tex_coords: [u_right, v_top],
                color: col,
            },
            SpriteVertex {
                position: [x + width, y + height],
                tex_coords: [u_right, v_bottom],
                color: col,
            },
            SpriteVertex {
                position: [x, y + height],
                tex_coords: [u_left, v_bottom],
                color: col,
            },
        ];
        self.batch.push_quad(&quad);
    }

    /// Push a colored line segment into the GPU batch (using the 2x2 white pixel).
    fn push_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, thickness: f32, color: [f32; 4]) {
        let dx = x2 - x1;
        let dy = y2 - y1;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.001 {
            return;
        }

        let nx = -dy / len * (thickness / 2.0);
        let ny = dx / len * (thickness / 2.0);

        let uv = self.white_pixel_region.uv_min;

        let quad = [
            SpriteVertex {
                position: [x1 + nx, y1 + ny],
                tex_coords: uv,
                color,
            },
            SpriteVertex {
                position: [x2 + nx, y2 + ny],
                tex_coords: uv,
                color,
            },
            SpriteVertex {
                position: [x2 - nx, y2 - ny],
                tex_coords: uv,
                color,
            },
            SpriteVertex {
                position: [x1 - nx, y1 - ny],
                tex_coords: uv,
                color,
            },
        ];
        self.batch.push_quad(&quad);
    }

    /// Build all map layers, parallax backgrounds, footholds, and objects into the GPU sprite batch.
    pub fn prepare_batch(
        &mut self,
        map: &MapData,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
    ) -> Result<()> {
        self.batch.clear();

        // 1. Render Backgrounds (front == false)
        if opts.show_background {
            self.build_backgrounds(map, st, loader, opts, false)?;
        }

        // 2. Render Layers 0..=7 (tiles and objects sorted by z)
        for layer in &map.layers {
            self.build_map_layer(layer, st, loader, opts)?;
        }

        // 3. Render Foreground Backgrounds (front == true)
        if opts.show_background {
            self.build_backgrounds(map, st, loader, opts, true)?;
        }

        // 4. Render Portals
        if opts.show_portals {
            self.build_portals(map, st, loader, opts)?;
        }

        // 5. Render Ladders and Ropes
        if opts.show_ladders {
            self.build_ladder_ropes(map, opts);
        }

        // 6. Render Life (NPCs and Monsters)
        if opts.show_life {
            self.build_life(map, opts);
        }

        // 7. Render Footholds (Debug overlay)
        if opts.show_footholds {
            self.build_footholds(map, opts);
        }

        // 8. Render VR Boundary (Camera view limit)
        if opts.show_vr_bound {
            self.build_vr_bound(map, opts);
        }

        self.batch.prepare(&self.device, &self.queue);
        Ok(())
    }

    /// Build multi-level parallax backgrounds into the batch.
    fn build_backgrounds(
        &mut self,
        map: &MapData,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
        front_pass: bool,
    ) -> Result<()> {
        let zoom = opts.zoom.max(0.001);
        let half_w = (opts.viewport_width as f32 / 2.0) / zoom;
        let half_h = (opts.viewport_height as f32 / 2.0) / zoom;

        let cam_x = opts.camera_x as f32;
        let cam_y = opts.camera_y as f32;

        let view_left = cam_x - half_w;
        let view_right = cam_x + half_w;
        let view_top = cam_y - half_h;
        let view_bottom = cam_y + half_h;

        for back in &map.backs {
            if back.front != front_pass {
                continue;
            }

            let Some(sprite) = loader.get_back_sprite(st, &back.b_s, back.no, back.ani, 0) else {
                continue;
            };

            let cache_key = format!("back_{}_{}_{}", back.b_s, back.no, back.ani);
            let reg = self.ensure_sprite(&cache_key, &sprite.rgba, sprite.width, sprite.height)?;

            // Parallax scroll position formula:
            // X_back = x + (camera_x * (rx + 100)) / 100
            // When camera moves, background shifts proportionally.
            let mut base_x = back.x as f32 + (cam_x * (back.rx as f32 + 100.0)) / 100.0;
            let mut base_y = back.y as f32 + (cam_y * (back.ry as f32 + 100.0)) / 100.0;

            // Animated auto-scrolling (Types 4, 5, 6, 7)
            match back.back_type {
                BackType::HScroll | BackType::HTiledHScroll => {
                    base_x += self.elapsed_time_secs * (back.rx as f32 * 5.0);
                }
                BackType::VScroll | BackType::VTiledVScroll => {
                    base_y += self.elapsed_time_secs * (back.ry as f32 * 5.0);
                }
                _ => {}
            }

            let spr_x = base_x - sprite.origin_x as f32;
            let spr_y = base_y - sprite.origin_y as f32;
            let spr_w = sprite.width as f32;
            let spr_h = sprite.height as f32;

            let step_x = if back.cx > 0 { back.cx as f32 } else { spr_w };
            let step_y = if back.cy > 0 { back.cy as f32 } else { spr_h };
            let alpha = back.alpha as f32 / 255.0;

            match back.back_type {
                BackType::Regular => {
                    self.push_sprite_quad(spr_x, spr_y, spr_w, spr_h, &reg, back.flip, alpha);
                }
                BackType::HTiled | BackType::HTiledHScroll => {
                    let start_k = ((view_left - spr_x) / step_x).floor() as i32 - 1;
                    let end_k = ((view_right - spr_x) / step_x).ceil() as i32 + 1;
                    for k in start_k..=end_k {
                        let cur_x = spr_x + k as f32 * step_x;
                        self.push_sprite_quad(cur_x, spr_y, spr_w, spr_h, &reg, back.flip, alpha);
                    }
                }
                BackType::VTiled | BackType::VTiledVScroll => {
                    let start_k = ((view_top - spr_y) / step_y).floor() as i32 - 1;
                    let end_k = ((view_bottom - spr_y) / step_y).ceil() as i32 + 1;
                    for k in start_k..=end_k {
                        let cur_y = spr_y + k as f32 * step_y;
                        self.push_sprite_quad(spr_x, cur_y, spr_w, spr_h, &reg, back.flip, alpha);
                    }
                }
                BackType::HVTiled | BackType::HScroll | BackType::VScroll => {
                    let start_kx = ((view_left - spr_x) / step_x).floor() as i32 - 1;
                    let end_kx = ((view_right - spr_x) / step_x).ceil() as i32 + 1;
                    let start_ky = ((view_top - spr_y) / step_y).floor() as i32 - 1;
                    let end_ky = ((view_bottom - spr_y) / step_y).ceil() as i32 + 1;

                    for ky in start_ky..=end_ky {
                        let cur_y = spr_y + ky as f32 * step_y;
                        for kx in start_kx..=end_kx {
                            let cur_x = spr_x + kx as f32 * step_x;
                            self.push_sprite_quad(
                                cur_x, cur_y, spr_w, spr_h, &reg, back.flip, alpha,
                            );
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Build a single map layer (tiles and objects sorted by z) into the GPU batch.
    fn build_map_layer(
        &mut self,
        layer: &crate::model::MapLayer,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
    ) -> Result<()> {
        enum RenderItem<'a> {
            Tile(&'a crate::model::TileItem),
            Obj(&'a crate::model::ObjItem),
        }

        let mut items = Vec::new();
        if opts.show_tiles {
            for tile in &layer.tiles {
                items.push((tile.z, RenderItem::Tile(tile)));
            }
        }
        if opts.show_objects {
            for obj in &layer.objs {
                items.push((obj.z, RenderItem::Obj(obj)));
            }
        }

        items.sort_by_key(|&(z, _)| z);

        for (_, item) in items {
            match item {
                RenderItem::Tile(tile) => {
                    if let Some(sprite) =
                        loader.get_tile_sprite(st, &tile.tile_set, &tile.u, tile.no)
                    {
                        let key = format!("tile_{}_{}_{}", tile.tile_set, tile.u, tile.no);
                        let reg =
                            self.ensure_sprite(&key, &sprite.rgba, sprite.width, sprite.height)?;
                        let px = (tile.x - sprite.origin_x) as f32;
                        let py = (tile.y - sprite.origin_y) as f32;
                        self.push_sprite_quad(
                            px,
                            py,
                            sprite.width as f32,
                            sprite.height as f32,
                            &reg,
                            false,
                            1.0,
                        );
                    }
                }
                RenderItem::Obj(obj) => {
                    if let Some(sprite) =
                        loader.get_obj_sprite(st, &obj.o_s, &obj.l0, &obj.l1, &obj.l2, 0)
                    {
                        let key = format!("obj_{}_{}_{}_{}", obj.o_s, obj.l0, obj.l1, obj.l2);
                        let reg =
                            self.ensure_sprite(&key, &sprite.rgba, sprite.width, sprite.height)?;
                        let origin_x = if obj.flip {
                            sprite.width as i32 - sprite.origin_x
                        } else {
                            sprite.origin_x
                        };
                        let px = (obj.x - origin_x) as f32;
                        let py = (obj.y - sprite.origin_y) as f32;
                        self.push_sprite_quad(
                            px,
                            py,
                            sprite.width as f32,
                            sprite.height as f32,
                            &reg,
                            obj.flip,
                            1.0,
                        );
                    }
                }
            }
        }

        Ok(())
    }

    /// Build portals into the batch.
    fn build_portals(
        &mut self,
        map: &MapData,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        _opts: &MapRenderOptions,
    ) -> Result<()> {
        for portal in &map.portals {
            if let Some(sprite) = loader.get_portal_sprite(st, portal.pt) {
                let key = format!("portal_{:?}", portal.pt);
                let reg = self.ensure_sprite(&key, &sprite.rgba, sprite.width, sprite.height)?;
                let px = (portal.x - sprite.origin_x) as f32;
                let py = (portal.y - sprite.origin_y) as f32;
                self.push_sprite_quad(
                    px,
                    py,
                    sprite.width as f32,
                    sprite.height as f32,
                    &reg,
                    false,
                    0.9,
                );
            }
        }
        Ok(())
    }

    /// Build ladders and ropes as vertical indicator lines into the batch.
    fn build_ladder_ropes(&mut self, map: &MapData, _opts: &MapRenderOptions) {
        for lr in &map.ladder_ropes {
            let color = if lr.is_rope {
                [0.4, 0.8, 0.4, 0.8] // Green for rope
            } else {
                [0.8, 0.5, 0.2, 0.8] // Orange for ladder
            };
            self.push_line(
                lr.x as f32,
                lr.y1 as f32,
                lr.x as f32,
                lr.y2 as f32,
                3.0,
                color,
            );
        }
    }

    /// Build NPC / Monster life indicators into the batch.
    fn build_life(&mut self, map: &MapData, _opts: &MapRenderOptions) {
        for life in &map.life {
            let color = match life.life_type {
                crate::model::LifeType::Npc => [0.2, 0.6, 1.0, 0.8], // Blue for NPC
                crate::model::LifeType::Monster => [1.0, 0.3, 0.3, 0.8], // Red for Monster
            };
            // Draw cross marker at life origin
            let cx = life.x as f32;
            let cy = life.y as f32;
            self.push_line(cx - 8.0, cy, cx + 8.0, cy, 2.0, color);
            self.push_line(cx, cy - 8.0, cx, cy + 8.0, 2.0, color);
        }
    }

    /// Build foothold lines into the batch.
    fn build_footholds(&mut self, map: &MapData, _opts: &MapRenderOptions) {
        let color = [0.2, 1.0, 0.2, 0.9]; // Bright green for footholds
        for fh in &map.footholds {
            self.push_line(
                fh.x1 as f32,
                fh.y1 as f32,
                fh.x2 as f32,
                fh.y2 as f32,
                2.0,
                color,
            );
        }
    }

    /// Build VR bounds rectangle into the batch.
    fn build_vr_bound(&mut self, map: &MapData, _opts: &MapRenderOptions) {
        if let Some(ref vr) = map.info.vr_rect {
            let col = [1.0, 0.2, 0.2, 0.7]; // Red boundary box
            let l = vr.left as f32;
            let r = vr.right as f32;
            let t = vr.top as f32;
            let b = vr.bottom as f32;

            self.push_line(l, t, r, t, 2.0, col);
            self.push_line(r, t, r, b, 2.0, col);
            self.push_line(r, b, l, b, 2.0, col);
            self.push_line(l, b, l, t, 2.0, col);
        }
    }

    /// Render the current batch into a target texture view.
    pub fn render_to_view(&self, target_view: &wgpu::TextureView, opts: &MapRenderOptions) {
        let camera = Camera2D::new(
            [opts.camera_x as f32, opts.camera_y as f32],
            opts.viewport_width as f32,
            opts.viewport_height as f32,
            opts.zoom,
        );
        self.pipeline
            .update_camera(&self.queue, camera.build_projection_matrix());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("wz-map::MapGpuRenderer::CommandEncoder"),
            });

        let srgb_to_linear = |c: f64| -> f64 {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };

        let clear_color = wgpu::Color {
            r: srgb_to_linear(24.0 / 255.0),
            g: srgb_to_linear(28.0 / 255.0),
            b: srgb_to_linear(36.0 / 255.0),
            a: 1.0,
        };

        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("wz-map::MapGpuRenderer::RenderPass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            self.batch
                .render(&mut render_pass, &self.pipeline, &self.texture_bind_group);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
    }

    /// Render the map view into a 32-bit RGBA pixel buffer using headless GPU offscreen rendering.
    pub fn render_rgba(
        &mut self,
        map: &MapData,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
    ) -> Result<Vec<u8>> {
        let width = opts.viewport_width.max(1);
        let height = opts.viewport_height.max(1);

        // Resize or create offscreen target
        let needs_new_target = match self.offscreen {
            Some(ref t) => t.width != width || t.height != height,
            None => true,
        };

        if needs_new_target {
            self.offscreen =
                Some(OffscreenTarget::new(&self.device, width, height).map_err(MapError::Render)?);
        }

        self.prepare_batch(map, st, loader, opts)?;

        let target = self.offscreen.as_ref().ok_or_else(|| {
            MapError::Render(wz_render::RenderError::ReadbackFailed(
                "missing offscreen target".to_string(),
            ))
        })?;
        self.render_to_view(&target.view, opts);

        target
            .readback_pixels(&self.device, &self.queue)
            .map_err(MapError::Render)
    }
}
