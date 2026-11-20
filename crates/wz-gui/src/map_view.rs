use eframe::egui::{
    self, Align, Color32, Layout, RichText, ScrollArea, SelectableLabel, Sense, SidePanel, Slider,
    TextEdit, Ui,
};
use std::sync::{Arc, RwLock};
use wz_core::Structure;
use wz_map::MapSoftwareRenderer;

use crate::audio::AudioPlayer;
use crate::map_state::MapViewerState;

/// UI layout and interaction component for the MapViewer tab.
#[derive(Default)]
pub struct MapViewerUi;

impl MapViewerUi {
    pub fn new() -> Self {
        Self
    }

    /// Render the MapViewer tab interface.
    pub fn render(
        &mut self,
        state: &mut MapViewerState,
        st_lock: &Arc<RwLock<Structure>>,
        audio: &mut AudioPlayer,
        ctx: &egui::Context,
    ) {
        // Auto-refresh catalog if empty and structure is loaded
        if state.catalog.is_empty() {
            state.refresh_catalog(st_lock);
        }

        // Left Panel: Map selector, search, layer toggles, and BGM controls
        SidePanel::left("map_side_panel")
            .resizable(true)
            .default_width(320.0)
            .width_range(240.0..=500.0)
            .show(ctx, |ui| {
                self.render_side_panel(state, st_lock, audio, ctx, ui);
            });

        // Main Central Viewport: Interactive 2D map renderer and overlays
        egui::CentralPanel::default().show(ctx, |ui| {
            self.render_map_viewport(state, st_lock, ctx, ui);
        });
    }

    fn render_side_panel(
        &self,
        state: &mut MapViewerState,
        st_lock: &Arc<RwLock<Structure>>,
        audio: &mut AudioPlayer,
        ctx: &egui::Context,
        ui: &mut Ui,
    ) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.heading("🗺️ Maple Map Browser");
            ui.add_space(4.0);

            // 1. Search box
            ui.horizontal(|ui| {
                ui.label("Search:");
                ui.add(
                    TextEdit::singleline(&mut state.search_query)
                        .hint_text("Map ID, name, or street..."),
                );
            });
            ui.add_space(6.0);

            // 2. Map Catalog List
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Maps Index").strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("🔄 Refresh").clicked() {
                            state.refresh_catalog(st_lock);
                        }
                    });
                });
                ui.separator();

                let filtered: Vec<(String, String, String)> = state
                    .filtered_maps()
                    .into_iter()
                    .map(|m| (m.id.clone(), m.name.clone(), m.street_name.clone()))
                    .collect();

                let mut to_select = None;

                ScrollArea::vertical()
                    .max_height(200.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if filtered.is_empty() {
                            ui.label("No matching maps found.");
                        } else {
                            for (id, name, street) in &filtered {
                                let is_selected =
                                    state.selected_map_id.as_deref() == Some(id.as_str());
                                let label_text = format!("[{id}] {name} ({street})");

                                if ui
                                    .add(SelectableLabel::new(is_selected, label_text))
                                    .clicked()
                                {
                                    to_select = Some(id.clone());
                                }
                            }
                        }
                    });

                if let Some(map_id) = to_select {
                    state.select_map(&map_id, st_lock, audio, ctx);
                }
            });

            ui.add_space(10.0);

            // 3. Current Map Metadata & Info
            if let Some(ref map) = state.current_map {
                ui.group(|ui| {
                    ui.heading(format!("Map: {}", map.map_id));
                    ui.separator();
                    if let Some(ref name) = map.info.map_name {
                        ui.label(format!("Name: {name}"));
                    }
                    if let Some(ref street) = map.info.street_name {
                        ui.label(format!("Street: {street}"));
                    }
                    if !map.info.bgm.is_empty() {
                        ui.label(format!("BGM: {}", map.info.bgm));
                    }
                    if let Some(vr) = map.info.vr_rect {
                        ui.label(format!(
                            "VR Bounds: ({}, {}) -> ({}, {}) [{}x{}]",
                            vr.left,
                            vr.top,
                            vr.right,
                            vr.bottom,
                            vr.width(),
                            vr.height()
                        ));
                    }

                    let tile_count: usize = map.layers.iter().map(|l| l.tiles.len()).sum();
                    let obj_count: usize = map.layers.iter().map(|l| l.objs.len()).sum();

                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("Tiles: {tile_count}"));
                        ui.separator();
                        ui.label(format!("Objs: {obj_count}"));
                        ui.separator();
                        ui.label(format!("Footholds: {}", map.footholds.len()));
                        ui.separator();
                        ui.label(format!("Portals: {}", map.portals.len()));
                        ui.separator();
                        ui.label(format!("Ladders: {}", map.ladder_ropes.len()));
                        ui.separator();
                        ui.label(format!("Life: {}", map.life.len()));
                    });
                });

                ui.add_space(10.0);
            }

            // 4. BGM Audio Player Controls
            ui.group(|ui| {
                ui.heading("🎵 Map BGM Player");
                ui.separator();

                ui.horizontal(|ui| {
                    if audio.is_playing {
                        if ui.button("⏸ Pause").clicked() {
                            audio.pause();
                        }
                    } else {
                        let play_text = if audio.is_paused {
                            "▶ Resume"
                        } else {
                            "▶ Play"
                        };
                        if ui.button(play_text).clicked() {
                            audio.play();
                        }
                    }

                    if ui.button("⏹ Stop").clicked() {
                        audio.stop();
                    }

                    ui.separator();

                    ui.checkbox(&mut state.auto_play_bgm, "Auto Play");
                });

                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label("Volume:");
                    let mut vol = audio.volume;
                    if ui.add(Slider::new(&mut vol, 0.0..=1.0)).changed() {
                        audio.set_volume(vol);
                    }
                });

                ui.label(
                    RichText::new(&audio.status_text)
                        .small()
                        .color(Color32::GRAY),
                );
            });

            ui.add_space(10.0);

            // 5. Layer Visibility Toggles
            ui.group(|ui| {
                ui.heading("👁️ Layer Display");
                ui.separator();

                let mut changed = false;
                changed |= ui
                    .checkbox(&mut state.render_opts.show_background, "🌄 Backgrounds")
                    .changed();
                changed |= ui
                    .checkbox(&mut state.render_opts.show_tiles, "🧱 Layer Tiles")
                    .changed();
                changed |= ui
                    .checkbox(&mut state.render_opts.show_objects, "🏛️ Objects")
                    .changed();
                changed |= ui
                    .checkbox(&mut state.render_opts.show_footholds, "🟩 Foothold Lines")
                    .changed();
                changed |= ui
                    .checkbox(&mut state.render_opts.show_portals, "🌀 Portals")
                    .changed();
                changed |= ui
                    .checkbox(&mut state.render_opts.show_ladders, "🪜 Ladders / Ropes")
                    .changed();
                changed |= ui
                    .checkbox(&mut state.render_opts.show_life, "👾 NPC / Monster Life")
                    .changed();
                changed |= ui
                    .checkbox(&mut state.render_opts.show_vr_bound, "🟨 Map Boundary (VR)")
                    .changed();

                ui.separator();
                changed |= ui
                    .checkbox(&mut state.use_gpu, "⚡ GPU Acceleration (wgpu)")
                    .changed();

                if changed {
                    state.needs_render = true;
                }
            });

            ui.add_space(10.0);
            ui.label(
                RichText::new(&state.status_message)
                    .small()
                    .color(Color32::DARK_GRAY),
            );
        });
    }

    fn render_map_viewport(
        &self,
        state: &mut MapViewerState,
        st_lock: &Arc<RwLock<Structure>>,
        ctx: &egui::Context,
        ui: &mut Ui,
    ) {
        let available_size = ui.available_size();
        let target_w = available_size.x.max(100.0).round() as u32;
        let target_h = available_size.y.max(100.0).round() as u32;

        if state.render_opts.viewport_width != target_w
            || state.render_opts.viewport_height != target_h
        {
            state.render_opts.viewport_width = target_w;
            state.render_opts.viewport_height = target_h;
            state.needs_render = true;
        }

        // Rasterize frame if dirty
        state.update_texture(st_lock, ctx);

        let (rect, response) = ui.allocate_exact_size(available_size, Sense::click_and_drag());

        // Mouse drag panning
        if response.dragged() {
            let delta = response.drag_delta();
            state.handle_pan(delta.x, delta.y);
        }

        // Mouse wheel zooming
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = if scroll > 0.0 { 1.1 } else { 0.9 };
                state.handle_zoom(factor);
            }
        }

        // Draw rendered map viewport image
        if let Some(ref texture) = state.viewport_texture {
            ui.painter().image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgb(24, 28, 36));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No map selected. Choose a map from the left browser.",
                egui::FontId::proportional(16.0),
                Color32::GRAY,
            );
        }

        // Mouse hover world coordinates calculation
        let hover_pos = response.hover_pos();
        let mouse_world = hover_pos.map(|pos| {
            let screen_rel_x = (pos.x - rect.min.x).round() as i32;
            let screen_rel_y = (pos.y - rect.min.y).round() as i32;
            MapSoftwareRenderer::screen_to_world(
                screen_rel_x,
                screen_rel_y,
                state.render_opts.camera_x,
                state.render_opts.camera_y,
                state.render_opts.viewport_width,
                state.render_opts.viewport_height,
                state.render_opts.zoom,
            )
        });

        // Top-Left HUD Info Overlay
        let hud_rect =
            egui::Rect::from_min_size(rect.min + egui::vec2(12.0, 12.0), egui::vec2(280.0, 75.0));
        ui.painter()
            .rect_filled(hud_rect, 4.0, Color32::from_black_alpha(190));
        ui.painter().rect_stroke(
            hud_rect,
            4.0,
            egui::Stroke::new(1.0_f32, Color32::from_white_alpha(60)),
            egui::StrokeKind::Middle,
        );

        let mouse_text = if let Some((wx, wy)) = mouse_world {
            format!("Cursor: ({wx}, {wy})")
        } else {
            "Cursor: outside".to_string()
        };

        let hud_text = format!(
            "Cam: ({}, {}) | Zoom: {:.0}%\n{}\n(Drag: Pan | Scroll: Zoom)",
            state.render_opts.camera_x,
            state.render_opts.camera_y,
            state.render_opts.zoom * 100.0,
            mouse_text,
        );

        ui.painter().text(
            hud_rect.min + egui::vec2(8.0, 8.0),
            egui::Align2::LEFT_TOP,
            hud_text,
            egui::FontId::monospace(12.0),
            Color32::LIGHT_GREEN,
        );

        // Reset View button inside HUD
        let reset_btn_rect = egui::Rect::from_min_size(
            hud_rect.min + egui::vec2(hud_rect.width() - 65.0, 8.0),
            egui::vec2(55.0, 20.0),
        );
        if ui.put(reset_btn_rect, egui::Button::new("Reset")).clicked() {
            state.reset_camera();
        }

        // Top-Right MiniMap Radar Overlay (if available)
        if let Some(ref mm_tex) = state.minimap_texture {
            let mm_size = mm_tex.size_vec2();
            let max_mm_w = 200.0;
            let scale = if mm_size.x > max_mm_w {
                max_mm_w / mm_size.x
            } else {
                1.0
            };
            let display_size = mm_size * scale;

            let mm_rect = egui::Rect::from_min_size(
                egui::pos2(rect.max.x - display_size.x - 16.0, rect.min.y + 16.0),
                display_size,
            );

            ui.painter()
                .rect_filled(mm_rect.expand(2.0), 2.0, Color32::from_black_alpha(200));
            ui.painter().rect_stroke(
                mm_rect.expand(2.0),
                2.0,
                egui::Stroke::new(1.5_f32, Color32::GOLD),
                egui::StrokeKind::Middle,
            );
            ui.painter().image(
                mm_tex.id(),
                mm_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}
