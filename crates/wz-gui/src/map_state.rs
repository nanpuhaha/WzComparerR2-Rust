use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::sync::{Arc, RwLock};
use wz_core::Structure;
use wz_map::{
    load_bgm_audio, parse_map, MapAssetLoader, MapCatalog, MapData, MapGpuRenderer,
    MapRenderOptions, MapSoftwareRenderer, MapSummary,
};

use crate::audio::AudioPlayer;

/// State container for the MapViewer desktop tab.
pub struct MapViewerState {
    /// Indexed map catalog from current WZ archives.
    pub catalog: MapCatalog,
    /// Currently selected map ID (e.g. "100000000").
    pub selected_map_id: Option<String>,
    /// Currently parsed map domain data.
    pub current_map: Option<MapData>,
    /// Search query for map filtering.
    pub search_query: String,
    /// Active render options for the map simulator.
    pub render_opts: MapRenderOptions,
    /// Hardware-accelerated wgpu map renderer.
    pub gpu_renderer: Option<MapGpuRenderer>,
    /// Whether to use GPU hardware acceleration (defaults to true).
    pub use_gpu: bool,
    /// Software map compositor and rasterizer (fallback).
    pub renderer: MapSoftwareRenderer,
    /// Texture asset cache loader.
    pub asset_loader: MapAssetLoader,
    /// Cached rendered map viewport texture for egui display.
    pub viewport_texture: Option<TextureHandle>,
    /// Cached minimap radar texture.
    pub minimap_texture: Option<TextureHandle>,
    /// Whether the frame needs to be re-rasterized.
    pub needs_render: bool,
    /// Whether to auto-play BGM on map change.
    pub auto_play_bgm: bool,
    /// Status message or loading info.
    pub status_message: String,
}

impl Default for MapViewerState {
    fn default() -> Self {
        Self {
            catalog: MapCatalog::new(),
            selected_map_id: None,
            current_map: None,
            search_query: String::new(),
            render_opts: MapRenderOptions::default(),
            gpu_renderer: None,
            use_gpu: true,
            renderer: MapSoftwareRenderer::new(),
            asset_loader: MapAssetLoader::new(),
            viewport_texture: None,
            minimap_texture: None,
            needs_render: true,
            auto_play_bgm: true,
            status_message: "Ready".to_string(),
        }
    }
}

impl MapViewerState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Refresh and rebuild map catalog from the loaded WZ structure.
    pub fn refresh_catalog(&mut self, st_lock: &Arc<RwLock<Structure>>) {
        if let Ok(st) = st_lock.read() {
            self.catalog = MapCatalog::from_structure(&st);
            self.status_message = format!("Indexed {} maps", self.catalog.len());
        }
    }

    /// Select and load a map by ID, updating camera and triggering BGM playback.
    pub fn select_map(
        &mut self,
        map_id: &str,
        st_lock: &Arc<RwLock<Structure>>,
        audio: &mut AudioPlayer,
        ctx: &Context,
    ) {
        let Some(summary) = self.catalog.get(map_id).cloned() else {
            return;
        };

        if let Ok(mut st) = st_lock.write() {
            match parse_map(&mut st, summary.img_node, map_id) {
                Ok(map_data) => {
                    // Update minimap texture if present
                    if let Some(ref mm) = map_data.mini_map {
                        if let Some(ref rgba) = mm.canvas_rgba8 {
                            let color_img = ColorImage::from_rgba_unmultiplied(
                                [mm.width as usize, mm.height as usize],
                                rgba,
                            );
                            self.minimap_texture = Some(ctx.load_texture(
                                format!("minimap_{map_id}"),
                                color_img,
                                TextureOptions::LINEAR,
                            ));
                        } else {
                            self.minimap_texture = None;
                        }
                    } else {
                        self.minimap_texture = None;
                    }

                    // Reset camera to center of map bounding box
                    let bounds = map_data.calculate_bounds();
                    self.render_opts.camera_x = (bounds.left + bounds.right) / 2;
                    self.render_opts.camera_y = (bounds.top + bounds.bottom) / 2;
                    self.render_opts.zoom = 1.0;

                    // Handle BGM auto-playback with seamless looping
                    if self.auto_play_bgm && !map_data.info.bgm.is_empty() {
                        match load_bgm_audio(&st, &map_data.info.bgm) {
                            Ok((audio_bytes, ext)) => {
                                let _ = audio.play_bgm_seamless(
                                    &map_data.info.bgm,
                                    audio_bytes,
                                    ext,
                                );
                            }
                            Err(e) => {
                                audio.status_text = format!("BGM load failed: {e}");
                            }
                        }
                    }

                    self.selected_map_id = Some(map_id.to_string());
                    self.status_message = format!("Loaded Map {} ({})", map_id, summary.name);
                    self.current_map = Some(map_data);
                    self.needs_render = true;
                }
                Err(e) => {
                    self.status_message = format!("Failed to parse map {map_id}: {e}");
                }
            }
        }
    }

    /// Re-render the current map to the viewport texture if dirty.
    pub fn update_texture(&mut self, st_lock: &Arc<RwLock<Structure>>, ctx: &Context) {
        if !self.needs_render {
            return;
        }

        let Some(ref map) = self.current_map else {
            return;
        };

        if let Ok(mut st) = st_lock.write() {
            let color_img = if self.use_gpu {
                if self.gpu_renderer.is_none() {
                    self.gpu_renderer = MapGpuRenderer::new_headless().ok();
                }

                if let Some(ref mut gpu) = self.gpu_renderer {
                    match gpu.render_rgba(map, &mut st, &mut self.asset_loader, &self.render_opts) {
                        Ok(rgba) => ColorImage::from_rgba_unmultiplied(
                            [
                                self.render_opts.viewport_width as usize,
                                self.render_opts.viewport_height as usize,
                            ],
                            &rgba,
                        ),
                        Err(_) => {
                            let rgba = self.renderer.render_rgba(
                                map,
                                &mut st,
                                &mut self.asset_loader,
                                &self.render_opts,
                            );
                            ColorImage::from_rgba_unmultiplied(
                                [
                                    self.render_opts.viewport_width as usize,
                                    self.render_opts.viewport_height as usize,
                                ],
                                rgba,
                            )
                        }
                    }
                } else {
                    let rgba = self.renderer.render_rgba(
                        map,
                        &mut st,
                        &mut self.asset_loader,
                        &self.render_opts,
                    );
                    ColorImage::from_rgba_unmultiplied(
                        [
                            self.render_opts.viewport_width as usize,
                            self.render_opts.viewport_height as usize,
                        ],
                        rgba,
                    )
                }
            } else {
                let rgba = self.renderer.render_rgba(
                    map,
                    &mut st,
                    &mut self.asset_loader,
                    &self.render_opts,
                );
                ColorImage::from_rgba_unmultiplied(
                    [
                        self.render_opts.viewport_width as usize,
                        self.render_opts.viewport_height as usize,
                    ],
                    rgba,
                )
            };

            self.viewport_texture =
                Some(ctx.load_texture("map_viewport_texture", color_img, TextureOptions::LINEAR));
            self.needs_render = false;
        }
    }

    /// Handle drag panning and zoom in 2D map viewport.
    pub fn handle_pan(&mut self, delta_x: f32, delta_y: f32) {
        if self.render_opts.zoom > 0.001 {
            let world_dx = (delta_x / self.render_opts.zoom).round() as i32;
            let world_dy = (delta_y / self.render_opts.zoom).round() as i32;
            self.render_opts.camera_x -= world_dx;
            self.render_opts.camera_y -= world_dy;
            self.needs_render = true;
        }
    }

    pub fn handle_zoom(&mut self, factor: f32) {
        let new_zoom = (self.render_opts.zoom * factor).clamp(0.1, 4.0);
        if (new_zoom - self.render_opts.zoom).abs() > 0.001 {
            self.render_opts.zoom = new_zoom;
            self.needs_render = true;
        }
    }

    /// Reset camera to origin or map center.
    pub fn reset_camera(&mut self) {
        if let Some(ref map) = self.current_map {
            let bounds = map.calculate_bounds();
            self.render_opts.camera_x = (bounds.left + bounds.right) / 2;
            self.render_opts.camera_y = (bounds.top + bounds.bottom) / 2;
        } else {
            self.render_opts.camera_x = 0;
            self.render_opts.camera_y = 0;
        }
        self.render_opts.zoom = 1.0;
        self.needs_render = true;
    }

    /// Get list of maps matching current search filter.
    pub fn filtered_maps(&self) -> Vec<&MapSummary> {
        self.catalog.search(&self.search_query)
    }
}
