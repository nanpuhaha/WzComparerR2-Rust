//! Main GUI Application implementing `eframe::App`.
//!
//! Provides a unified desktop suite with:
//! 1. Interactive WZ Explorer with canvas sprite preview, property inspection, audio playback, and dumping.
//! 2. High-performance WZ Diff Comparator for parallel tree comparison and asset hashing.
//! 3. CharaSim Avatar Simulator for real-time layering, mix dye blending, and C# parity tooltip inspection.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Button, CollapsingHeader, Color32, FontData, FontDefinitions, FontFamily, Layout,
    ProgressBar, RichText, ScrollArea, SelectableLabel, SidePanel, TextEdit, TopBottomPanel, Ui,
};
use wz_core::node::Value;
use wz_core::{Format, NodeId, Structure};
use wz_i18n::{current_language, set_language, t, Language};

use crate::audio::AudioPlayer;
use crate::charasim_state::CharasimState;
use crate::charasim_view::CharasimUi;
use crate::diff_state::DiffState;
use crate::diff_view;
use crate::inspector_view;
use crate::map_state::MapViewerState;
use crate::map_view::MapViewerUi;
use crate::patcher_state::PatcherState;
use crate::patcher_view;
use crate::spine_view::SpineViewerState;
use crate::state::{ExplorerState, SoundPreviewInfo};
use crate::viewport::CanvasViewport;

/// Top-level application mode tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppMode {
    #[default]
    Explorer,
    Diff,
    CharaSim,
    SpineViewer,
    MapViewer,
    Patcher,
}

/// The sub-tab within the Explorer mode central pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuiTab {
    #[default]
    Preview,
    Properties,
    MobInspector,
    NpcInspector,
    QuestInspector,
    DumpSettings,
}

/// The root egui application for WzComparerR2.
pub struct WzGuiApp {
    /// Active top-level application mode.
    pub app_mode: AppMode,

    // Explorer Mode State
    pub state: ExplorerState,
    pub viewport: CanvasViewport,
    pub tree_filter: String,
    pub show_dump_dialog: bool,
    pub selected_tab: GuiTab,
    pub audio_player: AudioPlayer,

    // Diff Mode State
    pub diff_state: DiffState,

    // CharaSim Mode State
    pub charasim_state: CharasimState,
    pub charasim_ui: CharasimUi,

    // Spine Mode State
    pub spine_state: SpineViewerState,

    // MapViewer Mode State
    pub map_state: MapViewerState,
    pub map_ui: MapViewerUi,

    // Patcher Mode State
    pub patcher_state: PatcherState,
}

impl Default for WzGuiApp {
    fn default() -> Self {
        Self {
            app_mode: AppMode::Explorer,
            state: ExplorerState::default(),
            viewport: CanvasViewport::default(),
            tree_filter: String::new(),
            show_dump_dialog: false,
            selected_tab: GuiTab::Preview,
            audio_player: AudioPlayer::new(),
            diff_state: DiffState::default(),
            charasim_state: CharasimState::default(),
            charasim_ui: CharasimUi::new(),
            spine_state: SpineViewerState::default(),
            map_state: MapViewerState::default(),
            map_ui: MapViewerUi::new(),
            patcher_state: PatcherState::new(),
        }
    }
}

/// Returns an `rfd::FileDialog` pre-configured to the default MapleStory Data path if it exists.
fn default_file_dialog() -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new();
    if let Some(dir) = wz_core::existing_default_maple_path() {
        dialog = dialog.set_directory(dir);
    }
    dialog
}

/// Automatically detects and registers OS system CJK fonts (Noto Sans, Apple SD 산돌고딕, 맑은 고딕)
/// into egui's font definitions for crisp, high-fidelity Korean/CJK typography across all GUI panels.
pub fn setup_system_cjk_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Cross-platform font candidates for macOS, Windows, and Linux
    let font_candidates = [
        // macOS
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        // Windows
        "C:\\Windows\\Fonts\\malgun.ttf",
        "C:\\Windows\\Fonts\\malgunbd.ttf",
        "C:\\Windows\\Fonts\\gulim.ttc",
        // Linux
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
    ];

    for path_str in font_candidates {
        let path = std::path::Path::new(path_str);
        if path.exists() {
            if let Ok(font_bytes) = std::fs::read(path) {
                let font_name = "system_cjk_font".to_owned();
                fonts
                    .font_data
                    .insert(font_name.clone(), FontData::from_owned(font_bytes).into());

                // Prepend to Proportional font family for default UI widgets
                if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
                    prop.insert(0, font_name.clone());
                }

                // Append to Monospace font family as fallback
                if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
                    mono.push(font_name);
                }

                ctx.set_fonts(fonts);
                return;
            }
        }
    }
}

impl WzGuiApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_system_cjk_fonts(&cc.egui_ctx);
        let mut app = Self::default();
        if let Some(storage) = cc.storage {
            if let Some(recent) = eframe::get_value::<Vec<PathBuf>>(storage, "recent_files") {
                app.state.recent_files = recent;
            }
            if let Some(lang) = eframe::get_value::<Language>(storage, "app_language") {
                set_language(lang);
            }
        }
        app.state.open_default_maple_path();
        app
    }

    /// Select a node in the tree, stopping audio playback unless the new
    /// selection is a sound node.
    fn select_node(&mut self, node_id: NodeId) {
        self.state.select_node(node_id);
        if self.state.sound.is_none() {
            self.audio_player.stop();
        }
    }

    /// Open an archive from the given path, stopping any active audio.
    fn open_path(&mut self, path: PathBuf) {
        self.audio_player.stop();
        self.state.open_archive(path, None);
    }

    /// Render top menu and action bar with integrated mode switcher and language selector.
    fn render_top_bar(&mut self, _ctx: &egui::Context, ui: &mut Ui) {
        ui.horizontal(|ui| {
            // Mode switcher tabs
            ui.selectable_value(&mut self.app_mode, AppMode::Explorer, t!("tab.explorer"));
            ui.selectable_value(&mut self.app_mode, AppMode::Diff, t!("tab.diff"));
            ui.selectable_value(&mut self.app_mode, AppMode::CharaSim, t!("tab.charasim"));
            ui.selectable_value(&mut self.app_mode, AppMode::SpineViewer, t!("tab.spine"));
            ui.selectable_value(&mut self.app_mode, AppMode::MapViewer, t!("tab.map_viewer"));
            ui.selectable_value(&mut self.app_mode, AppMode::Patcher, t!("tab.patcher"));

            ui.separator();

            // Right-aligned global language selector
            let mut cur_lang = current_language();
            let prev_lang = cur_lang;

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_id_salt("top_language_selector")
                    .selected_text(cur_lang.label())
                    .show_ui(ui, |ui| {
                        for lang in Language::ALL {
                            ui.selectable_value(&mut cur_lang, lang, lang.label());
                        }
                    });
                if cur_lang != prev_lang {
                    set_language(cur_lang);
                }
                ui.label(RichText::new("🌐").size(14.0));

                ui.separator();

                // Mode-specific toolbar buttons / subtitles placed between tabs and language selector
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    match self.app_mode {
                        AppMode::Explorer => {
                            self.render_explorer_top_bar(ui);
                        }
                        AppMode::Diff => {
                            ui.label(
                                RichText::new(t!("diff.subtitle"))
                                    .small()
                                    .color(Color32::GRAY),
                            );
                        }
                        AppMode::CharaSim => {
                            ui.label(
                                RichText::new(t!("charasim.subtitle"))
                                    .small()
                                    .color(Color32::GRAY),
                            );
                        }
                        AppMode::SpineViewer => {
                            ui.label(
                                RichText::new(t!("spine.subtitle"))
                                    .small()
                                    .color(Color32::GRAY),
                            );
                        }
                        AppMode::MapViewer => {
                            ui.label(
                                RichText::new(t!("map.subtitle"))
                                    .small()
                                    .color(Color32::GRAY),
                            );
                        }
                        AppMode::Patcher => {
                            ui.label(
                                RichText::new(t!("patcher.subtitle"))
                                    .small()
                                    .color(Color32::GRAY),
                            );
                        }
                    }
                });
            });
        });

        // If dumping in explorer mode, display progress bar directly beneath toolbar
        if self.app_mode == AppMode::Explorer && self.state.dump.is_dumping {
            ui.add_space(4.0);
            let progress = if self.state.dump.progress_total > 0 {
                self.state.dump.progress_current as f32 / self.state.dump.progress_total as f32
            } else {
                0.0
            };
            let text = t!(
                "dump.progress",
                current = self.state.dump.progress_current,
                total = self.state.dump.progress_total,
                file = &self.state.dump.current_file
            );
            ui.add(ProgressBar::new(progress).text(text).animate(true));
        }
    }

    /// Sub-toolbar for the Explorer mode.
    fn render_explorer_top_bar(&mut self, ui: &mut Ui) {
        if ui.button(format!("📂 {}", t!("action.open_wz"))).clicked() {
            if let Some(path) = default_file_dialog()
                .add_filter("WZ Files (*.wz, *.ms)", &["wz", "ms"])
                .pick_file()
            {
                self.open_path(path);
            }
        }

        if ui
            .button(format!("📁 {}", t!("action.open_folder")))
            .clicked()
        {
            if let Some(dir) = default_file_dialog().pick_folder() {
                self.open_path(dir);
            }
        }

        if !self.state.recent_files.is_empty() {
            ui.menu_button(format!("🕘 {}", t!("action.open_recent")), |ui| {
                let recent: Vec<PathBuf> = self.state.recent_files.clone();
                for path in recent {
                    let name = path
                        .file_name()
                        .and_then(|f| f.to_str())
                        .unwrap_or("file")
                        .to_string();
                    let tooltip = path.to_string_lossy().to_string();
                    if ui.button(name).on_hover_text(tooltip).clicked() {
                        self.open_path(path);
                        ui.close_menu();
                    }
                }
            });
        }

        if wz_core::existing_default_maple_path().is_some()
            && ui.button("🍁 Load Maple Data").clicked()
        {
            self.audio_player.stop();
            self.state.open_default_maple_path();
        }

        ui.separator();

        if ui
            .button(format!("🔍 {}", t!("action.reset_view")))
            .clicked()
        {
            self.viewport.reset_view();
        }

        ui.separator();

        let dump_enabled = self.state.structure.is_some() && !self.state.dump.is_dumping;
        if ui
            .add_enabled(
                dump_enabled,
                Button::new(format!("📦 {}", t!("action.dump"))),
            )
            .clicked()
        {
            self.selected_tab = GuiTab::DumpSettings;
        }

        if self.state.dump.is_dumping && ui.button(format!("⏹ {}", t!("common.cancel"))).clicked()
        {
            self.state.cancel_dump();
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if self.state.is_loading_archive {
                ui.spinner();
                ui.label(t!("common.loading"));
            } else if let Some(ref path) = self.state.archive_path {
                let name = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
                ui.label(RichText::new(name).strong());
            }
        });
    }

    /// Render the left tree hierarchy explorer.
    fn render_tree_panel(&mut self, ui: &mut Ui) {
        ui.heading("Archive Hierarchy");
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label(format!("{}:", t!("common.filter")));
            ui.add(
                TextEdit::singleline(&mut self.tree_filter).hint_text(t!("explorer.tree_filter")),
            );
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
                    ui.label(t!("common.loading"));
                } else {
                    ui.label(t!("explorer.no_node_selected"));
                }
            });
    }

    /// Recursively render a tree node and its children.
    fn render_tree_node(&mut self, ui: &mut Ui, st: &Structure, node_id: NodeId) {
        let node_data = st.tree.get(node_id);
        let name = &node_data.text;
        let is_image = node_data.image.is_some();
        let has_children = !node_data.children.is_empty() || is_image;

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
                if let Some(img_id) = node_data.image {
                    self.state.request_image_load(img_id);
                }

                for &child in &node_data.children {
                    self.render_tree_node(ui, st, child);
                }
            });

            if response.header_response.clicked() {
                self.select_node(node_id);
            }
        } else {
            let label = SelectableLabel::new(is_selected, label_text);
            if ui.add(label).clicked() {
                self.select_node(node_id);
            }
        }
    }

    /// Render the main central viewport and inspector pane for Explorer.
    fn render_central_panel(&mut self, ui: &mut Ui) {
        // Tab bar
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.selected_tab,
                GuiTab::Preview,
                format!("🖼 {}", t!("explorer.subtab.preview")),
            );
            ui.selectable_value(
                &mut self.selected_tab,
                GuiTab::Properties,
                format!("📋 {}", t!("explorer.subtab.properties")),
            );
            ui.selectable_value(
                &mut self.selected_tab,
                GuiTab::MobInspector,
                format!("👾 {}", t!("explorer.subtab.mob_inspector")),
            );
            ui.selectable_value(
                &mut self.selected_tab,
                GuiTab::NpcInspector,
                format!("👤 {}", t!("explorer.subtab.npc_inspector")),
            );
            ui.selectable_value(
                &mut self.selected_tab,
                GuiTab::QuestInspector,
                format!("📜 {}", t!("explorer.subtab.quest_inspector")),
            );
            ui.selectable_value(
                &mut self.selected_tab,
                GuiTab::DumpSettings,
                format!("📦 {}", t!("explorer.subtab.dump_settings")),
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
                if let Some(sound) = self.state.sound.clone() {
                    self.render_audio_panel(ui, &sound);
                } else {
                    self.viewport.show(ui, self.state.active_canvas.as_ref());
                }
            }
            GuiTab::Properties => {
                self.render_properties_inspector(ui);
            }
            GuiTab::MobInspector => {
                inspector_view::render_mob_inspector(ui, &mut self.state, &mut self.viewport);
            }
            GuiTab::NpcInspector => {
                inspector_view::render_npc_inspector(ui, &mut self.state, &mut self.viewport);
            }
            GuiTab::QuestInspector => {
                inspector_view::render_quest_inspector(ui, &mut self.state);
            }
            GuiTab::DumpSettings => {
                self.render_dump_settings(ui);
            }
        }
    }

    /// Render the audio preview and playback controls for a selected sound node.
    fn render_audio_panel(&mut self, ui: &mut Ui, sound: &SoundPreviewInfo) {
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.heading(format!("🔊 Audio Asset: {}", sound.name));
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Codec / Type: {}", sound.sound_type));
                ui.separator();
                ui.label(format!("Data Size: {} bytes", sound.data_len));
                if sound.duration_ms > 0 {
                    ui.separator();
                    let secs = sound.duration_ms as f32 / 1000.0;
                    ui.label(format!("Duration: {:.2}s ({} ms)", secs, sound.duration_ms));
                }
                if sound.sample_rate > 0 {
                    ui.separator();
                    ui.label(format!("Sample Rate: {} Hz", sound.sample_rate));
                }
                if sound.channels > 0 {
                    ui.separator();
                    let ch_name = if sound.channels == 1 {
                        "Mono"
                    } else {
                        "Stereo"
                    };
                    ui.label(format!("Channels: {} ({})", sound.channels, ch_name));
                }
            });
        });

        ui.add_space(12.0);

        ui.group(|ui| {
            ui.heading("Playback Controls");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.audio_player.is_playing {
                    if ui.button("⏸ Pause").clicked() {
                        self.audio_player.pause();
                    }
                } else {
                    let play_text = if self.audio_player.is_paused {
                        "▶ Resume"
                    } else {
                        "▶ Play"
                    };
                    if ui.button(play_text).clicked() {
                        self.audio_player.play();
                    }
                }

                if ui.button("⏹ Stop").clicked() {
                    self.audio_player.stop();
                }

                ui.separator();

                let mut is_loop = self.audio_player.loop_playback;
                if ui.checkbox(&mut is_loop, "🔁 Loop (BGM)").changed() {
                    self.audio_player.set_loop(is_loop);
                }

                ui.separator();

                let mut vol = self.audio_player.volume;
                if ui
                    .add(egui::Slider::new(&mut vol, 0.0..=1.0).text("Volume"))
                    .changed()
                {
                    self.audio_player.set_volume(vol);
                }
            });
            ui.add_space(6.0);
            ui.label(format!("Status: {}", self.audio_player.status_text));
        });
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
                                let sound_type = match snd.sound_type() {
                                    wz_core::sound::SoundType::Mp3 => "MP3",
                                    wz_core::sound::SoundType::Pcm => "PCM WAV",
                                    wz_core::sound::SoundType::Binary => "Binary",
                                    wz_core::sound::SoundType::Unknown => "Unknown",
                                };
                                ui.label(format!("Type: Sound ({sound_type})"));
                                ui.label(format!("Duration: {} ms", snd.ms));
                                ui.label(format!("Data Size: {} bytes", snd.data_len));
                                if snd.frequency() > 0 {
                                    ui.label(format!("Sample Rate: {} Hz", snd.frequency()));
                                }
                                if snd.channels() > 0 {
                                    ui.label(format!("Channels: {}", snd.channels()));
                                }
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
            ui.heading(t!("dump.title"));
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.label(format!("{}:", t!("dump.output_dir")));
                if let Some(ref dir) = self.state.dump.output_dir {
                    ui.monospace(dir.display().to_string());
                } else {
                    ui.label(t!("common.none"));
                }

                if ui.button(t!("common.browse")).clicked() {
                    if let Some(dir) = default_file_dialog().pick_folder() {
                        self.state.dump.output_dir = Some(dir);
                    }
                }
            });

            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.label(format!("{}:", t!("dump.format")));
                ui.selectable_value(&mut self.state.dump.format, Format::Xml, "XML (Classic)");
                ui.selectable_value(&mut self.state.dump.format, Format::Json, "JSON");
            });

            ui.add_space(8.0);
            ui.checkbox(&mut self.state.dump.only_assets, t!("dump.assets_only"));
            ui.checkbox(&mut self.state.dump.skip_canvas, t!("dump.skip_canvas"));
            ui.checkbox(&mut self.state.dump.skip_sound, t!("dump.skip_sound"));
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
                    Button::new(format!("🚀 {}", t!("dump.start")))
                        .min_size(egui::Vec2::new(120.0, 30.0)),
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
        ui.horizontal(|ui| match self.app_mode {
            AppMode::Explorer => {
                ui.label(&self.state.status_message);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.state.total_images > 0 {
                        ui.label(format!(
                            "Images: {} | Shards: {}",
                            self.state.total_images, self.state.shard_count
                        ));
                    }
                });
            }
            AppMode::Diff => {
                let entries_count = self
                    .diff_state
                    .result
                    .as_ref()
                    .map(|r| r.entries.len())
                    .unwrap_or(0);
                ui.label(format!("WZ Diff Comparator | Entries: {entries_count}"));
            }
            AppMode::CharaSim => {
                let parts_count = self.charasim_state.model.equips.len();
                ui.label(format!(
                    "CharaSim Avatar Simulator | Preset: {} | Parts: {parts_count}",
                    self.charasim_state.active_preset.display_name()
                ));
            }
            AppMode::SpineViewer => {
                let bones_count = self
                    .spine_state
                    .skeleton
                    .as_ref()
                    .map(|s| s.bones.len())
                    .unwrap_or(0);
                ui.label(format!(
                    "Spine 2D Viewer | Bones: {bones_count} | Anim: {}",
                    self.spine_state.selected_anim
                ));
            }
            AppMode::MapViewer => {
                let map_name = self.map_state.selected_map_id.as_deref().unwrap_or("None");
                let maps_count = self.map_state.catalog.len();
                ui.label(format!(
                    "MapViewer 2D Simulator | Active Map: {map_name} | Total Maps: {maps_count}"
                ));
            }
            AppMode::Patcher => {
                let files_count = self
                    .patcher_state
                    .summary
                    .as_ref()
                    .map(|s| s.total_entries)
                    .unwrap_or(0);
                ui.label(format!(
                    "Patcher & RePacker | Manifest Entries: {files_count} | Status: {}",
                    if self.patcher_state.status_message.is_empty() {
                        "Ready"
                    } else {
                        &self.patcher_state.status_message
                    }
                ));
            }
        });
    }
}

impl eframe::App for WzGuiApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "recent_files", &self.state.recent_files);
        eframe::set_value(storage, "app_language", &current_language());
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Drag-and-drop file ingestion (active in Explorer mode).
        if self.app_mode == AppMode::Explorer {
            let dropped = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
            if let Some(path) = dropped {
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if path.is_dir() || ext == "wz" || ext == "ms" || ext == "img" {
                    self.open_path(path);
                }
            }
        }

        // Drain events from background worker in Explorer mode
        self.state.process_events();

        // Hand a freshly loaded sound payload to the audio player.
        if let Some(loaded) = self.state.loaded_sound.take() {
            let still_selected = self
                .state
                .sound
                .as_ref()
                .is_some_and(|s| s.node == loaded.node);
            if still_selected {
                let _ = self.audio_player.load_sound(
                    loaded.node,
                    &loaded.name,
                    loaded.bytes,
                    &loaded.extension,
                );
            }
        }

        self.audio_player.update();
        if self.audio_player.is_playing {
            ctx.request_repaint();
        }

        // Visual overlay for drag-hovering files over the window in Explorer mode.
        if self.app_mode == AppMode::Explorer {
            let is_hovering_file = ctx.input(|i| !i.raw.hovered_files.is_empty());
            if is_hovering_file {
                egui::Area::new(egui::Id::new("drag_drop_overlay"))
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(egui::Color32::from_black_alpha(220))
                            .stroke(egui::Stroke::new(2.0_f32, egui::Color32::LIGHT_BLUE))
                            .show(ui, |ui| {
                                ui.add_space(16.0);
                                ui.heading(t!("explorer.drop_hint"));
                                ui.add_space(16.0);
                            });
                    });
            }

            // Update active canvas texture in viewport if decoded
            if let Some(ref active) = self.state.active_canvas {
                if active.rgba.is_some() {
                    self.viewport.update_texture(ctx, active);
                }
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

        // Main mode-dependent central view
        match self.app_mode {
            AppMode::Explorer => {
                SidePanel::left("tree_side_panel")
                    .resizable(true)
                    .default_width(320.0)
                    .width_range(200.0..=600.0)
                    .show(ctx, |ui| {
                        self.render_tree_panel(ui);
                    });

                egui::CentralPanel::default().show(ctx, |ui| {
                    self.render_central_panel(ui);
                });
            }
            AppMode::Diff => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    diff_view::render_diff_tab(&mut self.diff_state, ui);
                });
            }
            AppMode::CharaSim => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    self.charasim_ui.render(&mut self.charasim_state, ctx, ui);
                });
            }
            AppMode::SpineViewer => {
                let dt = ctx.input(|i| i.stable_dt);
                self.spine_state.update(dt);
                egui::CentralPanel::default().show(ctx, |ui| {
                    self.spine_state.ui(ui);
                });
            }
            AppMode::MapViewer => {
                if let Some(ref st_lock) = self.state.structure {
                    self.map_ui
                        .render(&mut self.map_state, st_lock, &mut self.audio_player, ctx);
                } else {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(20.0);
                        ui.heading(t!("map.no_wz"));
                        ui.label(t!("map.open_hint"));
                    });
                }
            }
            AppMode::Patcher => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    patcher_view::render_patcher_view(ui, &mut self.patcher_state);
                });
            }
        }

        // Request repaint while dump or diff or charasim animation is active
        if self.state.dump.is_dumping
            || self.state.is_loading_archive
            || self.diff_state.is_running()
            || self.charasim_state.is_playing
            || (self.app_mode == AppMode::SpineViewer && self.spine_state.anim_state.is_playing)
            || (self.app_mode == AppMode::MapViewer && self.map_state.needs_render)
        {
            ctx.request_repaint();
        }
    }
}
