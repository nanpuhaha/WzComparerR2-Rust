use crate::async_io;
use crate::state::AppState;

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    ui.heading("인스펙터");
    if let Some(sel) = state.selected.clone() {
        ui.label(format!("선택: {sel}"));
        if let Some(tree) = &state.tree {
            let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
            if let Some(e) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(name))
            {
                ui.label(format!("타입: {}", e.node_type));
                ui.label(format!("data_len: {}", e.data_len));
                ui.label(format!("cs32: {}", e.cs32));
                ui.label(format!("file_pos: {}", e.file_pos));
                ui.label(format!("offset: {:?}", e.offset));
            }
        }
    } else {
        ui.label("노드를 선택하세요.");
    }

    ui.separator();
    ui.heading("이미지 뷰어");
    if let Some(path) = state.current_image_path.clone() {
        ui.label(format!("이미지: {path}"));
        if let Some(info) = &state.current_image_info {
            ui.label(info);
        }
    } else {
        ui.label("이미지 노드를 선택하세요.");
    }

    // 선택된 노드가 gear item 이면 스탯 표시
    if let Some(sel) = state.selected.clone() {
        if let Some(tree) = &state.tree {
            let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
            if let Some(arch) = state.shared_archive.lock().unwrap().clone() {
                let offset = tree
                    .root
                    .entries
                    .iter()
                    .find(|e| e.name.as_deref() == Some(name) && e.node_type == 4)
                    .and_then(|e| e.offset)
                    .or_else(|| arch.find_entry_offset(&sel));
                if let Some(off) = offset {
                    if let Ok(node) = arch.parse_image_at(off) {
                        let props = wz_db::extract_gear_props(&node);
                        if !props.is_empty() {
                            ui.separator();
                            ui.heading("스탯");
                            for (k, v) in &props {
                                ui.label(format!("{}: {}", k, v));
                            }
                            let sel_key = sel.clone();
                            let tooltip_id = name.trim_end_matches(".img").parse::<i32>().ok();
                            if state.tooltip_for.as_deref() != Some(sel_key.as_str()) {
                                state.tooltip_for = Some(sel_key);
                                let title = state
                                    .string_linker
                                    .as_ref()
                                    .and_then(|linker| {
                                        tooltip_id.and_then(|id| linker.get_by_id(id))
                                    })
                                    .map(|sr| sr.name.clone())
                                    .unwrap_or_else(|| name.to_string());
                                let data_root = state
                                    .data_root
                                    .clone()
                                    .or_else(|| async_io::canvas::find_data_root(None));
                                let gear = tooltip_id
                                    .and_then(wz_avatar::item_id_to_slot)
                                    .zip(tooltip_id)
                                    .and_then(|(slot, id)| {
                                        data_root.as_deref().and_then(|root| {
                                            let potentials: Vec<(i32, i32)> = state
                                                .chara_potentials_input
                                                .split(',')
                                                .filter_map(|part| {
                                                    let (code, level) =
                                                        part.trim().split_once(':')?;
                                                    Some((
                                                        code.trim().parse().ok()?,
                                                        level.trim().parse().ok()?,
                                                    ))
                                                })
                                                .collect();
                                            wz_avatar::build_gear_tooltip_full(
                                                root,
                                                slot,
                                                id,
                                                &title,
                                                &potentials,
                                            )
                                        })
                                    });
                                if let Some(gear) = gear {
                                    state.tooltip_bitmap = data_root.as_deref().and_then(|root| {
                                        wz_avatar::render_gear_tooltip(root, &gear)
                                    });
                                } else {
                                    let lines: Vec<String> =
                                        props.iter().map(|(k, v)| format!("{k}: {v}")).collect();
                                    // 검증된 ItemTooltip 파이프라인으로 렌더한다:
                                    // 서식 파서 → 세로 배치 → 아이콘 확대/합성 → 게임 폰트.
                                    let desc = tooltip_id
                                        .and_then(|id| {
                                            state
                                                .string_linker
                                                .as_ref()
                                                .and_then(|linker| linker.get_by_id(id))
                                        })
                                        .and_then(|sr| sr.desc.clone());
                                    let icon = node.first_canvas().and_then(|png| {
                                        let origin = png
                                            .sub_property
                                            .as_ref()
                                            .and_then(|sub| {
                                                sub.object_children()
                                                    .iter()
                                                    .find(|c| c.name.as_ref() == "origin")
                                            })
                                            .and_then(|c| match &c.value {
                                                Some(wz_core::image::ImageValue::Vector(v)) => {
                                                    Some((v.x, v.y))
                                                }
                                                _ => None,
                                            })
                                            .unwrap_or((0, 0));
                                        wz_image::decode_png_ref_to_rgba(&png, arch.source())
                                            .ok()
                                            .map(|(w, h, rgba)| (w, h, rgba, origin))
                                    });
                                    let top_attributes: Vec<String> =
                                        props.iter().map(|(k, v)| format!("{k}: {v}")).collect();
                                    let bottom_attributes: Vec<String> = Vec::new();
                                    state.tooltip_bitmap = data_root.as_deref().and_then(|root| {
                                        if let (Some((w, h, rgba, origin)), Some(desc)) =
                                            (icon.clone(), desc.as_deref())
                                        {
                                            wz_avatar::render_item_tooltip(
                                                root,
                                                &wz_avatar::ItemTooltipSpec {
                                                    title: &title,
                                                    desc,
                                                    top_attributes: &top_attributes,
                                                    bottom_attributes: &bottom_attributes,
                                                    expire_lines: &[],
                                                    no_revive_lines: &[],
                                                    icon: Some((w, h, rgba)),
                                                    origin,
                                                },
                                            )
                                        } else {
                                            wz_avatar::render_tooltip_bitmap(
                                                root,
                                                &title,
                                                &lines,
                                                icon.map(|(w, h, rgba, _)| (w, h, rgba)),
                                            )
                                        }
                                    });
                                }
                                state.tooltip_texture = None;
                            }
                            if let Some((w, h, rgba)) = &state.tooltip_bitmap {
                                if state.tooltip_texture.is_none() {
                                    let image = egui::ColorImage::from_rgba_unmultiplied(
                                        [*w as usize, *h as usize],
                                        rgba,
                                    );
                                    state.tooltip_texture = Some(ui.ctx().load_texture(
                                        "item_tooltip",
                                        image,
                                        egui::TextureOptions::NEAREST,
                                    ));
                                }
                            }
                            if let Some(texture) = &state.tooltip_texture {
                                ui.separator();
                                ui.label("비트맵 툴팁");
                                ui.image((texture.id(), texture.size_vec2()));
                                if let Some((w, h, rgba)) = &state.tooltip_bitmap {
                                    if ui.button("툴팁 PNG 저장").clicked() {
                                        if let Some(out) = rfd::FileDialog::new()
                                            .add_filter("PNG", &["png"])
                                            .set_file_name("tooltip.png")
                                            .save_file()
                                        {
                                            let bytes = wz_image::encode_png_rgba8(*w, *h, rgba);
                                            let _ = std::fs::write(out, bytes);
                                        }
                                    }
                                }
                            }

                            ui.separator();
                            ui.horizontal(|ui| {
                                if ui.button("Canvas PNG 저장").clicked() {
                                    if let Some(png) = node.first_canvas() {
                                        if let Ok((w, h, rgba)) =
                                            wz_image::decode_png_ref_to_rgba(&png, arch.source())
                                        {
                                            if let Some(out) = rfd::FileDialog::new()
                                                .add_filter("PNG", &["png"])
                                                .set_file_name("canvas.png")
                                                .save_file()
                                            {
                                                let _ = std::fs::write(
                                                    out,
                                                    wz_image::encode_png_rgba8(w, h, &rgba),
                                                );
                                            }
                                        }
                                    }
                                }
                                if ui.button("GIF 저장").clicked() {
                                    save_selected_anim(arch.source(), &node, true);
                                }
                                if ui.button("APNG 저장").clicked() {
                                    save_selected_anim(arch.source(), &node, false);
                                }
                                if ui.button("XML 내보내기").clicked() {
                                    if let Some(out) = rfd::FileDialog::new()
                                        .add_filter("XML", &["xml"])
                                        .set_file_name("node.xml")
                                        .save_file()
                                    {
                                        let xml = wz_image::export_node_to_xml(
                                            &node,
                                            Some(arch.source()),
                                        );
                                        let _ = std::fs::write(out, xml.as_bytes());
                                    }
                                }
                            });

                            // StringLinker 툴팁 자동 표시
                            let id_str = name.trim_end_matches(".img");
                            if let Ok(id) = id_str.parse::<i32>() {
                                if let Some(linker) = &state.string_linker {
                                    if let Some(tooltip) = linker.format_tooltip(id) {
                                        ui.separator();
                                        ui.label("아이템 정보:");
                                        for line in tooltip.lines() {
                                            ui.label(line);
                                        }
                                    }
                                }
                            }
                        } else {
                            if state.tooltip_for.as_deref() != Some(sel.as_str()) {
                                state.tooltip_for = Some(sel.clone());
                                state.tooltip_bitmap =
                                    render_extra_tooltip_bitmap(&node, name, &sel, state, &arch);
                                state.tooltip_texture = None;
                            }
                            if let Some((w, h, rgba)) = &state.tooltip_bitmap {
                                if state.tooltip_texture.is_none() {
                                    let image = egui::ColorImage::from_rgba_unmultiplied(
                                        [*w as usize, *h as usize],
                                        rgba,
                                    );
                                    state.tooltip_texture = Some(ui.ctx().load_texture(
                                        "extra_tooltip",
                                        image,
                                        egui::TextureOptions::NEAREST,
                                    ));
                                }
                            }
                            if let Some(texture) = &state.tooltip_texture {
                                ui.separator();
                                ui.label("비트맵 툴팁");
                                ui.image((texture.id(), texture.size_vec2()));
                                if let Some((w, h, rgba)) = &state.tooltip_bitmap {
                                    if ui.button("툴팁 PNG 저장").clicked() {
                                        if let Some(out) = rfd::FileDialog::new()
                                            .add_filter("PNG", &["png"])
                                            .set_file_name("tooltip.png")
                                            .save_file()
                                        {
                                            let bytes = wz_image::encode_png_rgba8(*w, *h, rgba);
                                            let _ = std::fs::write(out, bytes);
                                        }
                                    }
                                }
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                if ui.button("Canvas PNG 저장").clicked() {
                                    if let Some(png) = node.first_canvas() {
                                        if let Ok((w, h, rgba)) =
                                            wz_image::decode_png_ref_to_rgba(&png, arch.source())
                                        {
                                            if let Some(out) = rfd::FileDialog::new()
                                                .add_filter("PNG", &["png"])
                                                .set_file_name("canvas.png")
                                                .save_file()
                                            {
                                                let _ = std::fs::write(
                                                    out,
                                                    wz_image::encode_png_rgba8(w, h, &rgba),
                                                );
                                            }
                                        }
                                    }
                                }
                                if ui.button("GIF 저장").clicked() {
                                    save_selected_anim(arch.source(), &node, true);
                                }
                                if ui.button("APNG 저장").clicked() {
                                    save_selected_anim(arch.source(), &node, false);
                                }
                                if ui.button("XML 내보내기").clicked() {
                                    if let Some(out) = rfd::FileDialog::new()
                                        .add_filter("XML", &["xml"])
                                        .set_file_name("node.xml")
                                        .save_file()
                                    {
                                        let xml = wz_image::export_node_to_xml(
                                            &node,
                                            Some(arch.source()),
                                        );
                                        let _ = std::fs::write(out, xml.as_bytes());
                                    }
                                }
                            });
                        }
                    }
                }
            }
        }
    }

    // StringLinker 정보 표시 (gear/item/skill/map/mob/npc)
    if let Some(sel) = state.selected.clone() {
        if let Some(tree) = &state.tree {
            let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
            if let Some(e) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(name))
            {
                if e.node_type == 4 {
                    let id_str = name.trim_end_matches(".img");
                    // 숫자 ID 시도
                    if let Ok(id) = id_str.parse::<i32>() {
                        if let Some(linker) = &state.string_linker {
                            if let Some(sr) = linker.get_by_id(id) {
                                ui.separator();
                                ui.heading("StringLinker");
                                if !sr.name.is_empty() {
                                    ui.label(format!("이름: {}", sr.name));
                                }
                                if let Some(desc) = &sr.desc {
                                    if !desc.is_empty() {
                                        ui.label(format!("설명: {}", desc));
                                    }
                                }
                                if let Some(pdesc) = &sr.pdesc {
                                    if !pdesc.is_empty() {
                                        ui.label(format!("pdesc: {}", pdesc));
                                    }
                                }
                                if !sr.skill_h.is_empty() {
                                    ui.label("스킬 H:");
                                    for h in &sr.skill_h {
                                        ui.label(format!("  {}", h));
                                    }
                                }
                            }
                        }
                    }
                    // 문자열 키 시도 (skill ID like "0000012")
                    if let Some(linker) = &state.string_linker {
                        if let Some(sr) = linker.string_skill_str.get(id_str) {
                            ui.separator();
                            ui.heading("StringLinker (str key)");
                            if !sr.name.is_empty() {
                                ui.label(format!("이름: {}", sr.name));
                            }
                            if let Some(desc) = &sr.desc {
                                if !desc.is_empty() {
                                    ui.label(format!("설명: {}", desc));
                                    ui.label(format!(
                                        "요약: {}",
                                        wz_db::parse_skill_summary(desc, 1)
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ui.separator();
    ui.heading("사운드");
    ui.horizontal(|ui| {
        if ui.button("맵 BGM 재생").clicked() {
            match crate::sound_player::play_map_bgm(state) {
                Ok(()) => {}
                Err(e) => state.sound_status = format!("BGM 오류: {e}"),
            }
        }
        if ui.button("정지").clicked() {
            crate::sound_player::stop(state);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Sound 경로:");
        ui.text_edit_singleline(&mut state.sound_path);
        if ui.button("재생").clicked() {
            let Some(wz) = state.archive_path.clone() else {
                state.sound_status = "WZ 파일을 먼저 여세요".into();
                return;
            };
            let path = state.sound_path.clone();
            match crate::sound_player::play_from_archive(state, &wz, &path) {
                Ok(()) => {}
                Err(e) => state.sound_status = format!("재생 오류: {e}"),
            }
        }
        if ui.button("사운드 저장").clicked() {
            let Some(wz) = state.archive_path.clone() else {
                state.sound_status = "WZ 파일을 먼저 여세요".into();
                return;
            };
            let path = state.sound_path.clone();
            if let Some(out) = rfd::FileDialog::new()
                .add_filter("Audio", &["wav", "mp3", "bin"])
                .set_file_name("sound")
                .save_file()
            {
                match crate::sound_player::save_from_archive(&wz, &path, &out) {
                    Ok(msg) => state.sound_status = msg,
                    Err(e) => state.sound_status = format!("저장 오류: {e}"),
                }
            }
        }
    });
    ui.label(&state.sound_status);
    ui.separator();
    ui.heading("맵 (PoC 2.5)");
    ui.horizontal(|ui| {
        ui.label("맵 경로:");
        ui.text_edit_singleline(&mut state.map_path);
        if ui.button("Load Map").clicked() {
            async_io::load_map_by_path(state);
        }
    });
    if ui.button("선택 노드를 맵으로 로드").clicked() {
        async_io::load_map_from_selection(state);
    }
    ui.label(&state.map_status);
    if let Some(m) = &state.current_map {
        ui.label(format!("bgm: {:?}", m.info.bgm));
        ui.label(format!(
            "town/swim/fly: {} / {} / {}",
            m.info.town, m.info.swim, m.info.fly
        ));
        if let Some(vr) = m.info.vrect {
            ui.label(format!("vrect: {:?}", vr));
        }
        ui.label(format!(
            "footholds: {}, portals: {}, life: {}, bg: {}, obj: {}, tile: {}",
            m.footholds.len(),
            m.portals.len(),
            m.life.len(),
            m.backgrounds.len(),
            m.objects.len(),
            m.tiles.len()
        ));
        ui.label(format!("ladders/ropes: {}", m.ladders_ropes.len()));
        if let Some(info) = &m.mini_map {
            ui.label(format!(
                "minimap: {}x{} center=({},{}) mag={}",
                info.width, info.height, info.center_x, info.center_y, info.mag
            ));
        }
    }

    // 미니맵 지역명/맵 이름 (StringLinker)
    if let (Some(id), Some(linker)) = (
        state.current_map.as_ref().and_then(|m| m.info.map_id),
        state.string_linker.as_ref(),
    ) {
        if let Some((street, name)) = linker.map_display_names(id) {
            if !street.is_empty() {
                ui.label(
                    egui::RichText::new(street)
                        .small()
                        .color(egui::Color32::GRAY),
                );
            }
            if !name.is_empty() {
                ui.heading(name);
            }
        }
    }

    ui.separator();
    ui.heading("미니맵");
    crate::panels::minimap_panel::show(ui, state);

    ui.separator();
    ui.heading("월드맵");
    crate::panels::worldmap_panel::show(ui, state);

    ui.separator();
    ui.heading("스킬 미리보기");
    ui.horizontal(|ui| {
        ui.label("Skill ID:");
        ui.text_edit_singleline(&mut state.skill_id_input);
        ui.label("Ani:");
        ui.text_edit_singleline(&mut state.skill_ani_input);
    });
    ui.horizontal(|ui| {
        ui.label("x:");
        ui.add(egui::DragValue::new(&mut state.skill_x));
        ui.label("y:");
        ui.add(egui::DragValue::new(&mut state.skill_y));
        ui.checkbox(&mut state.skill_flip, "flip");
        if ui.button("소환").clicked() {
            let Some(root) = state.data_root.clone() else {
                state.sound_status = "Data 루트 없음".into();
                return;
            };
            let id = state.skill_id_input.trim().parse::<i32>().unwrap_or(0);
            let ani = state.skill_ani_input.trim().to_string();
            if let Some(mut skill) = async_io::map_loader::load_skill_view(&root, id, &ani) {
                skill.x = state.skill_x;
                skill.y = state.skill_y;
                skill.flip = state.skill_flip;
                state.skill_view = Some(skill);
                state.skill_time = 0.0;
                state.skill_last = 0.0;
                state.viewport_dirty = true;
            } else {
                state.sound_status = format!("스킬을 찾지 못했습니다: {id}/{ani}");
            }
        }
    });
    if state.skill_view.is_some() {
        ui.label("뷰포트에 스킬 애니메이션을 표시합니다");
    }

    ui.separator();
    ui.heading("StringLinker (툴팁)");
    ui.label(&state.string_linker_status);
    if ui.button("String.wz 로드").clicked() {
        async_io::load_string_linker(state);
    }
    // 선택된 gear item 의 툴팁 표시
    if let Some(sel) = state.selected.clone() {
        if let Some(tree) = &state.tree {
            let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
            if let Some(e) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(name))
            {
                if e.node_type == 4 {
                    let id_str = name.trim_end_matches(".img");
                    if let Ok(id) = id_str.parse::<i32>() {
                        if let Some(linker) = &state.string_linker {
                            if let Some(tooltip) = linker.format_tooltip(id) {
                                ui.separator();
                                ui.label("툴팁:");
                                for line in tooltip.lines() {
                                    ui.label(line);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ui.separator();
    ui.heading("아바타 (PoC 3.5)");
    crate::panels::avatar_panel::show(ui, state);
}

fn save_selected_anim(
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
    node: &wz_core::image::Node,
    as_gif: bool,
) {
    let mut numbered: Vec<(u32, &wz_core::image::Node)> = node
        .object_children()
        .iter()
        .filter_map(|c| c.name.parse::<u32>().ok().map(|n| (n, c)))
        .collect();
    numbered.sort_by_key(|(n, _)| *n);

    let mut raw_frames = Vec::new();
    for (_, frame) in numbered {
        if let Some(png) = frame.first_canvas() {
            if let Ok((w, h, rgba)) = wz_image::decode_png_ref_to_rgba(&png, source) {
                let delay = frame
                    .object_children()
                    .iter()
                    .find(|c| c.name.as_ref() == "delay")
                    .and_then(|d| match &d.value {
                        Some(wz_core::image::ImageValue::Int(v)) => Some((*v).max(10) as u32),
                        Some(wz_core::image::ImageValue::Short(v)) => Some((*v).max(10) as u32),
                        _ => None,
                    })
                    .unwrap_or(100);
                raw_frames.push((w, h, rgba, delay));
            }
        }
    }
    if raw_frames.is_empty() {
        if let Some(png) = node.first_canvas() {
            if let Ok((w, h, rgba)) = wz_image::decode_png_ref_to_rgba(&png, source) {
                raw_frames.push((w, h, rgba, 100));
            }
        }
    }
    if raw_frames.is_empty() {
        return;
    }

    let ext = if as_gif { "gif" } else { "png" };
    let default_name = if as_gif { "anim.gif" } else { "anim.apng.png" };
    let Some(out) = rfd::FileDialog::new()
        .add_filter(if as_gif { "GIF" } else { "APNG" }, &[ext])
        .set_file_name(default_name)
        .save_file()
    else {
        return;
    };

    let max_w = raw_frames.iter().map(|(w, _, _, _)| *w).max().unwrap_or(1);
    let max_h = raw_frames.iter().map(|(_, h, _, _)| *h).max().unwrap_or(1);
    let normalized: Vec<(Vec<u8>, u32)> = raw_frames
        .iter()
        .map(|(w, h, rgba, delay)| {
            if *w == max_w && *h == max_h {
                (rgba.clone(), *delay)
            } else {
                let mut canvas = vec![0u8; (max_w * max_h * 4) as usize];
                for y in 0..*h as usize {
                    let src_row = &rgba[y * (*w as usize * 4)..(y + 1) * (*w as usize * 4)];
                    let dst_off = y * (max_w as usize * 4);
                    canvas[dst_off..dst_off + src_row.len()].copy_from_slice(src_row);
                }
                (canvas, *delay)
            }
        })
        .collect();
    let anim_frames: Vec<wz_image::AnimFrame<'_>> = normalized
        .iter()
        .map(|(rgba, delay)| wz_image::AnimFrame {
            width: max_w,
            height: max_h,
            rgba: rgba.as_slice(),
            delay_ms: *delay,
        })
        .collect();
    let encoded = if as_gif {
        wz_image::encode_gif_rgba8(max_w, max_h, &anim_frames, 0)
    } else {
        wz_image::encode_apng_rgba8(max_w, max_h, &anim_frames, 0)
    };
    if let Ok(bytes) = encoded {
        let _ = std::fs::write(out, bytes);
    }
}

fn render_extra_tooltip_bitmap(
    node: &wz_core::image::Node,
    name: &str,
    sel: &str,
    state: &AppState,
    arch: &std::sync::Arc<wz_core::WzArchive>,
) -> Option<(u32, u32, Vec<u8>)> {
    let data_root = state.data_root.as_deref()?;
    let mut named = node.clone();
    if named.name.is_empty() {
        named.name = std::sync::Arc::from(name);
    }

    if let Some(mob) = wz_avatar::Mob::create_from_node(&named, &[], &named, None) {
        let linker = state.string_linker.as_ref();
        let mob_name = |id: i32| linker.and_then(|l| l.string_mob.get(&id).map(|e| e.name.clone()));
        let map_name = |id: i32| linker.and_then(|l| l.string_map.get(&id).map(|e| e.name.clone()));
        let tip = wz_avatar::mob_tooltip(&mob, &mob_name, &[], &map_name);
        let icon = named
            .first_canvas()
            .and_then(|p| wz_image::decode_png_ref_to_rgba(&p, arch.source()).ok());
        return wz_avatar::render_mob_tooltip(data_root, &tip, icon);
    }

    if let Some(skill_dir) = wz_avatar::chara_node::child(&named, "skill") {
        if let Some(snode) = skill_dir.object_children().first() {
            if let Ok(sid) = snode.name.parse::<i32>() {
                let base = vec!["skill".to_string(), snode.name.to_string()];
                if let Some(skill) = wz_avatar::Skill::create_from_node(&named, &base, snode) {
                    let sname = state
                        .string_linker
                        .as_ref()
                        .and_then(|l| l.string_skill.get(&sid))
                        .map(|e| e.name.clone())
                        .unwrap_or_else(|| format!("Skill {sid}"));
                    let lines = vec![format!("ID: {sid} / MaxLv: {}", skill.max_level())];
                    let icon = skill
                        .icon
                        .png
                        .as_ref()
                        .and_then(|p| wz_image::decode_png_ref_to_rgba(p, arch.source()).ok());
                    return wz_avatar::render_skill_tooltip(data_root, &sname, &lines, icon);
                }
            }
        }
    }

    if sel.contains("Morph") {
        if let Some(morph) = wz_avatar::Morph::create_from_node(&named) {
            let tip = wz_avatar::morph_tooltip(&morph);
            let icon = named
                .first_canvas()
                .and_then(|p| wz_image::decode_png_ref_to_rgba(&p, arch.source()).ok());
            return wz_avatar::render_morph_tooltip(data_root, &tip, icon);
        }
    }

    None
}
