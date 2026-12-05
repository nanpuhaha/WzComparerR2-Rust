//! GUI View renderer for the Patcher and RePacker tab.

use eframe::egui::{self, Color32, ProgressBar, RichText, ScrollArea, TextEdit, Ui};
use std::path::PathBuf;

use crate::patcher_state::PatcherState;

/// Renders the Patcher & RePacker desktop interface.
pub fn render_patcher_view(ui: &mut Ui, state: &mut PatcherState) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.heading(RichText::new("MapleStory Patch Analyzer & WZ RePacker").strong());
            ui.label("Apply official .patch files with fast-fail verification, or repack WZ archives.");
            ui.add_space(8.0);

            // 1. Patch File Selection & Target Directory
            ui.group(|ui| {
                ui.label(RichText::new("1. Patch Configuration").strong());

                ui.horizontal(|ui| {
                    ui.label("Patch File (.patch):");
                    let mut path_str = state
                        .patch_path
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if ui.add(TextEdit::singleline(&mut path_str).desired_width(360.0)).changed()
                        && !path_str.trim().is_empty()
                    {
                        state.load_patch(PathBuf::from(path_str));
                    }
                    if ui.button("Browse...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("MapleStory Patch", &["patch"])
                            .pick_file()
                        {
                            state.load_patch(path);
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Target Game Folder:");
                    let mut target_str = state
                        .target_dir
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if ui.add(TextEdit::singleline(&mut target_str).desired_width(360.0)).changed() {
                        state.target_dir = if target_str.trim().is_empty() {
                            None
                        } else {
                            Some(PathBuf::from(target_str))
                        };
                    }
                    if ui.button("Browse Folder...").clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            state.target_dir = Some(folder);
                        }
                    }
                });
            });

            ui.add_space(8.0);

            // 2. Summary Card
            if let Some(summary) = &state.summary {
                ui.group(|ui| {
                    ui.label(RichText::new("2. Patch Metadata").strong());
                    ui.horizontal(|ui| {
                        ui.label(format!("Version: v{} -> v{}", summary.version_from, summary.version_to));
                        ui.separator();
                        ui.label(format!("Total Files: {}", summary.total_entries));
                        ui.separator();
                        ui.colored_label(Color32::from_rgb(100, 200, 255), format!("Modify: {}", summary.modified_count));
                        ui.colored_label(Color32::from_rgb(100, 255, 100), format!("Add: {}", summary.added_count));
                        ui.colored_label(Color32::from_rgb(255, 100, 100), format!("Delete: {}", summary.deleted_count));
                    });

                    if !summary.notice.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(format!("Notice: {}", summary.notice)).italics());
                    }

                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "Old Size: {:.2} MB | New Size: {:.2} MB | Compressed: {:.2} MB ({:.1}%)",
                            summary.old_total_size as f64 / (1024.0 * 1024.0),
                            summary.new_total_size as f64 / (1024.0 * 1024.0),
                            summary.total_compressed_payload_size as f64 / (1024.0 * 1024.0),
                            summary.compression_ratio
                        ));
                    });
                });
                ui.add_space(8.0);
            }

            // 3. Execution & Verification Controls
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    let can_run = state.parsed_patch.is_some() && state.target_dir.is_some() && !state.is_processing;

                    if ui.add_enabled(can_run, egui::Button::new("Verify Pre-Conditions (Fast-Fail)")).clicked() {
                        state.run_pre_check();
                    }

                    let apply_btn = ui.add_enabled(
                        can_run && state.pre_check_result == Some(true),
                        egui::Button::new(RichText::new("Apply Patch").strong()),
                    );
                    if apply_btn.clicked() {
                        state.apply_patch();
                    }

                    if state.is_processing {
                        ui.spinner();
                        ui.label(&state.current_file);
                    }
                });

                if state.is_processing || state.progress > 0.0 {
                    ui.add_space(4.0);
                    ui.add(ProgressBar::new(state.progress).show_percentage());
                }

                if !state.status_message.is_empty() {
                    ui.add_space(4.0);
                    let color = if state.status_message.contains("failed") || state.status_message.contains("Failed") {
                        Color32::from_rgb(255, 100, 100)
                    } else if state.status_message.contains("passed") || state.status_message.contains("successfully") {
                        Color32::from_rgb(100, 255, 100)
                    } else {
                        Color32::LIGHT_GRAY
                    };
                    ui.colored_label(color, &state.status_message);
                }
            });

            ui.add_space(8.0);

            // 4. File Changes Manifest Table
            if let Some(summary) = &state.summary {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("3. File Manifest").strong());
                        ui.separator();
                        ui.label("Filter:");
                        ui.add(TextEdit::singleline(&mut state.filter_text).desired_width(180.0));
                    });

                    ui.add_space(4.0);

                    ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| {
                            egui::Grid::new("patch_manifest_grid")
                                .striped(true)
                                .min_col_width(80.0)
                                .show(ui, |ui| {
                                    ui.strong("Action");
                                    ui.strong("File Path");
                                    ui.strong("Old Size");
                                    ui.strong("New Size");
                                    ui.strong("Delta");
                                    ui.strong("New CRC32");
                                    ui.end_row();

                                    let filter = state.filter_text.to_lowercase();
                                    for entry in &summary.entries {
                                        if !filter.is_empty() && !entry.path.to_lowercase().contains(&filter) {
                                            continue;
                                        }

                                        let action_color = match entry.action.as_str() {
                                            "MODIFY" => Color32::from_rgb(100, 200, 255),
                                            "ADD" => Color32::from_rgb(100, 255, 100),
                                            "DELETE" => Color32::from_rgb(255, 100, 100),
                                            _ => Color32::LIGHT_GRAY,
                                        };

                                        ui.colored_label(action_color, &entry.action);
                                        ui.label(&entry.path);
                                        ui.label(entry.old_size.to_string());
                                        ui.label(entry.new_size.to_string());
                                        let delta_str = if entry.size_delta > 0 {
                                            format!("+{}", entry.size_delta)
                                        } else {
                                            entry.size_delta.to_string()
                                        };
                                        ui.label(delta_str);
                                        ui.label(&entry.new_checksum);
                                        ui.end_row();
                                    }
                                });
                        });
                });
                ui.add_space(8.0);
            }

            // 5. WZ RePacker Panel
            ui.group(|ui| {
                ui.label(RichText::new("4. WZ RePacker (Save / Export)").strong());
                ui.label("Recompile and repack an existing WZ file into standard PKG1 format.");

                ui.horizontal(|ui| {
                    ui.label("Source WZ File:");
                    let mut input_str = state
                        .repack_input
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if ui.add(TextEdit::singleline(&mut input_str).desired_width(320.0)).changed() {
                        state.repack_input = if input_str.trim().is_empty() {
                            None
                        } else {
                            Some(PathBuf::from(input_str))
                        };
                    }
                    if ui.button("Browse...").clicked() {
                        if let Some(f) = rfd::FileDialog::new()
                            .add_filter("WZ File", &["wz"])
                            .pick_file()
                        {
                            state.repack_input = Some(f);
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Output WZ Path:");
                    let mut out_str = state
                        .repack_output
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if ui.add(TextEdit::singleline(&mut out_str).desired_width(320.0)).changed() {
                        state.repack_output = if out_str.trim().is_empty() {
                            None
                        } else {
                            Some(PathBuf::from(out_str))
                        };
                    }
                    if ui.button("Save As...").clicked() {
                        if let Some(f) = rfd::FileDialog::new()
                            .add_filter("WZ File", &["wz"])
                            .save_file()
                        {
                            state.repack_output = Some(f);
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Client Version Key:");
                    ui.add(egui::DragValue::new(&mut state.repack_version).range(1..=9999));

                    if ui.button(RichText::new("RePack & Save").strong()).clicked() {
                        state.repack_wz();
                    }
                });

                if !state.repack_status.is_empty() {
                    ui.add_space(4.0);
                    let color = if state.repack_status.contains("failed") || state.repack_status.contains("Failed") {
                        Color32::from_rgb(255, 100, 100)
                    } else {
                        Color32::from_rgb(100, 255, 100)
                    };
                    ui.colored_label(color, &state.repack_status);
                }
            });
        });
}
