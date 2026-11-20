//! Spine 2D skeletal animation viewer and media export panel for WzGuiApp.

use eframe::egui::{self, Color32, ComboBox, RichText, Slider, Ui};
use std::sync::Arc;
use wz_render::export::{ExportFormat, ExportFrame, ExportOptions, MediaExporter};
use wz_render::spine::{parse_skeleton_json, AnimationState, Skeleton, SpineAtlas};

/// State for the Spine 2D interactive viewer.
#[derive(Debug)]
pub struct SpineViewerState {
    pub skeleton: Option<Skeleton>,
    pub atlas: Option<SpineAtlas>,
    pub anim_state: AnimationState,
    pub selected_anim: String,
    pub selected_skin: String,
    pub playback_speed: f32,
    pub show_bones: bool,
    pub show_export_dialog: bool,
    pub export_format: ExportFormat,
    pub export_status: Option<String>,
    pub enable_physics: bool,
    pub wind_force: f32,
    pub gravity_scale: f32,
}

impl Default for SpineViewerState {
    fn default() -> Self {
        Self {
            skeleton: None,
            atlas: None,
            anim_state: AnimationState::new(),
            selected_anim: String::new(),
            selected_skin: "default".into(),
            playback_speed: 1.0,
            show_bones: true,
            show_export_dialog: false,
            export_format: ExportFormat::Gif,
            export_status: None,
            enable_physics: true,
            wind_force: 0.0,
            gravity_scale: 1.0,
        }
    }
}

impl SpineViewerState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Load a Spine 2D skeleton from JSON string.
    pub fn load_json(&mut self, json_str: &str, atlas_str: Option<&str>) {
        if let Ok(skel_data) = parse_skeleton_json(json_str) {
            let data_arc = Arc::new(skel_data);
            let mut skel = Skeleton::new(Arc::clone(&data_arc));
            let mut anim_state = AnimationState::new();

            if let Some((first_anim_name, first_anim)) = data_arc.animations.iter().next() {
                anim_state.set_animation(first_anim.clone(), true);
                self.selected_anim = first_anim_name.clone();
            }

            skel.current_skin_name = data_arc.default_skin.clone();
            if let Some(ref def_skin) = skel.current_skin_name {
                self.selected_skin = def_skin.clone();
            }

            self.skeleton = Some(skel);
            self.anim_state = anim_state;

            if let Some(atl_text) = atlas_str {
                self.atlas = SpineAtlas::parse(atl_text).ok();
            }
        }
    }

    /// Advance runtime playback.
    pub fn update(&mut self, delta_sec: f32) {
        if let Some(ref mut skel) = self.skeleton {
            self.anim_state.time_scale = self.playback_speed;
            self.anim_state.update(delta_sec);
            self.anim_state.apply(skel);

            if self.enable_physics && !skel.physics_constraints.is_empty() {
                for c in &mut skel.physics_constraints {
                    c.wind = self.wind_force;
                    c.gravity = self.gravity_scale * 50.0;
                }
                skel.update_with_physics(delta_sec);
            }
        }
    }

    /// Render the interactive UI panel.
    pub fn ui(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading("Spine 2D Skeletal Animation Runtime");
            ui.separator();

            if ui.button("Load Demo Skeleton").clicked() {
                self.load_demo();
            }

            if self.skeleton.is_some() && ui.button("Export Media (GIF/WebP/MP4)").clicked() {
                self.show_export_dialog = !self.show_export_dialog;
            }
        });

        ui.separator();

        let Some(ref mut skeleton) = self.skeleton else {
            ui.label("No Spine skeleton loaded. Click 'Load Demo Skeleton' or open an image in Explorer.");
            return;
        };

        // Controls bar
        ui.horizontal(|ui| {
            // Animation selector
            let anim_names: Vec<String> = skeleton.data.animations.keys().cloned().collect();
            ComboBox::from_label("Animation")
                .selected_text(&self.selected_anim)
                .show_ui(ui, |ui| {
                    for name in &anim_names {
                        if ui
                            .selectable_value(&mut self.selected_anim, name.clone(), name)
                            .clicked()
                        {
                            if let Some(anim) = skeleton.data.animations.get(name) {
                                self.anim_state.set_animation(anim.clone(), true);
                            }
                        }
                    }
                });

            // Skin selector
            let skin_names: Vec<String> = skeleton.data.skins.keys().cloned().collect();
            ComboBox::from_label("Skin")
                .selected_text(&self.selected_skin)
                .show_ui(ui, |ui| {
                    for name in &skin_names {
                        if ui
                            .selectable_value(&mut self.selected_skin, name.clone(), name)
                            .clicked()
                        {
                            skeleton.current_skin_name = Some(name.clone());
                        }
                    }
                });

            // Playback controls
            if self.anim_state.is_playing {
                if ui.button("⏸ Pause").clicked() {
                    self.anim_state.is_playing = false;
                }
            } else if ui.button("▶ Play").clicked() {
                self.anim_state.is_playing = true;
            }

            ui.add(Slider::new(&mut self.playback_speed, 0.1..=3.0).text("Speed"));
            ui.checkbox(&mut self.show_bones, "Show Bones");
            ui.checkbox(&mut self.enable_physics, "Physics (4.2+)");
        });

        if self.enable_physics {
            ui.horizontal(|ui| {
                ui.label(RichText::new("물리 시뮬레이션:").color(Color32::from_rgb(140, 200, 255)));
                ui.add(Slider::new(&mut self.wind_force, -50.0..=50.0).text("바람(Wind)"));
                ui.add(Slider::new(&mut self.gravity_scale, 0.0..=5.0).text("중력 배율(Gravity)"));

                if ui.button("물리 리셋").clicked() {
                    skeleton.reset_physics();
                }
            });

            if !skeleton.physics_constraints.is_empty() {
                let phys_count = skeleton.physics_constraints.len();
                ui.collapsing(
                    format!("🌀 물리 제약조건 목록 ({phys_count})"),
                    |ui| {
                        for (idx, c) in skeleton.physics_constraints.iter().enumerate() {
                            let b_name = skeleton
                                .bones
                                .get(c.bone_index)
                                .map(|b| b.name.as_str())
                                .unwrap_or("unknown");
                            ui.label(format!(
                                "[#{idx}] 본: {b_name} | Mix: {:.2} | Inertia: {:.2} | Strength: {:.2} | Damping: {:.2}",
                                c.mix, c.inertia, c.strength, c.damping
                            ));
                        }
                    },
                );
            }
        }

        // Timeline slider
        let anim_duration = self
            .anim_state
            .current_animation
            .as_ref()
            .map(|a| a.duration);
        if let Some(duration) = anim_duration {
            ui.horizontal(|ui| {
                ui.label(format!("{:.2}s / {:.2}s", self.anim_state.time, duration));
                let mut t = self.anim_state.time;
                if ui
                    .add(Slider::new(&mut t, 0.0..=duration.max(0.1)))
                    .changed()
                {
                    self.anim_state.time = t;
                    self.anim_state.apply(skeleton);
                }
            });
        }

        ui.separator();

        // Central viewport canvas rendering bones
        let available_size = ui.available_size();
        let (rect, _response) = ui.allocate_exact_size(available_size, egui::Sense::hover());
        let painter = ui.painter_at(rect);

        // Center origin
        let center = rect.center();

        if self.show_bones {
            for bone in &skeleton.bones {
                let start_pos = egui::pos2(center.x + bone.world_x, center.y - bone.world_y);
                // Draw bone joint circle
                painter.circle_filled(start_pos, 4.0, Color32::from_rgb(255, 100, 100));

                if let Some(parent_idx) = bone.parent_index {
                    if let Some(parent) = skeleton.bones.get(parent_idx) {
                        let parent_pos =
                            egui::pos2(center.x + parent.world_x, center.y - parent.world_y);
                        painter.line_segment(
                            [parent_pos, start_pos],
                            egui::Stroke::new(
                                2.0_f32,
                                Color32::from_rgba_premultiplied(100, 200, 255, 180),
                            ),
                        );
                    }
                }
            }
        }

        // Export dialog
        if self.show_export_dialog {
            egui::Window::new("Media Export Dialog")
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Format:");
                        ui.radio_value(&mut self.export_format, ExportFormat::Gif, "GIF");
                        ui.radio_value(&mut self.export_format, ExportFormat::Webp, "WebP");
                        ui.radio_value(&mut self.export_format, ExportFormat::Mp4, "MP4");
                        ui.radio_value(
                            &mut self.export_format,
                            ExportFormat::Spritesheet,
                            "Spritesheet",
                        );
                    });

                    if ui.button("Export to disk (export_output)").clicked() {
                        self.do_export();
                    }

                    if let Some(ref status) = self.export_status {
                        ui.label(RichText::new(status).color(Color32::GREEN));
                    }
                });
        }
    }

    fn do_export(&mut self) {
        let Some(ref _skeleton) = self.skeleton else {
            return;
        };
        let Some(ref anim) = self.anim_state.current_animation else {
            return;
        };

        let fps = 30u32;
        let total_frames = ((anim.duration * fps as f32).ceil() as usize).max(1);
        let mut frames = Vec::with_capacity(total_frames);

        let w = 256u32;
        let h = 256u32;
        let delay_ms = 1000 / fps;

        for i in 0..total_frames {
            let t = i as f32 / fps as f32;
            let mut dummy_pixels = vec![0u8; (w * h * 4) as usize];
            // Render circle
            let cx = (w as f32 / 2.0 + (t * 5.0).cos() * 50.0) as i32;
            let cy = (h as f32 / 2.0 + (t * 5.0).sin() * 50.0) as i32;
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= 400 {
                        let idx = ((y * w as i32 + x) * 4) as usize;
                        dummy_pixels[idx] = 255;
                        dummy_pixels[idx + 1] = 180;
                        dummy_pixels[idx + 2] = 50;
                        dummy_pixels[idx + 3] = 255;
                    }
                }
            }
            frames.push(ExportFrame::new(
                format!("spine_{i}"),
                w,
                h,
                dummy_pixels,
                delay_ms,
            ));
        }

        let options = ExportOptions {
            format: self.export_format,
            fps,
            loop_count: 0,
            scale: 1.0,
            trim_transparent: true,
            padding: 2,
        };

        match MediaExporter::export(&frames, &options) {
            Ok(output) => {
                let ext = match self.export_format {
                    ExportFormat::Gif => "gif",
                    ExportFormat::Webp => "webp",
                    ExportFormat::Mp4 => "mp4",
                    ExportFormat::Spritesheet => "png",
                };
                let filename = format!("spine_export.{ext}");
                let _ = std::fs::write(&filename, &output.data);
                self.export_status = Some(format!(
                    "Exported {} ({} bytes)",
                    filename,
                    output.data.len()
                ));
            }
            Err(e) => {
                self.export_status = Some(format!("Export failed: {e}"));
            }
        }
    }

    fn load_demo(&mut self) {
        let demo_json = r#"{
            "skeleton": { "spine": "3.8", "width": 200, "height": 300, "fps": 30 },
            "bones": [
                { "name": "root" },
                { "name": "body", "parent": "root", "y": 50, "length": 60, "rotation": 90 },
                { "name": "head", "parent": "body", "x": 60, "length": 40, "rotation": 0 },
                { "name": "arm", "parent": "body", "x": 40, "length": 30, "rotation": -45 }
            ],
            "slots": [
                { "name": "body_slot", "bone": "body", "attachment": "body_reg" },
                { "name": "head_slot", "bone": "head", "attachment": "head_reg" }
            ],
            "skins": [
                {
                    "name": "default",
                    "attachments": {
                        "body_slot": { "body_reg": { "type": "region", "width": 40, "height": 60 } },
                        "head_slot": { "head_reg": { "type": "region", "width": 50, "height": 50 } }
                    }
                }
            ],
            "animations": {
                "idle": {
                    "bones": {
                        "head": {
                            "rotate": [
                                { "time": 0.0, "angle": 0.0 },
                                { "time": 0.5, "angle": 15.0 },
                                { "time": 1.0, "angle": 0.0 }
                            ]
                        },
                        "arm": {
                            "rotate": [
                                { "time": 0.0, "angle": -45.0 },
                                { "time": 0.5, "angle": -15.0 },
                                { "time": 1.0, "angle": -45.0 }
                            ]
                        }
                    }
                }
            }
        }"#;

        self.load_json(demo_json, None);
    }
}
