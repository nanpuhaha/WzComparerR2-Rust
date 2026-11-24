//! Presentation UI for the WZ Diff comparator tab.

use eframe::egui::{
    self, Align, Button, Color32, Layout, RichText, ScrollArea, SelectableLabel, TextEdit, Ui,
};
use wz_diff::{AssetDiff, DiffKind, DiffSummary, ValueDiff};

use crate::diff_state::{DiffState, DiffStatus};

/// Default file dialog helper.
fn file_or_folder_dialog(title: &str) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new().set_title(title);
    if let Some(dir) = wz_core::existing_default_maple_path() {
        dialog = dialog.set_directory(dir);
    }
    dialog
}

/// Renders the complete Diff Comparator tab.
pub fn render_diff_tab(state: &mut DiffState, ui: &mut Ui) {
    state.process_events();

    ui.add_space(4.0);

    // Top control panel
    render_top_controls(state, ui);

    ui.separator();

    // Summary dashboard
    let summary_opt = state.result.as_ref().map(|r| r.summary.clone());
    if let Some(summary) = summary_opt {
        render_summary_bar(state, &summary, ui);
        ui.separator();
    }

    // Main dual-pane view: Left = Change list / filter, Right = Detailed inspector
    if state.result.is_some() {
        ui.horizontal(|ui| {
            // Left pane: 420px width
            ui.allocate_ui_with_layout(
                egui::Vec2::new(420.0, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    render_entries_list(state, ui);
                },
            );

            ui.separator();

            // Right pane: Available space
            ui.allocate_ui_with_layout(
                egui::Vec2::new(ui.available_width(), ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    render_entry_inspector(state, ui);
                },
            );
        });
    } else {
        render_empty_state(state, ui);
    }
}

/// Render top archive selection and execution bar.
fn render_top_controls(state: &mut DiffState, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        // Base (Old) Path selection
        if ui.button("📂 Base WZ...").clicked() {
            if let Some(path) = file_or_folder_dialog("Select Base (Old) WZ or Folder")
                .add_filter("WZ Archive (*.wz, *.ms)", &["wz", "ms"])
                .pick_file()
            {
                state.set_old_path(path);
            }
        }
        let old_label = match &state.old_path {
            Some(p) => p.file_name().and_then(|f| f.to_str()).unwrap_or("base"),
            None => "(None)",
        };
        ui.label(RichText::new(format!("Base: {old_label}")).strong());

        ui.separator();

        // Target (New) Path selection
        if ui.button("📂 Target WZ...").clicked() {
            if let Some(path) = file_or_folder_dialog("Select Target (New) WZ or Folder")
                .add_filter("WZ Archive (*.wz, *.ms)", &["wz", "ms"])
                .pick_file()
            {
                state.set_new_path(path);
            }
        }
        let new_label = match &state.new_path {
            Some(p) => p.file_name().and_then(|f| f.to_str()).unwrap_or("target"),
            None => "(None)",
        };
        ui.label(RichText::new(format!("Target: {new_label}")).strong());

        ui.separator();

        // Options toggles
        ui.checkbox(&mut state.options.compare_assets, "xxHash3 Assets");
        ui.checkbox(&mut state.options.compare_subproperties, "Recurse Props");

        ui.separator();

        // Run button
        let can_run = state.can_run();
        let is_running = state.is_running();

        if is_running {
            ui.spinner();
            ui.label(RichText::new("Comparing WZ trees in background...").italics());
        } else {
            let run_btn = Button::new(RichText::new("▶ Run Diff").strong());
            if ui.add_enabled(can_run, run_btn).clicked() {
                state.start_async_diff();
            }
        }
    });

    if let DiffStatus::Error(err) = &state.status {
        ui.add_space(2.0);
        ui.label(RichText::new(format!("❌ Error: {err}")).color(Color32::from_rgb(255, 100, 100)));
    }
}

/// Render the summary badges and export buttons.
fn render_summary_bar(state: &mut DiffState, s: &DiffSummary, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Summary:").strong());

        badge(
            ui,
            "Total",
            s.total_changes,
            Color32::from_rgb(180, 180, 190),
        );
        badge(
            ui,
            "+ Added",
            s.added_nodes,
            Color32::from_rgb(100, 220, 100),
        );
        badge(
            ui,
            "- Removed",
            s.removed_nodes,
            Color32::from_rgb(240, 90, 90),
        );
        badge(
            ui,
            "~ Modified",
            s.modified_nodes,
            Color32::from_rgb(240, 190, 80),
        );
        badge(
            ui,
            "🖼 Asset Δ",
            s.asset_changes,
            Color32::from_rgb(120, 180, 255),
        );
        badge(
            ui,
            "🔢 Numeric Δ",
            s.numeric_changes,
            Color32::from_rgb(220, 130, 240),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button("📋 Copy Markdown")
                .on_hover_text("Copy formatted Markdown report to clipboard")
                .clicked()
            {
                if let Some(md) = &state.markdown_report {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(md);
                    }
                }
            }

            if ui
                .button("📦 Copy JSON")
                .on_hover_text("Copy pretty JSON diff report to clipboard")
                .clicked()
            {
                if let Some(json) = &state.json_report {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(json);
                    }
                }
            }
        });
    });
}

fn badge(ui: &mut Ui, label: &str, count: usize, color: Color32) {
    ui.label(
        RichText::new(format!("{label}: {count}"))
            .color(color)
            .strong(),
    );
}

/// Render the list of changed nodes and search filters.
fn render_entries_list(state: &mut DiffState, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label("Search:");
        ui.add(TextEdit::singleline(&mut state.filter_text).hint_text("Filter by path/name..."));
    });

    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.kind_filter, None, "All");
        ui.selectable_value(&mut state.kind_filter, Some(DiffKind::Added), "Added");
        ui.selectable_value(&mut state.kind_filter, Some(DiffKind::Removed), "Removed");
        ui.selectable_value(&mut state.kind_filter, Some(DiffKind::Modified), "Modified");
    });

    ui.add_space(4.0);

    // Collect lightweight display tuples to decouple from mutable borrow
    let display_items: Vec<(usize, DiffKind, String)> = state
        .filtered_entries()
        .into_iter()
        .map(|(idx, entry)| (idx, entry.kind, entry.path.clone()))
        .collect();

    let count_text = format!("Showing {} entries", display_items.len());
    ui.label(RichText::new(count_text).small().color(Color32::GRAY));

    ui.separator();

    let mut selected_to_set = None;

    ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (orig_idx, kind, path) in &display_items {
                let is_selected = state.selected_entry_index == Some(*orig_idx);
                let (prefix, color) = match kind {
                    DiffKind::Added => ("[+]", Color32::from_rgb(100, 220, 100)),
                    DiffKind::Removed => ("[-]", Color32::from_rgb(240, 90, 90)),
                    DiffKind::Modified => ("[~]", Color32::from_rgb(240, 190, 80)),
                };

                let label_text = format!("{prefix} {path}");
                let label = SelectableLabel::new(
                    is_selected,
                    RichText::new(label_text).color(color).monospace(),
                );

                if ui.add(label).clicked() {
                    selected_to_set = Some(*orig_idx);
                }
            }
        });

    if let Some(idx) = selected_to_set {
        state.select_entry(idx);
    }
}

/// Detailed inspector pane for the selected DiffEntry.
fn render_entry_inspector(state: &mut DiffState, ui: &mut Ui) {
    let entry = match state.selected_entry() {
        Some(e) => e,
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(
                    RichText::new("Select a changed node from the left list to inspect details.")
                        .italics(),
                );
            });
            return;
        }
    };

    ScrollArea::vertical().show(ui, |ui| {
        ui.heading(format!("Path: {}", entry.path));
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            let (kind_str, color) = match entry.kind {
                DiffKind::Added => ("ADDED", Color32::from_rgb(100, 220, 100)),
                DiffKind::Removed => ("REMOVED", Color32::from_rgb(240, 90, 90)),
                DiffKind::Modified => ("MODIFIED", Color32::from_rgb(240, 190, 80)),
            };
            ui.label(RichText::new(kind_str).color(color).strong());
            ui.label(format!("Node Type: {}", entry.node_type));
            if let Some(old_v) = &entry.old_value {
                ui.label(format!("Old: {old_v}"));
            }
            if let Some(new_v) = &entry.new_value {
                ui.label(format!("New: {new_v}"));
            }
        });

        ui.separator();

        // Value comparison section
        if let Some(val_diff) = &entry.value_diff {
            ui.group(|ui| {
                ui.heading("Property Value Comparison");
                ui.add_space(4.0);

                match val_diff {
                    ValueDiff::Numeric(delta) => {
                        ui.label(RichText::new("Numeric Delta:").strong());
                        ui.monospace(delta.delta_summary());
                    }
                    ValueDiff::Bool { old, new } => {
                        ui.label(format!(
                            "Boolean: {} -> {}",
                            ValueDiff::format_bool(*old),
                            ValueDiff::format_bool(*new)
                        ));
                    }
                    ValueDiff::Text { old, new } => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Old:").color(Color32::from_rgb(240, 90, 90)));
                            ui.monospace(old);
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("New:").color(Color32::from_rgb(100, 220, 100)));
                            ui.monospace(new);
                        });
                    }
                    ValueDiff::Uol { old, new } => {
                        ui.label(format!("UOL Reference: {old} -> {new}"));
                    }
                    ValueDiff::Convex {
                        old_points,
                        new_points,
                    } => {
                        ui.label(format!(
                            "Convex Points: {} -> {} points",
                            old_points.len(),
                            new_points.len()
                        ));
                    }
                    ValueDiff::TypeMismatch {
                        old_type,
                        new_type,
                        old_repr,
                        new_repr,
                    } => {
                        ui.label(
                            RichText::new(format!(
                                "Type Mismatch: {old_type} ({old_repr}) -> {new_type} ({new_repr})"
                            ))
                            .color(Color32::from_rgb(255, 100, 100)),
                        );
                    }
                }
            });
            ui.add_space(8.0);
        }

        // Asset (Canvas / Sound / Blob) comparison section
        if let Some(asset_diff) = &entry.asset_diff {
            ui.group(|ui| {
                ui.heading("Asset Binary Payload Comparison");
                ui.add_space(4.0);

                match asset_diff {
                    AssetDiff::Canvas {
                        old_dimensions,
                        new_dimensions,
                        old_format,
                        new_format,
                        old_hash,
                        new_hash,
                        hash_matched,
                    } => {
                        ui.label(RichText::new("Asset Type: Canvas (Bitmap Sprite)").strong());
                        let match_text = if *hash_matched {
                            "MATCH (Identical)"
                        } else {
                            "DIFFERENT (Modified)"
                        };
                        let match_color = if *hash_matched {
                            Color32::from_rgb(100, 220, 100)
                        } else {
                            Color32::from_rgb(240, 90, 90)
                        };
                        ui.label(
                            RichText::new(format!("Hash Status: {match_text}"))
                                .color(match_color)
                                .strong(),
                        );

                        ui.add_space(4.0);
                        if let (Some((ow, oh)), Some((nw, nh))) = (old_dimensions, new_dimensions) {
                            ui.label(format!("Dimensions: {ow}x{oh} -> {nw}x{nh}"));
                        }
                        if let (Some(of), Some(nf)) = (old_format, new_format) {
                            ui.label(format!("Format: {of} -> {nf}"));
                        }
                        if let (Some(oh), Some(nh)) = (old_hash, new_hash) {
                            ui.label(format!("Old xxHash3: {oh}"));
                            ui.label(format!("New xxHash3: {nh}"));
                        }
                    }
                    AssetDiff::Sound {
                        old_data_len,
                        new_data_len,
                        old_ms,
                        new_ms,
                        old_hash,
                        new_hash,
                        hash_matched,
                    } => {
                        ui.label(RichText::new("Asset Type: Sound (Audio Asset)").strong());
                        let match_text = if *hash_matched {
                            "MATCH (Identical)"
                        } else {
                            "DIFFERENT (Modified)"
                        };
                        let match_color = if *hash_matched {
                            Color32::from_rgb(100, 220, 100)
                        } else {
                            Color32::from_rgb(240, 90, 90)
                        };
                        ui.label(
                            RichText::new(format!("Hash Status: {match_text}"))
                                .color(match_color)
                                .strong(),
                        );

                        ui.add_space(4.0);
                        if let (Some(ol), Some(nl)) = (old_data_len, new_data_len) {
                            ui.label(format!("Data Size: {ol} B -> {nl} B"));
                        }
                        if let (Some(om), Some(nm)) = (old_ms, new_ms) {
                            ui.label(format!("Duration: {om} ms -> {nm} ms"));
                        }
                        if let (Some(oh), Some(nh)) = (old_hash, new_hash) {
                            ui.label(format!("Old xxHash3: {oh}"));
                            ui.label(format!("New xxHash3: {nh}"));
                        }
                    }
                    AssetDiff::Blob {
                        old_len,
                        new_len,
                        old_hash,
                        new_hash,
                        hash_matched,
                    } => {
                        ui.label(RichText::new("Asset Type: Raw Blob Payload").strong());
                        let match_text = if *hash_matched {
                            "MATCH (Identical)"
                        } else {
                            "DIFFERENT (Modified)"
                        };
                        let match_color = if *hash_matched {
                            Color32::from_rgb(100, 220, 100)
                        } else {
                            Color32::from_rgb(240, 90, 90)
                        };
                        ui.label(
                            RichText::new(format!("Hash Status: {match_text}"))
                                .color(match_color)
                                .strong(),
                        );

                        ui.add_space(4.0);
                        if let (Some(ol), Some(nl)) = (old_len, new_len) {
                            ui.label(format!("Size: {ol} B -> {nl} B"));
                        }
                        if let (Some(oh), Some(nh)) = (old_hash, new_hash) {
                            ui.label(format!("Old xxHash3: {oh}"));
                            ui.label(format!("New xxHash3: {nh}"));
                        }
                    }
                }
            });
        }
    });
}

/// Fallback view when no diff has been performed yet.
fn render_empty_state(_state: &DiffState, ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(60.0);
        ui.heading("WZ Diff Comparator Engine");
        ui.add_space(8.0);
        ui.label("Compare two WZ archives or data directories with Rayon parallel tree traversal.");
        ui.label("Detect added, removed, and modified nodes, verify asset xxHash3 hashes, and track numeric deltas.");
        ui.add_space(16.0);
        ui.label(RichText::new("Select Base WZ and Target WZ above, then click '▶ Run Diff' to start.").strong());
    });
}
