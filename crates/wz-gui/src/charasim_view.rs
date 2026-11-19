//! Presentation UI for the CharaSim avatar simulator and tooltip inspector tab.

use eframe::egui::{
    self, Align, Color32, ColorImage, ComboBox, Layout, RichText, ScrollArea, SelectableLabel,
    Slider, TextureHandle, TextureOptions, Ui,
};
use wz_charasim::{AvatarPartKind, Expression, TooltipFormatter};

use crate::charasim_state::{AvatarPreset, CharasimState};

/// Canonical hair colors for mix dye blending.
const DYE_COLORS: &[&str] = &[
    "black", "red", "orange", "yellow", "green", "blue", "purple", "brown",
];

/// Presentation wrapper that manages egui texture handles for the composited avatar frame.
#[derive(Default)]
pub struct CharasimUi {
    texture: Option<TextureHandle>,
    last_frame_hash: u64,
}

impl CharasimUi {
    pub fn new() -> Self {
        Self::default()
    }

    /// Renders the complete CharaSim avatar simulator tab.
    pub fn render(&mut self, state: &mut CharasimState, ctx: &egui::Context, ui: &mut Ui) {
        // Step animation if playing
        let delta = ui.input(|i| i.stable_dt);
        state.step_animation(delta);

        // Top preset & action quick bar
        render_top_quickbar(state, ui);

        ui.separator();

        // 3-column layout:
        // Left (320px) = Character Configuration & Parts
        // Center (Flex) = Avatar Canvas Viewport
        // Right (320px) = C# Parity Tooltip Card
        ui.horizontal(|ui| {
            // Left Column
            ui.allocate_ui_with_layout(
                egui::Vec2::new(320.0, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    render_left_config_panel(state, ui);
                },
            );

            ui.separator();

            // Right Column first to allocate fixed width, then center takes remainder
            let right_width = 320.0;
            let center_width = (ui.available_width() - right_width - 12.0).max(280.0);

            // Center Column: Avatar 2D Viewport
            ui.allocate_ui_with_layout(
                egui::Vec2::new(center_width, ui.available_height()),
                Layout::top_down(Align::Center),
                |ui| {
                    self.render_avatar_viewport(state, ctx, ui);
                },
            );

            ui.separator();

            // Right Column: Tooltip Card
            ui.allocate_ui_with_layout(
                egui::Vec2::new(ui.available_width(), ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    render_right_tooltip_panel(state, ui);
                },
            );
        });
    }

    /// Renders the central 2D viewport displaying the composited avatar frame.
    fn render_avatar_viewport(
        &mut self,
        state: &mut CharasimState,
        ctx: &egui::Context,
        ui: &mut Ui,
    ) {
        ui.add_space(4.0);

        // Viewport toolbar
        ui.horizontal(|ui| {
            let play_text = if state.is_playing {
                "⏸ Pause"
            } else {
                "▶ Play"
            };
            if ui.button(play_text).clicked() {
                state.is_playing = !state.is_playing;
            }

            ui.separator();

            ui.label("Zoom:");
            ui.selectable_value(&mut state.zoom, 1.0, "1x");
            ui.selectable_value(&mut state.zoom, 2.0, "2x");
            ui.selectable_value(&mut state.zoom, 3.0, "3x");
            ui.selectable_value(&mut state.zoom, 4.0, "4x");

            ui.separator();

            ui.checkbox(&mut state.show_guides, "Guides");
        });

        ui.add_space(8.0);

        // Frame rendering canvas
        let (rect, _response) = ui.allocate_exact_size(
            egui::Vec2::new(260.0 * state.zoom, 260.0 * state.zoom),
            egui::Sense::hover(),
        );

        // Background checkerboard
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(28, 30, 36));

        // Draw grid lines if enabled
        if state.show_guides {
            let center = rect.center();
            painter.line_segment(
                [
                    egui::pos2(rect.left(), center.y),
                    egui::pos2(rect.right(), center.y),
                ],
                egui::Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(100, 100, 200, 120)),
            );
            painter.line_segment(
                [
                    egui::pos2(center.x, rect.top()),
                    egui::pos2(center.x, rect.bottom()),
                ],
                egui::Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(100, 100, 200, 120)),
            );
        }

        // Texture upload and rendering
        if let Some(comp) = &state.composited_image {
            if comp.width > 0 && comp.height > 0 && !comp.data.is_empty() {
                // Compute hash to only update texture when pixels change
                let frame_hash = (comp.width as u64)
                    .wrapping_mul(31)
                    .wrapping_add(comp.height as u64)
                    .wrapping_add(comp.data.first().copied().unwrap_or(0) as u64)
                    .wrapping_add(state.model.frame as u64);

                if self.texture.is_none() || self.last_frame_hash != frame_hash {
                    let color_img = ColorImage::from_rgba_unmultiplied(
                        [comp.width as usize, comp.height as usize],
                        &comp.data,
                    );
                    self.texture = Some(ctx.load_texture(
                        "avatar_composited_frame",
                        color_img,
                        TextureOptions::NEAREST,
                    ));
                    self.last_frame_hash = frame_hash;
                }

                if let Some(tex) = &self.texture {
                    let w = comp.width as f32 * state.zoom;
                    let h = comp.height as f32 * state.zoom;
                    let image_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(w, h));
                    painter.image(
                        tex.id(),
                        image_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No Frame Assembled",
                egui::FontId::proportional(14.0),
                Color32::GRAY,
            );
        }

        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "Action: {:?} | Frame: {} | Zoom: {:.0}x",
                state.model.action, state.model.frame, state.zoom
            ))
            .small()
            .color(Color32::GRAY),
        );
    }
}

/// Render top preset selection and quick action bar.
fn render_top_quickbar(state: &mut CharasimState, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Preset:").strong());
        for &preset in AvatarPreset::all() {
            let selected = state.active_preset == preset;
            if ui
                .add(SelectableLabel::new(selected, preset.display_name()))
                .clicked()
            {
                state.load_preset(preset);
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new("CharaSim v0.1.0 • Pure Rust Headless Engine")
                    .italics()
                    .color(Color32::GRAY),
            );
        });
    });
}

/// Render the left customization configuration and equipped parts panel.
fn render_left_config_panel(state: &mut CharasimState, ui: &mut Ui) {
    ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Avatar Configuration");
        ui.add_space(4.0);

        // Action selector (Weapon-aware mapping)
        ui.group(|ui| {
            let weapon_label = format!(
                "Action Pose ({:?} - {}):",
                state.current_weapon_type,
                state.current_weapon_type.name_ko()
            );
            ui.label(RichText::new(weapon_label).strong());
            let available = state.available_actions.clone();
            ComboBox::from_id_salt("action_combo")
                .selected_text(format!("{:?}", state.model.action))
                .show_ui(ui, |ui| {
                    for act in &available {
                        if ui
                            .selectable_value(
                                &mut state.model.action,
                                act.clone(),
                                format!("{act:?}"),
                            )
                            .clicked()
                        {
                            state.set_action(act.clone());
                        }
                    }
                });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Frame:");
                for f in 0..=3 {
                    if ui
                        .selectable_value(&mut state.model.frame, f, f.to_string())
                        .clicked()
                    {
                        state.rebuild_frame();
                    }
                }
            });
        });

        ui.add_space(8.0);

        // Expression selector
        ui.group(|ui| {
            ui.label(RichText::new("Facial Expression:").strong());
            ComboBox::from_id_salt("expression_combo")
                .selected_text(format!("{:?}", state.model.expression))
                .show_ui(ui, |ui| {
                    for expr in &[
                        Expression::Default,
                        Expression::Blink,
                        Expression::Hit,
                        Expression::Smile,
                        Expression::Troubled,
                        Expression::Cry,
                        Expression::Angry,
                        Expression::Bewildered,
                    ] {
                        if ui
                            .selectable_value(
                                &mut state.model.expression,
                                expr.clone(),
                                format!("{expr:?}"),
                            )
                            .clicked()
                        {
                            state.set_expression(expr.clone());
                        }
                    }
                });
        });

        ui.add_space(8.0);

        // Mix Dye configuration (믹스염색)
        ui.group(|ui| {
            let mut enabled = state.mix_dye_enabled;
            if ui
                .checkbox(
                    &mut enabled,
                    RichText::new("🎨 Mix Dye (믹스염색)").strong(),
                )
                .changed()
            {
                state.mix_dye_enabled = enabled;
                state.rebuild_frame();
            }

            if state.mix_dye_enabled {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Base Color:");
                    ComboBox::from_id_salt("base_dye_combo")
                        .selected_text(&state.mix_base_color)
                        .show_ui(ui, |ui| {
                            for &col in DYE_COLORS {
                                if ui
                                    .selectable_value(
                                        &mut state.mix_base_color,
                                        col.to_string(),
                                        col,
                                    )
                                    .clicked()
                                {
                                    state.rebuild_frame();
                                }
                            }
                        });
                });

                ui.horizontal(|ui| {
                    ui.label("Mix Color:");
                    ComboBox::from_id_salt("target_dye_combo")
                        .selected_text(&state.mix_target_color)
                        .show_ui(ui, |ui| {
                            for &col in DYE_COLORS {
                                if ui
                                    .selectable_value(
                                        &mut state.mix_target_color,
                                        col.to_string(),
                                        col,
                                    )
                                    .clicked()
                                {
                                    state.rebuild_frame();
                                }
                            }
                        });
                });

                ui.horizontal(|ui| {
                    ui.label("Ratio:");
                    if ui
                        .add(Slider::new(&mut state.mix_ratio, 1..=99).suffix("%"))
                        .changed()
                    {
                        state.rebuild_frame();
                    }
                });
            }
        });

        ui.add_space(8.0);

        // WZ Data Catalog Search UI
        ui.group(|ui| {
            ui.label(RichText::new("WZ Data Catalog Search:").strong());
            ui.horizontal(|ui| {
                ui.label("Query:");
                ui.text_edit_singleline(&mut state.search_query);
            });

            ui.horizontal(|ui| {
                ui.label("Category:");
                ComboBox::from_id_salt("catalog_filter_combo")
                    .selected_text(match state.search_kind_filter {
                        Some(k) => format!("{k:?}"),
                        None => "All".to_string(),
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(state.search_kind_filter.is_none(), "All")
                            .clicked()
                        {
                            state.search_kind_filter = None;
                        }
                        for kind in &[
                            AvatarPartKind::Cap,
                            AvatarPartKind::Coat,
                            AvatarPartKind::Pants,
                            AvatarPartKind::Longcoat,
                            AvatarPartKind::Shoes,
                            AvatarPartKind::Glove,
                            AvatarPartKind::Cape,
                            AvatarPartKind::Shield,
                            AvatarPartKind::Weapon,
                            AvatarPartKind::Hair,
                            AvatarPartKind::Face,
                        ] {
                            if ui
                                .selectable_label(
                                    state.search_kind_filter == Some(*kind),
                                    format!("{kind:?}"),
                                )
                                .clicked()
                            {
                                state.search_kind_filter = Some(*kind);
                            }
                        }
                    });
            });

            let results: Vec<(AvatarPartKind, String, u32)> = state
                .catalog
                .search(&state.search_query, state.search_kind_filter)
                .iter()
                .take(25)
                .map(|e| (e.kind, e.name.clone(), e.id))
                .collect();

            if !results.is_empty() {
                ui.label(
                    RichText::new(format!("Results ({}) - click to inspect:", results.len()))
                        .small(),
                );
                ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                    for (kind, name, id) in results {
                        if ui
                            .button(format!("[{:?}] {} ({})", kind, name, id))
                            .clicked()
                        {
                            state.inspect_part_tooltip(id);
                        }
                    }
                });
            }
        });

        ui.add_space(8.0);

        // Equipped avatar parts list
        ui.group(|ui| {
            ui.label(RichText::new("Equipped Parts:").strong());
            ui.add_space(2.0);

            let parts = state.model.equips.clone();
            for part in parts {
                let text = format!("[{:?}] ID: {}", part.kind, part.id);
                if ui
                    .button(text)
                    .on_hover_text("Click to view C# parity tooltip")
                    .clicked()
                {
                    state.inspect_part_tooltip(part.id);
                }
            }
        });
    });
}

/// Render the right C# WzComparerR2 parity Tooltip card pane.
fn render_right_tooltip_panel(state: &mut CharasimState, ui: &mut Ui) {
    ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Gear & Item Tooltip");
        ui.add_space(4.0);

        let tooltip = match &state.selected_tooltip {
            Some(t) => t,
            None => {
                ui.label(
                    RichText::new(
                        "Select an equipped part from the left panel to inspect its tooltip.",
                    )
                    .italics(),
                );
                return;
            }
        };

        // Render card container
        ui.group(|ui| {
            // Title Header
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(&tooltip.title.name)
                        .heading()
                        .color(Color32::from_rgb(255, 200, 60))
                        .strong(),
                );
                if let Some(cat) = &tooltip.gear_type_name {
                    ui.label(
                        RichText::new(format!("({cat})"))
                            .small()
                            .color(Color32::LIGHT_GRAY),
                    );
                }
            });

            ui.separator();

            // Requirements Table
            if let Some(req) = &tooltip.requirements {
                ui.label(RichText::new("Requirements").strong());
                ui.horizontal(|ui| {
                    ui.label(format!("• REQ LEV: {}", req.req_level));
                    ui.label(format!("• REQ STR: {}", req.req_str));
                    ui.label(format!("• REQ DEX: {}", req.req_dex));
                });
                ui.horizontal(|ui| {
                    ui.label(format!("• REQ INT: {}", req.req_int));
                    ui.label(format!("• REQ LUK: {}", req.req_luk));
                });
                ui.separator();
            }

            // Stats / Properties
            if !tooltip.stats.is_empty() {
                ui.label(RichText::new("Equipment Attributes").strong());
                for stat in &tooltip.stats {
                    let total = stat.base + stat.bonus + stat.upgrade + stat.starforce;
                    ui.label(
                        RichText::new(format!("• {}: +{}", stat.stat_name, total))
                            .color(Color32::from_rgb(100, 200, 255)),
                    );
                }
                ui.separator();
            }

            // Description / Flavor text
            if let Some(desc) = &tooltip.desc {
                ui.label(RichText::new("Description").strong());
                ui.label(
                    RichText::new(desc)
                        .italics()
                        .color(Color32::from_rgb(220, 220, 220)),
                );
                ui.add_space(4.0);
            }
        });

        ui.add_space(12.0);

        // Tooltip Export Buttons
        ui.horizontal(|ui| {
            if ui
                .button("📷 Copy Tooltip Image")
                .on_hover_text(
                    "Copy 9-slice rendered in-game visual tooltip PNG image to OS clipboard",
                )
                .clicked()
            {
                let _ = state.copy_rendered_tooltip_image();
            }

            if ui
                .button("📋 Copy Markdown")
                .on_hover_text("Copy C# parity Markdown tooltip")
                .clicked()
            {
                let md = TooltipFormatter::to_markdown(tooltip);
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(md);
                }
            }

            if ui
                .button("📄 Copy HTML")
                .on_hover_text("Copy formatted HTML tooltip")
                .clicked()
            {
                let html = TooltipFormatter::to_html(tooltip);
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(html);
                }
            }

            if ui
                .button("📦 Copy JSON")
                .on_hover_text("Copy structured TooltipData JSON")
                .clicked()
            {
                if let Ok(json) = TooltipFormatter::to_json(tooltip) {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(json);
                    }
                }
            }
        });
    });
}
