use crate::async_io;
use crate::state::AppState;

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    ui.heading("Catalog (Item/Skill/Character)");
    ui.separator();

    ui.horizontal(|ui| {
        ui.label("Character body skin:");
        let mut skin = state.avatar_body_skin;
        egui::ComboBox::from_id_salt("char_skin")
            .selected_text(format!("{}", skin))
            .show_ui(ui, |ui| {
                for s in [2000i32, 2001, 2002, 2003, 2004, 2005] {
                    if ui
                        .selectable_value(&mut skin, s, format!("{}", s))
                        .changed()
                    {
                        state.avatar_body_skin = skin;
                    }
                }
            });
        state.avatar_body_skin = skin;
        if ui.button("Apply").clicked() {
            async_io::load_avatar_from_loader(state);
        }
    });

    ui.separator();
    if let Some(linker) = &state.string_linker {
        ui.label(format!("Items: {}", linker.string_item.len()));
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .show(ui, |ui| {
                for (id, sr) in &linker.string_item {
                    ui.label(format!("{} - {}", id, sr.name));
                }
            });
        ui.separator();
        ui.label(format!("Skills: {}", linker.string_skill.len()));
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .show(ui, |ui| {
                for (id, sr) in &linker.string_skill {
                    ui.label(format!("{} - {}", id, sr.name));
                }
            });
    } else {
        ui.label("StringLinker not loaded.");
    }

    ui.separator();
    ui.heading("DB2 데이터 뷰어");
    ui.horizontal(|ui| {
        ui.label("filter:");
        ui.text_edit_singleline(&mut state.db2_filter);
        if ui.button("선택 이미지 로드").clicked() {
            let Some(sel) = state.selected.clone() else {
                state.db2_status = "선택된 노드 없음".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
            let image_name = if name.ends_with(".img") {
                name.to_string()
            } else {
                format!("{name}.img")
            };
            let offset = archive
                .find_entry_offset(&sel)
                .or_else(|| archive.find_entry_offset(&image_name))
                .or_else(|| {
                    state.tree.as_ref().and_then(|t| {
                        t.root
                            .entries
                            .iter()
                            .find(|e| e.name.as_deref() == Some(image_name.as_str()))
                            .and_then(|e| e.offset)
                    })
                });
            let Some(offset) = offset else {
                state.db2_status = format!("엔트리 없음: {image_name}");
                return;
            };
            match archive.parse_image_at(offset) {
                Ok(mut node) => {
                    node.name = std::sync::Arc::from(image_name.as_str());
                    state.db2_rows = wz_db::db2_image_rows(&node);
                    state.db2_status = format!("{} rows", state.db2_rows.len());
                }
                Err(e) => state.db2_status = format!("파싱 실패: {e}"),
            }
        }
        if ui.button("CSV 내보내기").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_file_name("db2_export.csv")
                .save_file()
            {
                let csv = build_db2_csv(state);
                match std::fs::write(&path, csv.as_bytes()) {
                    Ok(()) => state.db2_status = format!("CSV 저장: {}", path.display()),
                    Err(e) => state.db2_status = format!("CSV 저장 실패: {e}"),
                }
            }
        }
        if ui.button("아이콘 전체 PNG 저장").clicked() {
            if let (Some(sel), Some(archive)) = (
                state.selected.clone(),
                state.shared_archive.lock().unwrap().clone(),
            ) {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    let count = save_all_image_pngs(&archive, &sel, &dir);
                    state.db2_status = format!("PNG {count}개 저장: {}", dir.display());
                }
            } else {
                state.db2_status = "먼저 이미지를 선택하세요".into();
            }
        }
    });
    ui.horizontal(|ui| {
        if ui.button("선택 이미지 아이콘 보기").clicked() {
            let Some(sel) = state.selected.clone() else {
                state.db2_status = "선택된 노드 없음".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
            let image_name = if name.ends_with(".img") {
                name.to_string()
            } else {
                format!("{name}.img")
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            let Some(entry) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(image_name.as_str()))
            else {
                state.db2_status = format!("엔트리 없음: {image_name}");
                return;
            };
            let Some(offset) = entry.offset else {
                state.db2_status = "오프셋 없음".into();
                return;
            };
            if let Ok(mut node) = archive.parse_image_at(offset) {
                node.name = std::sync::Arc::from(image_name.as_str());
                let mut icons = Vec::new();
                fn walk(
                    node: &wz_core::image::Node,
                    parent: &str,
                    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
                    icons: &mut Vec<(String, u32, u32, Vec<u8>)>,
                ) {
                    use wz_core::image::ImageValue;
                    let path = if parent.is_empty() {
                        node.name.to_string()
                    } else {
                        format!("{parent}/{}", node.name)
                    };
                    if let Some(ImageValue::Png(png)) = &node.value {
                        if let Ok((w, h, rgba)) = wz_image::decode_png_ref_to_rgba(png, source) {
                            icons.push((path.clone(), w, h, rgba));
                        }
                    }
                    for child in node.object_children() {
                        walk(child, &path, source, icons);
                    }
                }
                walk(&node, "", archive.source(), &mut icons);
                state.db2_icons = icons
                    .into_iter()
                    .map(|(path, w, h, rgba)| {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [w as usize, h as usize],
                            &rgba,
                        );
                        (
                            path,
                            ui.ctx()
                                .load_texture("db2_icon", image, egui::TextureOptions::NEAREST),
                        )
                    })
                    .collect();
                state.db2_status = format!("{} icons", state.db2_icons.len());
            }
        }
    });
    ui.label(&state.db2_status);
    ui.horizontal_wrapped(|ui| {
        for (path, texture) in &state.db2_icons {
            let response = ui.add(
                egui::Image::new(texture)
                    .max_size(egui::vec2(64.0, 64.0))
                    .sense(egui::Sense::hover()),
            );
            response.on_hover_text(path);
        }
    });
    ui.horizontal(|ui| {
        if ui.button("선택 이미지 DB2 Item 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(sel) = state.selected.clone() else {
                state.db2_status = "선택된 노드 없음".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
            let image_name = if name.ends_with(".img") {
                name.to_string()
            } else {
                format!("{name}.img")
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            let Some(entry) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(image_name.as_str()))
            else {
                state.db2_status = format!("엔트리 없음: {image_name}");
                return;
            };
            let Some(offset) = entry.offset else {
                state.db2_status = "오프셋 없음".into();
                return;
            };
            if let Ok(mut node) = archive.parse_image_at(offset) {
                node.name = std::sync::Arc::from(image_name.as_str());
                state.db2_item_rows = wz_db::db2_item_grid_rows(&node, linker);
                state.db2_status = format!("item rows {}", state.db2_item_rows.len());
            }
        }
    });
    if !state.db2_item_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_item_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_item_grid")
                    .striped(true)
                    .num_columns(3)
                    .show(ui, |ui| {
                        ui.strong("id");
                        ui.strong("name");
                        ui.strong("desc");
                        ui.end_row();
                        for row in state.db2_item_rows.iter().take(200) {
                            ui.label(&row.id);
                            ui.label(&row.name);
                            ui.label(row.desc.replace('\n', " "));
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        ui.label("DB2 Item 탭:");
        for dir in ["Cash", "Consume", "Etc", "Install", "Pet", "Special"] {
            if ui.button(dir).clicked() {
                let Some(root) = state.data_root.clone() else {
                    state.db2_status = "Data 루트 없음".into();
                    return;
                };
                let Some(archive_path) = state.archive_path.clone() else {
                    state.db2_status = "아카이브 경로 없음".into();
                    return;
                };
                let string_wz = archive_path
                    .parent()
                    .map(|p| p.join("String/String_000.wz"))
                    .filter(|p| p.exists())
                    .unwrap_or_else(|| root.join("String/String_000.wz"));
                let image = wz_db::db2_item_tab_string_image(&string_wz, dir);
                if image.is_none() && dir != "Special" {
                    state.db2_status = format!("String/{dir}.img 없음");
                    return;
                }
                state.db2_item_tab_rows = wz_db::db2_item_tab_rows(&root, dir, image.as_ref());
                state.db2_item_tab = dir.to_string();
                state.db2_status = format!("item tab {dir} rows {}", state.db2_item_tab_rows.len());
            }
        }
    });
    if !state.db2_item_tab_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_item_tab_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_item_tab_grid")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        ui.strong("id");
                        ui.strong("name");
                        ui.strong("desc");
                        ui.strong("icon");
                        ui.end_row();
                        for row in state.db2_item_tab_rows.iter().take(200) {
                            ui.label(&row.id);
                            ui.label(&row.name);
                            ui.label(row.desc.replace('\n', " "));
                            ui.label(if row.has_icon { "Y" } else { "" });
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 Map 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            state.db2_map_rows = wz_db::db2_map_grid_rows(&archive, tree, linker);
            state.db2_status = format!("map rows {}", state.db2_map_rows.len());
        }
    });
    if !state.db2_map_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_map_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_map_grid")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        ui.strong("id");
                        ui.strong("street");
                        ui.strong("map");
                        ui.strong("mini");
                        ui.strong("link");
                        ui.end_row();
                        for row in state.db2_map_rows.iter().take(200) {
                            ui.label(&row.id);
                            ui.label(&row.street_name);
                            ui.label(&row.map_name);
                            ui.label(if row.has_minimap { "Y" } else { "" });
                            ui.label(row.link.map(|v| v.to_string()).unwrap_or_default());
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 Mob 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            state.db2_mob_rows = wz_db::db2_mob_grid_rows(&archive, tree, linker);
            state.db2_status = format!("mob rows {}", state.db2_mob_rows.len());
        }
    });
    if !state.db2_mob_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_mob_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_mob_grid")
                    .striped(true)
                    .num_columns(8)
                    .show(ui, |ui| {
                        for label in ["id", "name", "stand", "fly", "move", "hit", "die", "link"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in state.db2_mob_rows.iter().take(200) {
                            let flag = |v: bool| if v { "Y" } else { "" };
                            ui.label(&row.id);
                            ui.label(&row.name);
                            ui.label(flag(row.has_stand));
                            ui.label(flag(row.has_fly));
                            ui.label(flag(row.has_move));
                            ui.label(flag(row.has_hit));
                            ui.label(flag(row.has_die));
                            ui.label(row.link.map(|v| v.to_string()).unwrap_or_default());
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 Skill 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            state.db2_skill_rows = wz_db::db2_skill_grid_rows(&archive, tree, linker);
            state.db2_status = format!("skill rows {}", state.db2_skill_rows.len());
        }
    });
    if !state.db2_skill_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_skill_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_skill_grid")
                    .striped(true)
                    .num_columns(6)
                    .show(ui, |ui| {
                        for label in ["id", "type", "book", "name", "icon", "h"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in state.db2_skill_rows.iter().take(200) {
                            ui.label(&row.id);
                            ui.label(&row.row_type);
                            ui.label(&row.book);
                            ui.label(&row.name);
                            ui.label(if row.has_icon { "Y" } else { "" });
                            ui.label(row.h_count.to_string());
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 NPC 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            state.db2_npc_rows = wz_db::db2_npc_grid_rows(&archive, tree, linker);
            state.db2_status = format!("npc rows {}", state.db2_npc_rows.len());
        }
    });
    if !state.db2_npc_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_npc_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_npc_grid")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        for label in ["id", "name", "stand", "default", "link"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in state.db2_npc_rows.iter().take(200) {
                            let flag = |v: bool| if v { "Y" } else { "" };
                            ui.label(&row.id);
                            ui.label(&row.name);
                            ui.label(flag(row.has_stand_0));
                            ui.label(flag(row.has_default_0));
                            ui.label(row.link.map(|v| v.to_string()).unwrap_or_default());
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 Reactor 그리드").clicked() {
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            state.db2_reactor_rows = wz_db::db2_reactor_grid_rows(&archive, tree);
            state.db2_status = format!("reactor rows {}", state.db2_reactor_rows.len());
        }
    });
    if !state.db2_reactor_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_reactor_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_reactor_grid")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        for label in ["id", "icon", "info", "link"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in state.db2_reactor_rows.iter().take(200) {
                            let flag = |v: bool| if v { "Y" } else { "" };
                            ui.label(&row.id);
                            ui.label(flag(row.has_icon));
                            ui.label(flag(row.has_info));
                            ui.label(row.link.map(|v| v.to_string()).unwrap_or_default());
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 Music 그리드").clicked() {
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            let root_name = state
                .archive_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Sound.wz")
                .to_string();
            state.db2_music_rows = wz_db::db2_music_grid_rows(&archive, tree, &root_name);
            state.db2_status = format!("music rows {}", state.db2_music_rows.len());
        }
    });
    if !state.db2_music_rows.is_empty() {
        let filter_lc = state.db2_filter.to_ascii_lowercase();
        let rows: Vec<wz_db::Db2MusicRow> = state
            .db2_music_rows
            .iter()
            .filter(|r| filter_lc.is_empty() || r.path.to_ascii_lowercase().contains(&filter_lc))
            .take(200)
            .cloned()
            .collect();
        egui::ScrollArea::vertical()
            .id_salt("db2_music_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_music_grid")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        ui.strong("play");
                        ui.strong("path");
                        ui.strong("bytes");
                        ui.strong("ms");
                        ui.end_row();
                        for row in rows {
                            if ui.small_button("▶").clicked() {
                                if let Some(wz) = state.archive_path.clone() {
                                    match crate::sound_player::play_from_archive(
                                        state, &wz, &row.path,
                                    ) {
                                        Ok(()) => {
                                            state.db2_status = format!("재생: {}", row.path);
                                        }
                                        Err(e) => {
                                            state.db2_status = format!("재생 오류: {e}");
                                        }
                                    }
                                }
                            }
                            ui.label(&row.path);
                            ui.label(row.data_len.to_string());
                            ui.label(row.duration_ms.to_string());
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 DamageSkin 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            state.db2_damage_skin_rows = wz_db::db2_damage_skin_rows(&archive, tree, linker);
            state.db2_status = format!("damage skin rows {}", state.db2_damage_skin_rows.len());
        }
    });
    if !state.db2_damage_skin_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_damage_skin_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_damage_skin_grid")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        for label in ["id", "name", "icon", "sample"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in state.db2_damage_skin_rows.iter().take(200) {
                            ui.label(&row.id);
                            ui.label(&row.name);
                            ui.label(row.icon_image.as_deref().unwrap_or(""));
                            ui.label(if row.has_sample { "Y" } else { "" });
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 Morph 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            let Some(root) = state.data_root.clone() else {
                state.db2_status = "Data 루트 없음".into();
                return;
            };
            let Ok(morph_archive) = wz_core::WzArchive::open(root.join("Morph/Morph_000.wz"))
            else {
                state.db2_status = "Morph_000.wz 없음".into();
                return;
            };
            let Ok(morph_tree) = morph_archive.read_tree() else {
                state.db2_status = "Morph 트리 파싱 실패".into();
                return;
            };
            state.db2_morph_rows =
                wz_db::db2_morph_grid_rows(&archive, tree, &morph_archive, &morph_tree, linker);
            state.db2_status = format!("morph rows {}", state.db2_morph_rows.len());
        }
    });
    if !state.db2_morph_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_morph_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_morph_grid")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        for label in ["id", "name", "morph", "icon", "walk"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in state.db2_morph_rows.iter().take(200) {
                            ui.label(&row.id);
                            ui.label(&row.name);
                            ui.label(&row.morph_id);
                            ui.label(if row.has_icon { "Y" } else { "" });
                            ui.label(if row.has_morph { "Y" } else { "" });
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 TamingMob 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            state.db2_taming_mob_rows = wz_db::db2_taming_mob_grid_rows(&archive, tree, linker);
            state.db2_status = format!("taming mob rows {}", state.db2_taming_mob_rows.len());
        }
    });
    if !state.db2_taming_mob_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_taming_mob_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_taming_mob_grid")
                    .striped(true)
                    .num_columns(6)
                    .show(ui, |ui| {
                        for label in ["id", "name", "level", "job", "tuc", "islot"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in state.db2_taming_mob_rows.iter().take(200) {
                            ui.label(&row.id);
                            ui.label(&row.name);
                            ui.label(row.req_level.to_string());
                            ui.label(row.req_job.to_string());
                            ui.label(row.tuc.to_string());
                            ui.label(&row.islot);
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("현재 WZ DB2 Character 그리드").clicked() {
            let Some(linker) = state.string_linker.as_ref() else {
                state.db2_status = "StringLinker를 먼저 로드하세요".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            state.db2_character_rows = wz_db::db2_character_grid_rows(&archive, tree, linker);
            state.db2_status = format!("character rows {}", state.db2_character_rows.len());
        }
    });
    if !state.db2_character_rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("db2_character_grid_scroll")
            .max_height(200.0)
            .show(ui, |ui| {
                egui::Grid::new("db2_character_grid")
                    .striped(true)
                    .num_columns(11)
                    .show(ui, |ui| {
                        for label in [
                            "id", "name", "lvl", "job", "tuc", "islot", "STR", "DEX", "INT", "LUK",
                            "PAD",
                        ] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in state.db2_character_rows.iter().take(200) {
                            ui.label(&row.id);
                            ui.label(&row.name);
                            ui.label(row.req_level.to_string());
                            ui.label(row.req_job.to_string());
                            ui.label(row.tuc.to_string());
                            ui.label(&row.islot);
                            ui.label(row.inc_str.to_string());
                            ui.label(row.inc_dex.to_string());
                            ui.label(row.inc_int.to_string());
                            ui.label(row.inc_luk.to_string());
                            ui.label(row.inc_pad.to_string());
                            ui.end_row();
                        }
                    });
            });
    }
    ui.horizontal(|ui| {
        if ui.button("선택 이미지 DB2 전체 화면 뷰어").clicked() {
            let Some(sel) = state.selected.clone() else {
                state.db2_status = "선택된 노드 없음".into();
                return;
            };
            let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
                state.db2_status = "아카이브 없음".into();
                return;
            };
            let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
            let image_name = if name.ends_with(".img") {
                name.to_string()
            } else {
                format!("{name}.img")
            };
            let Some(tree) = &state.tree else {
                state.db2_status = "트리 없음".into();
                return;
            };
            let Some(entry) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(image_name.as_str()))
            else {
                state.db2_status = format!("엔트리 없음: {image_name}");
                return;
            };
            let Some(offset) = entry.offset else {
                state.db2_status = "오프셋 없음".into();
                return;
            };
            let Ok(node) = archive.parse_image_at(offset) else {
                state.db2_status = "이미지 파싱 실패".into();
                return;
            };
            fn largest(node: &wz_core::image::Node) -> Option<wz_core::image::PngRef> {
                let mut best = node.first_canvas();
                fn walk(n: &wz_core::image::Node, best: &mut Option<wz_core::image::PngRef>) {
                    if let Some(wz_core::image::ImageValue::Png(p)) = &n.value {
                        let area = p.width.max(0) as i64 * p.height.max(0) as i64;
                        let prev = best
                            .as_ref()
                            .map(|b| b.width.max(0) as i64 * b.height.max(0) as i64)
                            .unwrap_or(-1);
                        if area > prev {
                            *best = Some(p.clone());
                        }
                    }
                    for child in n.object_children() {
                        walk(child, best);
                    }
                }
                walk(node, &mut best);
                best
            }
            let Some(png) = largest(&node) else {
                state.db2_status = "Canvas 없음".into();
                return;
            };
            match wz_image::decode_png_ref_to_rgba(&png, archive.source()) {
                Ok((w, h, rgba)) => {
                    let image =
                        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                    state.db2_viewer_texture = Some(ui.ctx().load_texture(
                        "db2_full_image",
                        image,
                        egui::TextureOptions::NEAREST,
                    ));
                    state.db2_viewer_label = format!("{image_name} (largest canvas {w}x{h})");
                    state.db2_viewer_zoom = 1.0;
                    state.db2_viewer_open = true;
                    state.db2_status = format!("viewer: {w}x{h}");
                }
                Err(e) => state.db2_status = format!("Canvas 디코딩 실패: {e}"),
            }
        }
    });
    if state.db2_viewer_open {
        let mut open = state.db2_viewer_open;
        egui::Window::new("DB2 이미지 뷰어")
            .open(&mut open)
            .default_size([900.0, 700.0])
            .resizable(true)
            .show(ui.ctx(), |ui| {
                ui.label(&state.db2_viewer_label);
                ui.horizontal(|ui| {
                    ui.label("zoom:");
                    ui.add(egui::Slider::new(&mut state.db2_viewer_zoom, 0.1..=8.0));
                    if ui.button("100%").clicked() {
                        state.db2_viewer_zoom = 1.0;
                    }
                });
                if let Some(texture) = &state.db2_viewer_texture {
                    let size = texture.size_vec2() * state.db2_viewer_zoom;
                    egui::ScrollArea::both()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add(egui::Image::new(texture).fit_to_exact_size(size));
                        });
                }
            });
        state.db2_viewer_open = open;
    }
    let filter_lc = state.db2_filter.to_ascii_lowercase();
    let rows: Vec<&wz_db::Db2Row> = state
        .db2_rows
        .iter()
        .filter(|r| {
            filter_lc.is_empty()
                || r.path.to_ascii_lowercase().contains(&filter_lc)
                || r.value.to_ascii_lowercase().contains(&filter_lc)
        })
        .take(200)
        .collect();
    egui::ScrollArea::vertical()
        .max_height(240.0)
        .show(ui, |ui| {
            egui::Grid::new("db2_grid")
                .striped(true)
                .num_columns(4)
                .show(ui, |ui| {
                    ui.strong("path");
                    ui.strong("type");
                    ui.strong("value");
                    ui.strong("copy");
                    ui.end_row();
                    for row in rows {
                        ui.label(&row.path);
                        ui.label(&row.node_type);
                        ui.label(&row.value);
                        if ui.small_button("복사").clicked() {
                            ui.ctx().copy_text(format!("{}\t{}", row.path, row.value));
                        }
                        ui.end_row();
                    }
                });
        });
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn build_db2_csv(state: &AppState) -> String {
    let mut out = String::new();
    if !state.db2_rows.is_empty() {
        out.push_str("path,type,value\n");
        for r in &state.db2_rows {
            out.push_str(&format!(
                "{},{},{}\n",
                csv_escape(&r.path),
                csv_escape(&r.node_type),
                csv_escape(&r.value)
            ));
        }
    } else if !state.db2_item_rows.is_empty() {
        out.push_str("id,name,desc\n");
        for r in &state.db2_item_rows {
            out.push_str(&format!(
                "{},{},{}\n",
                csv_escape(&r.id),
                csv_escape(&r.name),
                csv_escape(&r.desc)
            ));
        }
    } else if !state.db2_mob_rows.is_empty() {
        out.push_str("id,name,link\n");
        for r in &state.db2_mob_rows {
            out.push_str(&format!(
                "{},{},{}\n",
                csv_escape(&r.id),
                csv_escape(&r.name),
                csv_escape(&r.link.map(|v| v.to_string()).unwrap_or_default())
            ));
        }
    } else if !state.db2_skill_rows.is_empty() {
        out.push_str("id,name,desc\n");
        for r in &state.db2_skill_rows {
            out.push_str(&format!(
                "{},{},{}\n",
                csv_escape(&r.id),
                csv_escape(&r.name),
                csv_escape(&r.desc)
            ));
        }
    } else if !state.db2_map_rows.is_empty() {
        out.push_str("id,street,map_name\n");
        for r in &state.db2_map_rows {
            out.push_str(&format!(
                "{},{},{}\n",
                csv_escape(&r.id),
                csv_escape(&r.street_name),
                csv_escape(&r.map_name)
            ));
        }
    } else if !state.db2_music_rows.is_empty() {
        out.push_str("path,data_len,duration_ms\n");
        for r in &state.db2_music_rows {
            out.push_str(&format!(
                "{},{},{}\n",
                csv_escape(&r.path),
                r.data_len,
                r.duration_ms
            ));
        }
    }
    out
}

fn save_all_image_pngs(
    archive: &std::sync::Arc<wz_core::WzArchive>,
    sel: &str,
    dir: &std::path::Path,
) -> usize {
    let img_path = if let Some(pos) = sel.find(".img") {
        &sel[..pos + 4]
    } else {
        sel
    };
    let Some(off) = archive.find_entry_offset(img_path) else {
        return 0;
    };
    let Ok(root) = archive.parse_image_at(off) else {
        return 0;
    };
    fn walk(
        n: &wz_core::image::Node,
        prefix: &str,
        src: &std::sync::Arc<dyn wz_pool::ByteSource>,
        dir: &std::path::Path,
        saved: &mut usize,
    ) {
        let cur = if prefix.is_empty() {
            n.name.to_string()
        } else {
            format!("{prefix}_{}", n.name)
        };
        if let Some(wz_core::image::ImageValue::Png(p)) = &n.value {
            if let Ok((w, h, rgba)) = wz_image::decode_png_ref_to_rgba(p, src) {
                let safe = cur.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
                let out = dir.join(format!("{safe}.png"));
                if std::fs::write(out, wz_image::encode_png_rgba8(w, h, &rgba)).is_ok() {
                    *saved += 1;
                }
            }
        }
        for ch in n.object_children() {
            walk(ch, &cur, src, dir, saved);
        }
    }
    let mut saved = 0usize;
    walk(&root, "", archive.source(), dir, &mut saved);
    saved
}
