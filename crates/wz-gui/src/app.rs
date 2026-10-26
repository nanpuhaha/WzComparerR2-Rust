//! Main GUI Application implementing `eframe::App`.
//!
//! Provides an interactive dual-pane WZ explorer with instant canvas sprite preview,
//! property inspection, and background multi-threaded dumping.

use eframe::egui::{
    self, Align, Button, CollapsingHeader, Color32, Layout, ProgressBar, RichText, ScrollArea,
    SelectableLabel, SidePanel, TextEdit, TopBottomPanel, Ui,
};
use wz_core::node::Value;
use wz_core::{Format, NodeId, Structure};

use crate::state::ExplorerState;
use crate::viewport::CanvasViewport;

/// The root egui application for WzDumper.
pub struct WzGuiApp {
    pub state: ExplorerState,
    pub viewport: CanvasViewport,
    pub tree_filter: String,
    pub show_dump_dialog: bool,
    pub selected_tab: GuiTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiTab {
    Preview,
    Properties,
    DumpSettings,
}

impl Default for WzGuiApp {
    fn default() -> Self {
        Self {
            state: ExplorerState::default(),
            viewport: CanvasViewport::default(),
            tree_filter: String::new(),
            show_dump_dialog: false,
            selected_tab: GuiTab::Preview,
        }
    }
}

impl WzGuiApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::default();
        if let Some(default_dir) = wz_core::existing_default_maple_path() {
            app.state.open_archive(default_dir, None);
        }
        app
    }

    /// Render top menu and action bar.
    fn render_top_bar(&mut self, _ctx: &egui::Context, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("📂 Open .wz Archive").clicked() {
                let mut dialog =
                    rfd::FileDialog::new().add_filter("WZ Files (*.wz, *.ms)", &["wz", "ms"]);
                if let Some(ref dir) = wz_core::default_maple_path() {
                    if dir.exists() {
                        dialog = dialog.set_directory(dir);
                    }
                }
                if let Some(path) = dialog.pick_file() {
                    self.state.open_archive(path, None);
                }
            }

            if ui.button("📁 Open Data Folder").clicked() {
                let mut dialog = rfd::FileDialog::new();
                if let Some(ref dir) = wz_core::default_maple_path() {
                    if dir.exists() {
                        dialog = dialog.set_directory(dir);
                    }
                }
                if let Some(dir) = dialog.pick_folder() {
                    self.state.open_archive(dir, None);
                }
            }

            if let Some(ref default_dir) = wz_core::existing_default_maple_path() {
                if ui.button("🍁 Load Maple Data").clicked() {
                    self.state.open_archive(default_dir.clone(), None);
                }
            }

            ui.separator();

            if ui.button("🔍 Reset Zoom/Pan").clicked() {
                self.viewport.reset_view();
            }

            ui.separator();

            let dump_enabled = self.state.structure.is_some() && !self.state.dump.is_dumping;
            if ui
                .add_enabled(dump_enabled, Button::new("📦 Dump Archive..."))
                .clicked()
            {
                self.selected_tab = GuiTab::DumpSettings;
            }

            if self.state.dump.is_dumping && ui.button("⏹ Cancel Dump").clicked() {
                self.state.cancel_dump();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.state.is_loading_archive {
                    ui.spinner();
                    ui.label("Loading archive...");
                } else if let Some(ref path) = self.state.archive_path {
                    let name = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
                    ui.label(RichText::new(name).strong());
                }
            });
        });

        // If dumping, display progress bar directly beneath toolbar
        if self.state.dump.is_dumping {
            ui.add_space(4.0);
            let progress = if self.state.dump.progress_total > 0 {
                self.state.dump.progress_current as f32 / self.state.dump.progress_total as f32
            } else {
                0.0
            };
            let text = format!(
                "Dumping {}/{} - {}",
                self.state.dump.progress_current,
                self.state.dump.progress_total,
                self.state.dump.current_file
            );
            ui.add(ProgressBar::new(progress).text(text).animate(true));
        }
    }

    /// Render the left tree hierarchy explorer.
    fn render_tree_panel(&mut self, ui: &mut Ui) {
        ui.heading("Archive Hierarchy");
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.add(TextEdit::singleline(&mut self.tree_filter).hint_text("Search name..."));
        });
        ui.add_space(4.0);

        ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(ref st_lock) = self.state.structure.clone() {
                    if let Ok(st) = st_lock.read() {
                        let root = st.root;
                        self.render_tree_node(ui, &st, root);
                    }
                } else if self.state.is_loading_archive {
                    ui.label("Parsing WZ structure...");
                } else {
                    ui.label("No WZ file opened.");
                }
            });
    }

    /// Recursively render a tree node and its children.
    fn render_tree_node(&mut self, ui: &mut Ui, st: &Structure, node_id: NodeId) {
        let node_data = st.tree.get(node_id);
        let name = &node_data.text;
        let is_image = node_data.image.is_some();
        let has_children = !node_data.children.is_empty() || is_image;

        // If user provided search filter and node does not match and is leaf, skip
        if !self.tree_filter.is_empty()
            && !has_children
            && !name
                .to_lowercase()
                .contains(&self.tree_filter.to_lowercase())
        {
            return;
        }

        let is_selected = self.state.selected_node == Some(node_id);

        let icon = if is_image {
            "📄"
        } else if has_children {
            "📁"
        } else {
            match node_data.value {
                Some(Value::Canvas(_)) => "🖼",
                Some(Value::Sound(_)) => "🔊",
                Some(Value::Uol(_)) => "🔗",
                Some(Value::Vector(_)) => "📍",
                _ => "▪",
            }
        };

        let label_text = format!("{icon} {name}");

        if has_children {
            let id = ui.make_persistent_id(format!("node_{}", node_id.0));
            let header = CollapsingHeader::new(label_text).id_salt(id);

            let response = header.show(ui, |ui| {
                // If it's an image node and hasn't been extracted, request loading
                if let Some(img_id) = node_data.image {
                    self.state.request_image_load(img_id);
                }

                for &child in &node_data.children {
                    self.render_tree_node(ui, st, child);
                }
            });

            if response.header_response.clicked() {
                self.state.select_node(node_id);
            }
        } else {
            let label = SelectableLabel::new(is_selected, label_text);
            if ui.add(label).clicked() {
                self.state.select_node(node_id);
            }
        }
    }

    /// Render the main central viewport and inspector pane.
    fn render_central_panel(&mut self, ui: &mut Ui) {
        // Tab bar
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.selected_tab, GuiTab::Preview, "🖼 Texture Preview");
            ui.selectable_value(
                &mut self.selected_tab,
                GuiTab::Properties,
                "📋 Node Properties",
            );
            ui.selectable_value(
                &mut self.selected_tab,
                GuiTab::DumpSettings,
                "📦 Export / Dump",
            );

            if let Some(path) = self.state.selected_path.as_str().strip_prefix("") {
                if !path.is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(path)
                                .monospace()
                                .color(Color32::from_rgb(150, 150, 160)),
                        );
                    });
                }
            }
        });

        ui.separator();

        match self.selected_tab {
            GuiTab::Preview => {
                self.viewport.show(ui, self.state.active_canvas.as_ref());
            }
            GuiTab::Properties => {
                self.render_properties_inspector(ui);
            }
            GuiTab::DumpSettings => {
                self.render_dump_settings(ui);
            }
        }
    }

    /// Render property inspector table for the selected node.
    fn render_properties_inspector(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().show(ui, |ui| {
            if let Some(node_id) = self.state.selected_node {
                if let Some(ref st_lock) = self.state.structure {
                    if let Ok(st) = st_lock.read() {
                        let data = st.tree.get(node_id);
                        ui.heading(format!("Node: {}", data.text));
                        ui.add_space(8.0);

                        ui.label(format!("Path: {}", st.tree.slash_path(node_id)));
                        if let Some(img_id) = st.tree.image_of(node_id) {
                            ui.label(format!("Image Index: {}", img_id));
                        }
                        ui.label(format!("Direct Children: {}", data.children.len()));

                        ui.add_space(12.0);
                        ui.heading("Payload Value");
                        match &data.value {
                            Some(Value::Canvas(info)) => {
                                ui.label(format!("Type: Canvas ({:?})", info.format));
                                ui.label(format!("Dimensions: {} x {}", info.width, info.height));
                                ui.label(format!("Data Size: {} bytes", info.data_len));
                            }
                            Some(Value::Text(s)) => {
                                ui.label("Type: String");
                                ui.monospace(s);
                            }
                            Some(Value::Int(v)) => {
                                ui.label(format!("Type: Int32 = {v}"));
                            }
                            Some(Value::Long(v)) => {
                                ui.label(format!("Type: Int64 = {v}"));
                            }
                            Some(Value::Short(v)) => {
                                ui.label(format!("Type: Int16 = {v}"));
                            }
                            Some(Value::Float(v)) => {
                                ui.label(format!("Type: Float = {v}"));
                            }
                            Some(Value::Double(v)) => {
                                ui.label(format!("Type: Double = {v}"));
                            }
                            Some(Value::Vector(v)) => {
                                ui.label(format!("Type: Vector2D = ({}, {})", v.x, v.y));
                            }
                            Some(Value::Uol(u)) => {
                                ui.label(format!("Type: UOL Reference -> {u}"));
                            }
                            Some(Value::Sound(snd)) => {
                                ui.label(format!(
                                    "Type: Sound ({} ms, {} bytes)",
                                    snd.ms, snd.data_len
                                ));
                            }
                            None => {
                                ui.label("Type: Directory / Property Container (No scalar value)");
                            }
                            _ => {
                                ui.label("Type: Other property");
                            }
                        }
                    }
                }
            } else {
                ui.label("No node selected. Click on a node in the left hierarchy tree.");
            }
        });
    }

    /// Render dump options and run button.
    fn render_dump_settings(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Export / Dump Archive");
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.label("Output Directory:");
                if let Some(ref dir) = self.state.dump.output_dir {
                    ui.monospace(dir.display().to_string());
                } else {
                    ui.label("Not selected");
                }

                if ui.button("Browse...").clicked() {
                    let mut dialog = rfd::FileDialog::new();
                    if let Some(ref dir) = wz_core::default_maple_path() {
                        if dir.exists() {
                            dialog = dialog.set_directory(dir);
                        }
                    }
                    if let Some(dir) = dialog.pick_folder() {
                        self.state.dump.output_dir = Some(dir);
                    }
                }
            });

            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.label("Format:");
                ui.selectable_value(&mut self.state.dump.format, Format::Xml, "XML (Classic)");
                ui.selectable_value(&mut self.state.dump.format, Format::Json, "JSON");
            });

            ui.add_space(8.0);
            ui.checkbox(
                &mut self.state.dump.only_assets,
                "Only Assets (Extract raw PNG/MP3 without XML/JSON)",
            );
            ui.checkbox(
                &mut self.state.dump.skip_canvas,
                "Skip Canvas (Ignore images)",
            );
            ui.checkbox(&mut self.state.dump.skip_sound, "Skip Sound (Ignore audio)");
            ui.checkbox(
                &mut self.state.dump.ignore_errors,
                "Ignore Errors (Continue dumping on bad images)",
            );

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Image Filter Pattern:");
                ui.add(
                    TextEdit::singleline(&mut self.state.dump.filter)
                        .hint_text("e.g. *910100* or Mob/*"),
                );
            });

            ui.add_space(16.0);
            let can_start = self.state.structure.is_some()
                && !self.state.dump.is_dumping
                && self.state.dump.output_dir.is_some();

            if ui
                .add_enabled(
                    can_start,
                    Button::new("🚀 Start Dump").min_size(egui::Vec2::new(120.0, 30.0)),
                )
                .clicked()
            {
                if let Some(ref dir) = self.state.dump.output_dir.clone() {
                    self.state.start_dump(dir.clone());
                }
            }

            if let Some(ref res) = self.state.dump.last_result {
                ui.add_space(12.0);
                ui.label(RichText::new(res).strong());
            }
        });
    }

    /// Render bottom status bar.
    fn render_bottom_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.state.status_message);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.state.total_images > 0 {
                    ui.label(format!(
                        "Images: {} | Shards: {}",
                        self.state.total_images, self.state.shard_count
                    ));
                }
            });
        });
    }
}

impl eframe::App for WzGuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Drain events from background worker
        self.state.process_events();

        // Update active canvas texture in viewport if decoded
        if let Some(ref active) = self.state.active_canvas {
            if active.rgba.is_some() {
                self.viewport.update_texture(ctx, active);
            }
        }

        // Top Menu Bar
        TopBottomPanel::top("top_panel").show(ctx, |ui| {
            self.render_top_bar(ctx, ui);
        });

        // Bottom Status Bar
        TopBottomPanel::bottom("bottom_panel").show(ctx, |ui| {
            self.render_bottom_bar(ui);
        });

        // Left Explorer Side Panel
        SidePanel::left("tree_side_panel")
            .resizable(true)
            .default_width(320.0)
            .width_range(200.0..=600.0)
            .show(ctx, |ui| {
                self.render_tree_panel(ui);
            });

        // Central Panel (Viewport / Inspector / Dump)
        egui::CentralPanel::default().show(ctx, |ui| {
            self.render_central_panel(ui);
        });

        // Request repaint while dump is actively processing
        if self.state.dump.is_dumping || self.state.is_loading_archive {
            ctx.request_repaint();
        }
    }
}
