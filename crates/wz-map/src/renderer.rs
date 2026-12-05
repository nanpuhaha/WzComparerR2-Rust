use wz_core::Structure;

use crate::asset_loader::MapAssetLoader;
use crate::error::Result;
use crate::model::{BackType, MapData};

/// Render configuration options for the map simulator.
#[derive(Debug, Clone, PartialEq)]
pub struct MapRenderOptions {
    pub show_background: bool,
    pub show_tiles: bool,
    pub show_objects: bool,
    pub show_footholds: bool,
    pub show_portals: bool,
    pub show_ladders: bool,
    pub show_life: bool,
    pub show_vr_bound: bool,
    /// Center of the camera in world coordinates.
    pub camera_x: i32,
    /// Center of the camera in world coordinates.
    pub camera_y: i32,
    /// Viewport width in pixels.
    pub viewport_width: u32,
    /// Viewport height in pixels.
    pub viewport_height: u32,
    /// Zoom factor (1.0 = 100%, 0.5 = 50%, 2.0 = 200%).
    pub zoom: f32,
}

impl Default for MapRenderOptions {
    fn default() -> Self {
        Self {
            show_background: true,
            show_tiles: true,
            show_objects: true,
            show_footholds: false,
            show_portals: true,
            show_ladders: true,
            show_life: true,
            show_vr_bound: true,
            camera_x: 0,
            camera_y: 0,
            viewport_width: 800,
            viewport_height: 600,
            zoom: 1.0,
        }
    }
}

/// Headless pure-software 2D map compositor and rasterizer.
#[derive(Debug, Clone, Default)]
pub struct MapSoftwareRenderer {
    buffer: Vec<u8>,
    width: u32,
    height: u32,
}

impl MapSoftwareRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// World to screen coordinate transformation.
    pub fn world_to_screen(
        world_x: i32,
        world_y: i32,
        cam_x: i32,
        cam_y: i32,
        vw: u32,
        vh: u32,
        zoom: f32,
    ) -> (i32, i32) {
        let sx = ((world_x - cam_x) as f32 * zoom + (vw as f32 / 2.0)).round() as i32;
        let sy = ((world_y - cam_y) as f32 * zoom + (vh as f32 / 2.0)).round() as i32;
        (sx, sy)
    }

    /// Screen to world coordinate transformation.
    pub fn screen_to_world(
        screen_x: i32,
        screen_y: i32,
        cam_x: i32,
        cam_y: i32,
        vw: u32,
        vh: u32,
        zoom: f32,
    ) -> (i32, i32) {
        if zoom.abs() < 0.0001 {
            return (cam_x, cam_y);
        }
        let wx = (((screen_x as f32 - (vw as f32 / 2.0)) / zoom) + cam_x as f32).round() as i32;
        let wy = (((screen_y as f32 - (vh as f32 / 2.0)) / zoom) + cam_y as f32).round() as i32;
        (wx, wy)
    }

    /// Render the map view into a 32-bit RGBA pixel buffer.
    pub fn render_rgba(
        &mut self,
        map: &MapData,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
    ) -> &[u8] {
        self.width = opts.viewport_width.max(1);
        self.height = opts.viewport_height.max(1);
        let total_pixels = (self.width * self.height) as usize;
        let total_bytes = total_pixels * 4;

        if self.buffer.len() != total_bytes {
            self.buffer.resize(total_bytes, 0);
        }

        // 1. Clear background with dark aesthetic slate color (RGB: 24, 28, 36, Alpha: 255)
        for i in 0..total_pixels {
            let offset = i * 4;
            self.buffer[offset] = 24;
            self.buffer[offset + 1] = 28;
            self.buffer[offset + 2] = 36;
            self.buffer[offset + 3] = 255;
        }

        // 2. Render background layers (front == false)
        if opts.show_background {
            self.render_backgrounds(map, st, loader, opts, false);
        }

        // 3. Render map layers 0..=7 (tiles and objects sorted by z-index)
        for layer in &map.layers {
            self.render_map_layer(layer, st, loader, opts);
        }

        // 4. Render foreground background layers (front == true)
        if opts.show_background {
            self.render_backgrounds(map, st, loader, opts, true);
        }

        // 5. Render Portals
        if opts.show_portals {
            self.render_portals(map, st, loader, opts);
        }

        // 6. Render Ladders and Ropes
        if opts.show_ladders {
            self.render_ladder_ropes(map, opts);
        }

        // 7. Render Life (NPCs and Monsters)
        if opts.show_life {
            self.render_life(map, opts);
        }

        // 8. Render Footholds (Debug overlay)
        if opts.show_footholds {
            self.render_footholds(map, opts);
        }

        // 9. Render Map Boundary (VR)
        if opts.show_vr_bound {
            self.render_vr_bound(map, opts);
        }

        &self.buffer
    }

    /// Render map and encode directly as PNG bytes.
    pub fn render_png(
        &mut self,
        map: &MapData,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
    ) -> Result<Vec<u8>> {
        self.render_rgba(map, st, loader, opts);

        let mut png_data = Vec::new();
        let mut encoder = png::Encoder::new(&mut png_data, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.buffer)?;
        drop(writer);

        Ok(png_data)
    }

    fn render_backgrounds(
        &mut self,
        map: &MapData,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
        front_pass: bool,
    ) {
        for back in &map.backs {
            if back.front != front_pass {
                continue;
            }

            let Some(sprite) = loader.get_back_sprite(st, &back.b_s, back.no, back.ani, 0) else {
                continue;
            };

            let parallax_x = back.x + (opts.camera_x * (back.rx + 100)) / 100;
            let parallax_y = back.y + (opts.camera_y * (back.ry + 100)) / 100;

            let (base_sx, base_sy) = Self::world_to_screen(
                parallax_x - sprite.origin_x,
                parallax_y - sprite.origin_y,
                opts.camera_x,
                opts.camera_y,
                opts.viewport_width,
                opts.viewport_height,
                opts.zoom,
            );

            let sprite_w = (sprite.width as f32 * opts.zoom).round() as i32;
            let sprite_h = (sprite.height as f32 * opts.zoom).round() as i32;

            if sprite_w <= 0 || sprite_h <= 0 {
                continue;
            }

            let repeat_cx = if back.cx > 0 {
                (back.cx as f32 * opts.zoom).round() as i32
            } else {
                sprite_w
            };
            let repeat_cy = if back.cy > 0 {
                (back.cy as f32 * opts.zoom).round() as i32
            } else {
                sprite_h
            };

            let vw = self.width as i32;
            let vh = self.height as i32;

            match back.back_type {
                BackType::Regular => {
                    self.blit_sprite(
                        sprite.rgba.as_slice(),
                        sprite.width,
                        sprite.height,
                        base_sx,
                        base_sy,
                        opts.zoom,
                        back.flip,
                        back.alpha,
                    );
                }
                BackType::HTiled | BackType::HTiledHScroll => {
                    let start_k = ((0 - base_sx) as f32 / repeat_cx as f32).floor() as i32 - 1;
                    let end_k = ((vw - base_sx) as f32 / repeat_cx as f32).ceil() as i32 + 1;
                    for k in start_k..=end_k {
                        let sx = base_sx + k * repeat_cx;
                        self.blit_sprite(
                            sprite.rgba.as_slice(),
                            sprite.width,
                            sprite.height,
                            sx,
                            base_sy,
                            opts.zoom,
                            back.flip,
                            back.alpha,
                        );
                    }
                }
                BackType::VTiled | BackType::VTiledVScroll => {
                    let start_k = ((0 - base_sy) as f32 / repeat_cy as f32).floor() as i32 - 1;
                    let end_k = ((vh - base_sy) as f32 / repeat_cy as f32).ceil() as i32 + 1;
                    for k in start_k..=end_k {
                        let sy = base_sy + k * repeat_cy;
                        self.blit_sprite(
                            sprite.rgba.as_slice(),
                            sprite.width,
                            sprite.height,
                            base_sx,
                            sy,
                            opts.zoom,
                            back.flip,
                            back.alpha,
                        );
                    }
                }
                BackType::HVTiled | BackType::HScroll | BackType::VScroll => {
                    let start_kx = ((0 - base_sx) as f32 / repeat_cx as f32).floor() as i32 - 1;
                    let end_kx = ((vw - base_sx) as f32 / repeat_cx as f32).ceil() as i32 + 1;
                    let start_ky = ((0 - base_sy) as f32 / repeat_cy as f32).floor() as i32 - 1;
                    let end_ky = ((vh - base_sy) as f32 / repeat_cy as f32).ceil() as i32 + 1;

                    for ky in start_ky..=end_ky {
                        for kx in start_kx..=end_kx {
                            let sx = base_sx + kx * repeat_cx;
                            let sy = base_sy + ky * repeat_cy;
                            self.blit_sprite(
                                sprite.rgba.as_slice(),
                                sprite.width,
                                sprite.height,
                                sx,
                                sy,
                                opts.zoom,
                                back.flip,
                                back.alpha,
                            );
                        }
                    }
                }
            }
        }
    }

    fn render_map_layer(
        &mut self,
        layer: &crate::model::MapLayer,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
    ) {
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
                        let (sx, sy) = Self::world_to_screen(
                            tile.x - sprite.origin_x,
                            tile.y - sprite.origin_y,
                            opts.camera_x,
                            opts.camera_y,
                            opts.viewport_width,
                            opts.viewport_height,
                            opts.zoom,
                        );
                        self.blit_sprite(
                            &sprite.rgba,
                            sprite.width,
                            sprite.height,
                            sx,
                            sy,
                            opts.zoom,
                            false,
                            255,
                        );
                    }
                }
                RenderItem::Obj(obj) => {
                    if let Some(sprite) =
                        loader.get_obj_sprite(st, &obj.o_s, &obj.l0, &obj.l1, &obj.l2, 0)
                    {
                        let origin_x = if obj.flip {
                            sprite.width as i32 - sprite.origin_x
                        } else {
                            sprite.origin_x
                        };
                        let (sx, sy) = Self::world_to_screen(
                            obj.x - origin_x,
                            obj.y - sprite.origin_y,
                            opts.camera_x,
                            opts.camera_y,
                            opts.viewport_width,
                            opts.viewport_height,
                            opts.zoom,
                        );
                        self.blit_sprite(
                            &sprite.rgba,
                            sprite.width,
                            sprite.height,
                            sx,
                            sy,
                            opts.zoom,
                            obj.flip,
                            255,
                        );
                    }
                }
            }
        }
    }

    fn render_portals(
        &mut self,
        map: &MapData,
        st: &mut Structure,
        loader: &mut MapAssetLoader,
        opts: &MapRenderOptions,
    ) {
        for portal in &map.portals {
            if let Some(sprite) = loader.get_portal_sprite(st, portal.pt) {
                let (sx, sy) = Self::world_to_screen(
                    portal.x - sprite.origin_x,
                    portal.y - sprite.origin_y,
                    opts.camera_x,
                    opts.camera_y,
                    opts.viewport_width,
                    opts.viewport_height,
                    opts.zoom,
                );
                self.blit_sprite(
                    &sprite.rgba,
                    sprite.width,
                    sprite.height,
                    sx,
                    sy,
                    opts.zoom,
                    false,
                    220,
                );

                // Draw center dot
                let (cx, cy) = Self::world_to_screen(
                    portal.x,
                    portal.y,
                    opts.camera_x,
                    opts.camera_y,
                    opts.viewport_width,
                    opts.viewport_height,
                    opts.zoom,
                );
                self.draw_circle(cx, cy, 3, [255, 255, 255, 255]);
            }
        }
    }

    fn render_ladder_ropes(&mut self, map: &MapData, opts: &MapRenderOptions) {
        for lr in &map.ladder_ropes {
            let (sx, sy1) = Self::world_to_screen(
                lr.x,
                lr.y1,
                opts.camera_x,
                opts.camera_y,
                opts.viewport_width,
                opts.viewport_height,
                opts.zoom,
            );
            let (_, sy2) = Self::world_to_screen(
                lr.x,
                lr.y2,
                opts.camera_x,
                opts.camera_y,
                opts.viewport_width,
                opts.viewport_height,
                opts.zoom,
            );

            let (r, g, b) = if lr.is_rope {
                (100, 200, 255)
            } else {
                (255, 170, 50)
            };

            self.draw_line(sx - 1, sy1, sx - 1, sy2, [r, g, b, 200]);
            self.draw_line(sx, sy1, sx, sy2, [r, g, b, 220]);
            self.draw_line(sx + 1, sy1, sx + 1, sy2, [r, g, b, 200]);

            self.draw_circle(sx, sy1, 4, [r, g, b, 255]);
            self.draw_circle(sx, sy2, 4, [r, g, b, 255]);
        }
    }

    fn render_life(&mut self, map: &MapData, opts: &MapRenderOptions) {
        for life in &map.life {
            let (sx, sy) = Self::world_to_screen(
                life.x,
                life.y,
                opts.camera_x,
                opts.camera_y,
                opts.viewport_width,
                opts.viewport_height,
                opts.zoom,
            );

            let (r, g, b) = match life.life_type {
                crate::model::LifeType::Npc => (255, 215, 0),
                crate::model::LifeType::Monster => (255, 60, 60),
            };

            self.draw_diamond(sx, sy, 6, [r, g, b, 240]);
        }
    }

    fn render_footholds(&mut self, map: &MapData, opts: &MapRenderOptions) {
        for fh in &map.footholds {
            let (sx1, sy1) = Self::world_to_screen(
                fh.x1,
                fh.y1,
                opts.camera_x,
                opts.camera_y,
                opts.viewport_width,
                opts.viewport_height,
                opts.zoom,
            );
            let (sx2, sy2) = Self::world_to_screen(
                fh.x2,
                fh.y2,
                opts.camera_x,
                opts.camera_y,
                opts.viewport_width,
                opts.viewport_height,
                opts.zoom,
            );

            self.draw_line(sx1, sy1, sx2, sy2, [50, 255, 100, 220]);
            self.draw_circle(sx1, sy1, 2, [255, 255, 255, 255]);
            self.draw_circle(sx2, sy2, 2, [255, 255, 255, 255]);
        }
    }

    fn render_vr_bound(&mut self, map: &MapData, opts: &MapRenderOptions) {
        let bounds = map.info.vr_rect.unwrap_or_else(|| map.calculate_bounds());

        let (sx1, sy1) = Self::world_to_screen(
            bounds.left,
            bounds.top,
            opts.camera_x,
            opts.camera_y,
            opts.viewport_width,
            opts.viewport_height,
            opts.zoom,
        );
        let (sx2, sy2) = Self::world_to_screen(
            bounds.right,
            bounds.bottom,
            opts.camera_x,
            opts.camera_y,
            opts.viewport_width,
            opts.viewport_height,
            opts.zoom,
        );

        self.draw_rect_outline(sx1, sy1, sx2, sy2, [255, 215, 0, 180]);
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_sprite(
        &mut self,
        src: &[u8],
        src_w: u32,
        src_h: u32,
        dst_x: i32,
        dst_y: i32,
        zoom: f32,
        flip_x: bool,
        alpha_mult: u8,
    ) {
        if src_w == 0 || src_h == 0 {
            return;
        }

        let dst_w = (src_w as f32 * zoom).round() as i32;
        let dst_h = (src_h as f32 * zoom).round() as i32;

        if dst_w <= 0 || dst_h <= 0 {
            return;
        }

        let min_x = dst_x.max(0);
        let max_x = (dst_x + dst_w).min(self.width as i32);
        let min_y = dst_y.max(0);
        let max_y = (dst_y + dst_h).min(self.height as i32);

        if min_x >= max_x || min_y >= max_y {
            return;
        }

        let inv_zoom = 1.0 / zoom;
        let alpha_factor = alpha_mult as f32 / 255.0;

        for dy in min_y..max_y {
            let sy = (((dy - dst_y) as f32 * inv_zoom) as u32).min(src_h - 1);
            let dst_row_offset = (dy as usize * self.width as usize) * 4;

            for dx in min_x..max_x {
                let sx_raw = (((dx - dst_x) as f32 * inv_zoom) as u32).min(src_w - 1);
                let sx = if flip_x { src_w - 1 - sx_raw } else { sx_raw };

                let src_idx = ((sy * src_w + sx) * 4) as usize;
                let sa = (src[src_idx + 3] as f32 * alpha_factor).round() as u8;
                if sa == 0 {
                    continue;
                }

                let dst_idx = dst_row_offset + (dx as usize * 4);

                if sa == 255 {
                    self.buffer[dst_idx] = src[src_idx];
                    self.buffer[dst_idx + 1] = src[src_idx + 1];
                    self.buffer[dst_idx + 2] = src[src_idx + 2];
                    self.buffer[dst_idx + 3] = 255;
                } else {
                    let a_src = sa as u32;
                    let a_dst = 255 - a_src;
                    self.buffer[dst_idx] = ((src[src_idx] as u32 * a_src
                        + self.buffer[dst_idx] as u32 * a_dst)
                        / 255) as u8;
                    self.buffer[dst_idx + 1] = ((src[src_idx + 1] as u32 * a_src
                        + self.buffer[dst_idx + 1] as u32 * a_dst)
                        / 255) as u8;
                    self.buffer[dst_idx + 2] = ((src[src_idx + 2] as u32 * a_src
                        + self.buffer[dst_idx + 2] as u32 * a_dst)
                        / 255) as u8;
                    self.buffer[dst_idx + 3] = 255;
                }
            }
        }
    }

    pub fn draw_line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, color: [u8; 4]) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;

        loop {
            self.put_pixel(x0, y0, color[0], color[1], color[2], color[3]);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    pub fn draw_rect_outline(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: [u8; 4]) {
        let left = x1.min(x2);
        let right = x1.max(x2);
        let top = y1.min(y2);
        let bottom = y1.max(y2);

        self.draw_line(left, top, right, top, color);
        self.draw_line(right, top, right, bottom, color);
        self.draw_line(right, bottom, left, bottom, color);
        self.draw_line(left, bottom, left, top, color);
    }

    pub fn draw_circle(&mut self, cx: i32, cy: i32, radius: i32, color: [u8; 4]) {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= radius * radius {
                    self.put_pixel(cx + dx, cy + dy, color[0], color[1], color[2], color[3]);
                }
            }
        }
    }

    pub fn draw_diamond(&mut self, cx: i32, cy: i32, size: i32, color: [u8; 4]) {
        for dy in -size..=size {
            let max_dx = size - dy.abs();
            for dx in -max_dx..=max_dx {
                self.put_pixel(cx + dx, cy + dy, color[0], color[1], color[2], color[3]);
            }
        }
    }

    #[inline]
    fn put_pixel(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
        if x < 0 || x >= self.width as i32 || y < 0 || y >= self.height as i32 || a == 0 {
            return;
        }

        let idx = ((y as usize * self.width as usize) + x as usize) * 4;
        if a == 255 {
            self.buffer[idx] = r;
            self.buffer[idx + 1] = g;
            self.buffer[idx + 2] = b;
            self.buffer[idx + 3] = 255;
        } else {
            let sa = a as u32;
            let da = 255 - sa;
            self.buffer[idx] = ((r as u32 * sa + self.buffer[idx] as u32 * da) / 255) as u8;
            self.buffer[idx + 1] = ((g as u32 * sa + self.buffer[idx + 1] as u32 * da) / 255) as u8;
            self.buffer[idx + 2] = ((b as u32 * sa + self.buffer[idx + 2] as u32 * da) / 255) as u8;
            self.buffer[idx + 3] = 255;
        }
    }
}
