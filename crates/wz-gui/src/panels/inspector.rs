use crate::async_io;
use crate::state::AppState;

/// 고른 마디의 값·그림·설명창과 저장.
pub fn show_node(ui: &mut egui::Ui, state: &mut AppState) {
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
                // 고른 행의 전체 경로로 찾는다. 이름만 보면 `/A/item.img` 를 골라도 루트의
                // `/item.img` 를 읽는다.
                let offset = sel
                    .ends_with(".img")
                    .then(|| tree.find_offset(&sel))
                    .flatten();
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
                                    // 분할 WZ 로 다시 찾지 못한 경우(단일 `Character.wz` 등)에도
                                    // 고른 이미지의 `info` 로 특수 스킬 반지 줄을 붙인다(#226).
                                    let info = node
                                        .object_children()
                                        .iter()
                                        .find(|c| c.name.as_ref() == "info");
                                    let mut lines: Vec<String> = info
                                        .and_then(wz_avatar::special_skill_ring_line)
                                        .into_iter()
                                        .collect();
                                    lines.extend(props.iter().map(|(k, v)| format!("{k}: {v}")));
                                    lines.extend(
                                        info.map(wz_avatar::special_skill_ring_tags)
                                            .unwrap_or_default(),
                                    );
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
                                    let top_attributes: Vec<String> = lines.clone();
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
                                                    ..Default::default()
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
                                        if let Some(out) =
                                            save_dialog(state, "PNG", &["png"], "tooltip.png")
                                        {
                                            let bytes = wz_image::encode_png_rgba8(*w, *h, rgba);
                                            let _ = std::fs::write(out, bytes);
                                        }
                                    }
                                }
                            }

                            ui.separator();
                            save_row(ui, state, &sel, true, &arch, &node, &node);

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
                                        if let Some(out) =
                                            save_dialog(state, "PNG", &["png"], "tooltip.png")
                                        {
                                            let bytes = wz_image::encode_png_rgba8(*w, *h, rgba);
                                            let _ = std::fs::write(out, bytes);
                                        }
                                    }
                                }
                            }
                            ui.separator();
                            save_row(ui, state, &sel, true, &arch, &node, &node);
                        }
                    }
                } else if let Some(inner) = {
                    // 이미지 안 노드(`stand`, `stand/0` …)를 골랐을 때도 저장 버튼을 그린다(#195).
                    // 이미지는 고른 노드나 파일이 바뀔 때만 다시 파싱한다(매 프레임 파싱하지 않게).
                    // 아카이브는 약한 참조로 비교한다: 닫힌 아카이브의 주소를 새 아카이브가 다시 써도
                    // 옛 결과를 쓰지 않는다.
                    let same_archive = |weak: &std::sync::Weak<wz_core::WzArchive>| {
                        weak.upgrade()
                            .is_some_and(|old| std::sync::Arc::ptr_eq(&old, &arch))
                    };
                    match &state.inner_save {
                        Some(cache) if cache.sel == sel && same_archive(&cache.archive) => {
                            cache.target.clone()
                        }
                        _ => {
                            let target =
                                inner_save_target(tree, &arch, &sel).map(std::sync::Arc::new);
                            state.inner_save = Some(crate::state::InnerSaveCache {
                                sel: sel.clone(),
                                archive: std::sync::Arc::downgrade(&arch),
                                target: target.clone(),
                            });
                            target
                        }
                    }
                } {
                    ui.separator();
                    save_row(
                        ui,
                        state,
                        &sel,
                        inner.unique,
                        &arch,
                        &inner.image_root,
                        &inner.node,
                    );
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
}

/// 맵 음악과 소리 경로의 재생·저장.
pub fn show_sound(ui: &mut egui::Ui, state: &mut AppState) {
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
            if let Some(out) = save_dialog(state, "Audio", &["wav", "mp3", "bin"], "sound") {
                match crate::sound_player::save_from_archive(&wz, &path, &out) {
                    Ok(msg) => state.sound_status = msg,
                    Err(e) => state.sound_status = format!("저장 오류: {e}"),
                }
            }
        }
    });
    ui.label(&state.sound_status);
}

/// 맵을 경로나 고른 마디로 열고 맵의 값을 보인다.
pub fn show_map(ui: &mut egui::Ui, state: &mut AppState) {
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
}

/// 스킬 이펙트 하나를 맵 뷰포트에 띄운다.
pub fn show_skill(ui: &mut egui::Ui, state: &mut AppState) {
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
            summon_skill(state);
        }
    });
    if state.skill_view.is_some() {
        ui.label("뷰포트에 스킬 애니메이션을 표시합니다");
    }
}

/// 입력칸에 적힌 스킬 이펙트를 읽어 맵에 띄운다.
pub fn summon_skill(state: &mut AppState) {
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
        state.invalidate_viewport_skill();
        state.skill_time = 0.0;
        state.skill_last = 0.0;
        state.viewport_dirty = true;
    } else {
        // 앞서 띄운 이펙트를 고른 것처럼 남기지 않는다.
        state.skill_view = None;
        state.invalidate_viewport_skill();
        state.viewport_dirty = true;
        state.sound_status = format!("스킬을 찾지 못했습니다: {id}/{ani}");
    }
}

/// 이름표(`String.wz`)를 읽고 고른 것의 글 설명을 보인다.
pub fn show_strings(ui: &mut egui::Ui, state: &mut AppState) {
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
}

/// 고른 노드(`sel`)가 든 파일과 그 안 경로. 데몬에 저장을 맡길 때 쓴다(#195).
///
/// `inner_unique` 는 이미지 안 경로의 조각마다 같은 이름이 하나뿐인지([`descend`]). 디렉터리·이미지나
/// 이미지 안 경로에 같은 이름이 둘 이상이면 `None` 이다. 인스펙터와 가상 경로 연산이 다른 것을 고를 수
/// 있으므로, 그때는 들고 있는 파싱된 노드로 만든다.
fn selected_at(
    state: &AppState,
    sel: &str,
    inner_unique: bool,
) -> Option<(std::path::PathBuf, String)> {
    let (image, _) = split_image_path(sel)?;
    if !inner_unique || !state.tree.as_ref()?.path_is_unambiguous(image) {
        return None;
    }
    state
        .archive_path
        .clone()
        .map(|root| (root, sel.to_owned()))
}

/// 저장 워커에 넘길 노드와 출처.
fn save_source(
    state: &AppState,
    sel: &str,
    inner_unique: bool,
    arch: &std::sync::Arc<wz_core::WzArchive>,
    image_root: &wz_core::image::Node,
    node: &wz_core::image::Node,
) -> crate::app_ops::SaveSource {
    crate::app_ops::SaveSource {
        at: selected_at(state, sel, inner_unique),
        archive: std::sync::Arc::clone(arch),
        archive_path: state.archive_path.clone(),
        image_root: image_root.clone(),
        target: node.clone(),
    }
}

/// 트리 경로를 이미지 경로와 그 안 경로로 나눈다. `/Mob/0100100.img/stand/0` →
/// (`/Mob/0100100.img`, `stand/0`), `/Mob/0100100.img` → (`/Mob/0100100.img`, ``).
/// 이미지(`.img`) 조각이 없으면 `None`.
fn split_image_path(sel: &str) -> Option<(&str, &str)> {
    let mut end = 0;
    for seg in sel.split('/') {
        end += seg.len();
        if seg.ends_with(".img") {
            return Some((&sel[..end], sel[end..].trim_start_matches('/')));
        }
        end += 1;
    }
    None
}

/// 이미지 안에서 고른 노드와 그 이미지.
#[derive(Debug)]
pub(crate) struct InnerTarget {
    image_root: wz_core::image::Node,
    node: wz_core::image::Node,
    /// 이미지 안 경로의 조각마다 같은 이름이 하나뿐이었는지([`descend`]).
    unique: bool,
}

/// 이미지 안 노드(`/Mob/0100100.img/stand`)를 골랐으면 그 노드와 이미지. 이미지 자체나 디렉터리를
/// 골랐으면 `None` 이다. 링크(`_inlink`)는 이미지 전체에서 찾으므로 저장할 때 이미지를 함께 넘긴다.
fn inner_save_target(
    tree: &wz_core::dirtree::DirTree,
    arch: &wz_core::WzArchive,
    sel: &str,
) -> Option<InnerTarget> {
    let (image, inner) = split_image_path(sel)?;
    if inner.is_empty() {
        return None;
    }
    let image_root = arch.parse_image_at(tree.find_offset(image)?).ok()?;
    let (node, unique) = descend(&image_root, inner)?;
    let node = node.clone();
    Some(InnerTarget {
        image_root,
        node,
        unique,
    })
}

/// 이미지 `root` 안의 `inner`(`stand/0`) 노드와, 조각마다 같은 이름이 하나뿐이었는지. 자식은 트리와
/// 같은 [`wz_core::image::Node::node_children`] 로 찾는다. 같은 이름이
/// 여럿이면 가상 경로 연산(`wz-app`)처럼 마지막 것을 고른다.
fn descend<'a>(
    root: &'a wz_core::image::Node,
    inner: &str,
) -> Option<(&'a wz_core::image::Node, bool)> {
    let mut node = root;
    let mut unique = true;
    for seg in inner.split('/').filter(|s| !s.is_empty()) {
        let mut found = node.node_children().filter(|c| &*c.name == seg);
        let first = found.next()?;
        node = match found.last() {
            Some(last) => {
                unique = false;
                last
            }
            None => first,
        };
    }
    Some((node, unique))
}

/// 번호 붙은 자식(`0`, `1` …)이 있어 애니메이션으로 저장할 수 있는 노드인지. 그런 자식이 없으면
/// 애니메이션 저장은 첫 그림 한 장이 된다.
fn has_anim_frames(node: &wz_core::image::Node) -> bool {
    node.object_children()
        .iter()
        .any(|c| c.name.parse::<u32>().is_ok())
}

/// 저장 대화상자. 처음에는 홈 폴더에서, 그 뒤로는 마지막으로 저장한 폴더에서 연다. 지정하지 않으면
/// 운영체제가 마지막에 연 폴더(게임 데이터 폴더일 수 있다)를 기본으로 잡는다(#195).
fn save_dialog(
    state: &AppState,
    filter: &str,
    extensions: &[&str],
    file_name: &str,
) -> Option<std::path::PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .add_filter(filter, extensions)
        .set_file_name(file_name);
    if let Some(dir) = state.save_dir() {
        dialog = dialog.set_directory(dir);
    }
    let out = dialog.save_file()?;
    state.remember_save_dir(&out);
    Some(out)
}

/// 고른 노드의 저장 버튼 줄. `image_root` 는 그 노드가 든 이미지다(이미지를 고르면 `node` 와 같다).
fn save_row(
    ui: &mut egui::Ui,
    state: &AppState,
    sel: &str,
    inner_unique: bool,
    arch: &std::sync::Arc<wz_core::WzArchive>,
    image_root: &wz_core::image::Node,
    node: &wz_core::image::Node,
) {
    let anim = has_anim_frames(node);
    let anim_hint = "번호 붙은 그림이 든 노드(stand·move 등)를 고르면 애니메이션으로 저장합니다";
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                node.first_canvas().is_some(),
                egui::Button::new("Canvas PNG 저장"),
            )
            .clicked()
        {
            save_selected_canvas(state, sel, inner_unique, arch, image_root, node);
        }
        for (as_gif, text) in [(true, "GIF 저장"), (false, "APNG 저장")] {
            if ui
                .add_enabled(anim, egui::Button::new(text))
                .on_disabled_hover_text(anim_hint)
                .clicked()
            {
                save_selected_anim(state, sel, inner_unique, arch, image_root, node, as_gif);
            }
        }
        if ui.button("XML 내보내기").clicked() {
            if let Some(out) = save_dialog(state, "XML", &["xml"], "node.xml") {
                let xml = wz_image::export_node_to_xml(node, Some(arch.source()));
                let _ = std::fs::write(out, xml.as_bytes());
            }
        }
    });
}

/// 고른 노드의 첫 캔버스를 PNG 로 저장한다. `_outlink` 등 링크는 워커가 따라간다
/// (`AppOps::request_canvas_png`).
fn save_selected_canvas(
    state: &AppState,
    sel: &str,
    inner_unique: bool,
    arch: &std::sync::Arc<wz_core::WzArchive>,
    image_root: &wz_core::image::Node,
    node: &wz_core::image::Node,
) {
    if node.first_canvas().is_none() {
        return;
    }
    let Some(out) = save_dialog(state, "PNG", &["png"], "canvas.png") else {
        return;
    };
    state.ops.request_canvas_png(
        save_source(state, sel, inner_unique, arch, image_root, node),
        out,
    );
}

/// 고른 노드의 애니메이션을 저장한다. 파일 대화상자만 UI 스레드에서 열고, 프레임 풀기
/// (`_outlink` 해석 포함)와 인코딩은 워커가 한다(`AppOps::request_anim`).
fn save_selected_anim(
    state: &AppState,
    sel: &str,
    inner_unique: bool,
    arch: &std::sync::Arc<wz_core::WzArchive>,
    image_root: &wz_core::image::Node,
    node: &wz_core::image::Node,
    as_gif: bool,
) {
    let ext = if as_gif { "gif" } else { "png" };
    let default_name = if as_gif { "anim.gif" } else { "anim.apng.png" };
    let Some(out) = save_dialog(
        state,
        if as_gif { "GIF" } else { "APNG" },
        &[ext],
        default_name,
    ) else {
        return;
    };
    state.ops.request_anim(
        save_source(state, sel, inner_unique, arch, image_root, node),
        out,
        as_gif,
    );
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

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::{ImageValue, Node};

    fn named(name: &str, children: Vec<Node>) -> Node {
        let mut inner = Node::new(name);
        inner.children = children;
        let mut node = Node::new(name);
        node.value = Some(ImageValue::Property(std::sync::Arc::new(inner)));
        node
    }

    #[test]
    fn image_paths_split_at_the_image() {
        assert_eq!(
            split_image_path("/Mob/0100100.img/stand/0"),
            Some(("/Mob/0100100.img", "stand/0"))
        );
        assert_eq!(
            split_image_path("/Mob/0100100.img"),
            Some(("/Mob/0100100.img", ""))
        );
        assert_eq!(
            split_image_path("/0100100.img/move"),
            Some(("/0100100.img", "move"))
        );
        assert_eq!(split_image_path("/Mob"), None);
    }

    /// 이미지 안 노드를 트리와 같은 규칙으로 찾고, 같은 이름이 여럿이면 마지막 것과 false 다.
    #[test]
    fn descend_finds_inner_nodes_like_the_tree() {
        let root = named(
            "0100100.img",
            vec![
                named("info", vec![]),
                named("stand", vec![Node::new("0"), Node::new("1")]),
                named("dup", vec![Node::new("a")]),
                named("dup", vec![Node::new("b")]),
            ],
        );
        let (stand, unique) = descend(&root, "stand").unwrap();
        assert_eq!((&*stand.name, unique), ("stand", true));
        assert!(has_anim_frames(stand));
        assert!(
            !has_anim_frames(&root),
            "이미지 자체에는 번호 붙은 자식이 없다"
        );
        let (frame, _) = descend(&root, "stand/1").unwrap();
        assert_eq!(&*frame.name, "1");
        let (dup, unique) = descend(&root, "dup").unwrap();
        assert!(!unique);
        assert_eq!(&*dup.node_children().next().unwrap().name, "b");
        assert!(descend(&root, "missing").is_none());
        let (same, unique) = descend(&root, "").unwrap();
        assert!(std::ptr::eq(same, &root) && unique);
    }

    /// 동작 노드(`move`)를 고르면 저장할 노드는 그 노드이고 애니메이션으로 저장할 수 있다. 이미지를
    /// 고르면 이 경로를 쓰지 않는다(이미지 자체에는 번호 붙은 그림이 없어 한 장이 된다).
    #[test]
    fn inner_nodes_are_save_targets() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("Mob_000.wz");
        let (main, _) = corpus_builder::outlink_mob_pkg1();
        std::fs::write(&pack, main).unwrap();
        let arch = wz_core::WzArchive::open(&pack).unwrap();
        let tree = arch.read_tree().unwrap();

        let target = inner_save_target(&tree, &arch, "/0100100.img/move").unwrap();
        assert_eq!(&*target.node.name, "move");
        // 이미지 루트는 파싱한 이미지 전체다(`_inlink` 를 여기서 찾는다).
        assert!(target
            .image_root
            .object_children()
            .iter()
            .any(|c| &*c.name == "move"));
        assert!(target.unique);
        assert!(has_anim_frames(&target.node));
        assert!(!has_anim_frames(&target.image_root));
        let frame = inner_save_target(&tree, &arch, "/0100100.img/move/0").unwrap();
        assert!(frame.node.first_canvas().is_some());
        assert!(inner_save_target(&tree, &arch, "/0100100.img").is_none());
        assert!(inner_save_target(&tree, &arch, "/0100100.img/nope").is_none());
    }

    /// 이미지 안 노드를 고른 동안에는 이미지를 한 번만 파싱한다: 다음 프레임은 같은 대상을 쓰고,
    /// 다른 노드를 고르면 새로 만든다.
    #[test]
    fn inner_save_target_is_parsed_once_per_selection() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("Mob_000.wz");
        let (main, _) = corpus_builder::outlink_mob_pkg1();
        std::fs::write(&pack, main).unwrap();
        let arch = std::sync::Arc::new(wz_core::WzArchive::open(&pack).unwrap());
        let mut state = AppState {
            tree: Some(arch.read_tree().unwrap()),
            archive_path: Some(pack),
            ..Default::default()
        };
        *state.shared_archive.lock().unwrap() = Some(std::sync::Arc::clone(&arch));
        let ctx = egui::Context::default();
        let frame = |state: &mut AppState| {
            ctx.run_ui(egui::RawInput::default(), |ui| show_node(ui, state))
                .drop_without_applying_deltas();
            let cache = state.inner_save.as_ref().unwrap();
            std::sync::Arc::clone(cache.target.as_ref().unwrap())
        };
        state.selected = Some("/0100100.img/move".into());
        let first = frame(&mut state);
        assert_eq!(&*first.node.name, "move");
        assert!(std::sync::Arc::ptr_eq(&first, &frame(&mut state)));
        state.selected = Some("/0100100.img/move/0".into());
        let other = frame(&mut state);
        assert_eq!(&*other.node.name, "0");
        assert!(!std::sync::Arc::ptr_eq(&first, &other));
    }

    /// 패널 스크롤 안의 맵처럼 휠을 쓰는 곳이 휠 값을 비우면 패널은 움직이지 않는다(#195). 비우지
    /// 않으면 움직인다. 맵 뷰포트·월드맵이 이 방식에 기댄다.
    #[test]
    fn wheel_taken_by_content_does_not_scroll_the_panel() {
        let offset_after_wheel = |take: bool| {
            let ctx = egui::Context::default();
            let mut offset = 0.0;
            for wheel in [false, false, true, false] {
                let pos = egui::pos2(100.0, 50.0);
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if wheel {
                    events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -120.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    });
                }
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 300.0),
                    )),
                    events,
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let out = egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let (_, resp) = ui.allocate_exact_size(
                                    egui::vec2(300.0, 200.0),
                                    egui::Sense::hover(),
                                );
                                if take && resp.hovered() {
                                    ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
                                }
                                ui.allocate_space(egui::vec2(300.0, 2000.0));
                            });
                        offset = out.state.unclamped_offset().y;
                    });
                })
                .drop_without_applying_deltas();
            }
            offset
        };
        assert!(
            offset_after_wheel(false) > 0.0,
            "비우지 않으면 패널이 스크롤된다"
        );
        assert_eq!(offset_after_wheel(true), 0.0);
    }

    /// 저장 대화상자는 마지막으로 저장한 폴더에서 열고, 그 전에는 홈 폴더에서 연다(#195).
    #[test]
    fn save_dialog_starts_outside_the_game_data() {
        let state = AppState::default();
        assert_eq!(state.save_dir(), std::env::home_dir());
        let dir = tempfile::tempdir().unwrap();
        state.remember_save_dir(&dir.path().join("canvas.png"));
        assert_eq!(state.save_dir().as_deref(), Some(dir.path()));
        // 사라진 폴더는 쓰지 않는다.
        state.remember_save_dir(&dir.path().join("gone").join("x.png"));
        assert_eq!(state.save_dir(), std::env::home_dir());
    }
}
