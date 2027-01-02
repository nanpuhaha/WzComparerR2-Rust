//! 월드맵 패널 (`UIWorldMap.cs`, `WorldMapArea.OnDraw`).
//!
//! 원본과 같은 계산:
//! - `baseOrigin`(CMS WorldMap177 넘침 보정 포함)
//! - 스팟 `Origin = -spot + texture.origin`, pre-BB 는 베이스 이미지 원점 가산
//! - `QuestLimit` 누적 상태(숨김/닫힘/이미지 타입 교체)
//! - `Fog` 0..=선택, 현재 위치 마커, z 정렬
//! - 링크는 **마우스가 링크 이미지의 알파 영역 위에 있을 때만** 그려진다
//!   (원본 `HitMap` 동작). 툴팁 히트테스트는 그려진 순서의 역순.
//!
//! 원본과 다른 점(문서화):
//! - 맵 영역은 원본 640x480 고정. 패널 폭이 좁으면 **표시만** 축소하고
//!   좌표 계산/히트테스트는 640x480 논리 좌표로 한다.
//! - 확대/이동(`WorldMapViewState`)은 추가 기능. 기본값(1.0/0)이면 원본과 같다.
//! - 비트맵 폰트/툴팁 프레임/닫기 버튼 등 WinForms 크롬은 그리지 않는다.

use crate::state::{AppState, WorldMapTextures};
use wz_db::map_ui::{
    alpha_hit, worldmap_base_origin, worldmap_base_override, worldmap_current_spot,
    worldmap_fog_draw_count, worldmap_item_origin, worldmap_resolved_spot_type,
    worldmap_spot_states, RectF, WorldMapViewState, WORLDMAP_AREA_POS,
};

/// 원본 `WorldMapArea` 크기.
pub const WORLDMAP_AREA: (f32, f32) = (640.0, 480.0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Spot(usize),
    Link(usize),
}

struct DrawItem<'a> {
    texture: &'a egui::TextureHandle,
    size: (u32, u32),
    pos: (f32, f32),
    z: i32,
    target: Option<Target>,
}

/// 보이는 월드맵을 읽은 데이터 폴더. 캐릭터나 스킬은 다른 폴더에서 올렸을 수 있다.
fn shown_root(state: &AppState) -> Option<std::path::PathBuf> {
    let root = state.worldmap_root.as_ref();
    root.or(state.data_root.as_ref()).cloned()
}

/// 월드맵에서 고른 맵을 월드맵과 같은 데이터 폴더에서 연다. 맵 파일을 열어 두지 않아도 된다.
fn go_to(state: &mut AppState, map_id: i32) {
    state.map_path = format!("{map_id:09}.img");
    state.worldmap_current_map = Some(map_id);
    match shown_root(state) {
        Some(root) => crate::async_io::open_map(state, root, map_id),
        None => crate::async_io::load_map_by_path(state),
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    ui.horizontal(|ui| {
        if ui.button("목록 새로고침").clicked() {
            if let Some(root) = state.data_root.clone() {
                state.worldmap_list = crate::worldmap::list_worldmaps(&root);
                if state.worldmap_selected.is_empty() {
                    state.worldmap_selected =
                        state.worldmap_list.first().cloned().unwrap_or_default();
                }
            }
        }
        egui::ComboBox::from_id_salt("worldmap_select")
            .selected_text(&state.worldmap_selected)
            .show_ui(ui, |ui| {
                let list = state.worldmap_list.clone();
                for name in list {
                    ui.selectable_value(&mut state.worldmap_selected, name.clone(), name);
                }
            });
        if ui.button("불러오기").clicked() {
            load_selected(state, state.data_root.clone());
        }
        let has_parent = state
            .worldmap_view
            .as_ref()
            .and_then(|view| view.parent_map.clone());
        if ui
            .add_enabled(has_parent.is_some(), egui::Button::new("위로"))
            .on_hover_text("parentMap 으로 이동")
            .clicked()
        {
            if let Some(parent) = has_parent {
                state.worldmap_selected = parent;
                load_selected(state, shown_root(state));
            }
        }
        if ui
            .button("현재 맵")
            .on_hover_text("현재 맵을 담은 월드맵으로 이동 (가장 깊은 parent)")
            .clicked()
        {
            let root = state.map_root.clone().or_else(|| state.data_root.clone());
            if let (Some(root), Some(map_id)) = (root, state.worldmap_current_map) {
                if let Some(name) =
                    crate::async_io::map_loader::find_worldmap_for_map(&root, map_id)
                {
                    state.worldmap_selected = name;
                    load_selected(state, Some(root));
                } else {
                    state.worldmap_status = format!("맵 {map_id} 을(를) 담은 월드맵 없음");
                }
            }
        }
    });

    let Some(view) = state.worldmap_view.clone() else {
        ui.label(&state.worldmap_status);
        return;
    };
    ui.label(&state.worldmap_status);

    // Quest / Fog 선택 (원본 ComboBox: 항목들 + 마지막 "(none)", 기본 0).
    ui.horizontal(|ui| {
        ui.label("Quest:");
        let current = if state.worldmap_quest_selected < 0 {
            "없음".to_string()
        } else {
            view.quests
                .get(state.worldmap_quest_selected as usize)
                .map(|q| q.selector_label())
                .unwrap_or_else(|| "없음".into())
        };
        egui::ComboBox::from_id_salt("worldmap_quest")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (i, quest) in view.quests.iter().enumerate() {
                    ui.selectable_value(&mut state.worldmap_quest_selected, i as i32, &quest.name);
                }
                ui.selectable_value(&mut state.worldmap_quest_selected, -1, "없음");
            });
        ui.label("Fog:");
        let fog_current = if state.worldmap_fog_selected < 0 {
            "없음".to_string()
        } else {
            view.fogs
                .get(state.worldmap_fog_selected as usize)
                .map(|f| f.selector_label())
                .unwrap_or_else(|| "없음".into())
        };
        egui::ComboBox::from_id_salt("worldmap_fog")
            .selected_text(fog_current)
            .show_ui(ui, |ui| {
                for (i, fog) in view.fogs.iter().enumerate() {
                    ui.selectable_value(&mut state.worldmap_fog_selected, i as i32, &fog.name);
                }
                ui.selectable_value(&mut state.worldmap_fog_selected, -1, "없음");
            });
    });

    ui.horizontal(|ui| {
        ui.label(format!(
            "{} ({}) / spots {} / links {} / base {:?}",
            view.display_name,
            view.name,
            view.spots.len(),
            view.links.len(),
            view.base.as_ref().map(|b| (b.width, b.height, b.origin))
        ));
        if ui
            .button("줌 초기화")
            .on_hover_text("Ctrl+휠 줌, 드래그 이동")
            .clicked()
        {
            state.worldmap_view_state.reset();
        }
    });

    if state.worldmap_textures.is_none() {
        state.worldmap_textures = Some(build_textures(ui.ctx(), &view));
    }
    let Some(textures) = state.worldmap_textures.take() else {
        return;
    };

    // 표시 배율: 논리 640x480 → 패널 폭.
    let display_scale = (ui.available_width() / WORLDMAP_AREA.0).clamp(0.3, 1.0);
    let display_size = egui::vec2(
        WORLDMAP_AREA.0 * display_scale,
        WORLDMAP_AREA.1 * display_scale,
    );
    // 창 배경(#114): 원본처럼 늘리지 않고 그리고, 맵 영역은 그 안 (7, 44) 에 둔다.
    let (rect, response) = match (&textures.border, view.border.as_ref()) {
        (Some(border), Some(raw)) => {
            let area_pos = egui::vec2(WORLDMAP_AREA_POS.0 as f32, WORLDMAP_AREA_POS.1 as f32);
            let logical = egui::vec2(raw.width as f32, raw.height as f32)
                .max(area_pos + egui::vec2(WORLDMAP_AREA.0, WORLDMAP_AREA.1));
            let (window, _) = ui.allocate_exact_size(logical * display_scale, egui::Sense::hover());
            ui.painter_at(window).image(
                border.id(),
                egui::Rect::from_min_size(
                    window.min,
                    egui::vec2(raw.width as f32, raw.height as f32) * display_scale,
                ),
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            // 입력(호버·클릭·드래그)은 맵 영역에서만 받는다. 테두리·제목 줄 위에서 잘린 스팟이
            // 눌리지 않게 한다.
            let area =
                egui::Rect::from_min_size(window.min + area_pos * display_scale, display_size);
            let response = ui.interact(
                area,
                ui.scope_id().with("worldmap_area"),
                egui::Sense::click_and_drag(),
            );
            (area, response)
        }
        _ => ui.allocate_exact_size(display_size, egui::Sense::click_and_drag()),
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(200));
    state.worldmap_area = WORLDMAP_AREA;

    let to_screen = |p: (f32, f32)| rect.min + egui::vec2(p.0 * display_scale, p.1 * display_scale);
    let to_logical = |pos: egui::Pos2| {
        (
            (pos.x - rect.min.x) / display_scale,
            (pos.y - rect.min.y) / display_scale,
        )
    };

    // ── 입력: 휠 줌 / 드래그 팬 ──
    let pointer = response.hover_pos();
    if response.hovered() {
        // 휠은 줌에 쓰고 비워 두어 이 패널을 감싼 스크롤(#195)이 함께 움직이지 않게 한다.
        let scroll = ui
            .ctx()
            .input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta).y);
        if scroll.abs() > 0.0 {
            if let Some(pos) = pointer {
                let cursor = to_logical(pos);
                let logical_cursor = (cursor.0, cursor.1);
                let zoom =
                    (state.worldmap_view_state.zoom * (1.0 + scroll * 0.002)).clamp(0.5, 4.0);
                state
                    .worldmap_view_state
                    .zoom_at(WORLDMAP_AREA, logical_cursor, zoom);
            }
        }
    }
    if response.dragged() {
        let delta = response.drag_delta();
        state.worldmap_view_state.pan_by(
            WORLDMAP_AREA,
            (delta.x / display_scale, delta.y / display_scale),
        );
    }
    let mouse = pointer.map(to_logical);

    // ── 상태 계산 ──
    let rules = view.quest_rules();
    let quest_selected = Some(state.worldmap_quest_selected)
        .filter(|index| *index >= 0)
        .map(|index| index as usize)
        .filter(|index| *index < view.quests.len());
    let spot_states = worldmap_spot_states(view.spots.len(), &rules, quest_selected);
    let base_index = worldmap_base_override(&rules, quest_selected);

    let selected_base = base_index
        .and_then(|index| view.quests.get(index))
        .and_then(|quest| quest.base.as_ref());
    let base = selected_base.or(view.base.as_ref());
    // 선택된(퀘스트가 덮어쓴) 베이스 이미지의 원점/크기로 그린다.
    let base_tex = match (base_index, base) {
        (Some(index), Some(_)) => textures
            .quest_bases
            .get(index)
            .and_then(|tex| tex.as_ref())
            .or(textures.base.as_ref()),
        _ => textures.base.as_ref(),
    };
    let base_origin = match base {
        Some(base) => worldmap_base_origin(WORLDMAP_AREA, flatten(base.origin), base.size()),
        None => (WORLDMAP_AREA.0 * 0.5, WORLDMAP_AREA.1 * 0.5),
    };
    // C#: pre-BB 보정은 항상 **원본** `curMap.BaseImg.Origin` 을 쓴다.
    let base_img_origin = view
        .base
        .as_ref()
        .map(|base| flatten(base.origin))
        .unwrap_or((0.0, 0.0));

    let mut items: Vec<DrawItem> = Vec::new();
    if let (Some(texture), Some(base)) = (base_tex, base) {
        items.push(DrawItem {
            texture,
            size: base.size(),
            pos: worldmap_view_pos(
                &state.worldmap_view_state,
                base_origin,
                flatten(base.origin),
            ),
            z: base.z,
            target: None,
        });
    }

    // 링크: 알파 히트한 링크 하나만 그린다 (원본과 동일).
    let mut hovered_link = None;
    if let Some(mouse) = mouse {
        for (index, link) in view.links.iter().enumerate() {
            let (Some(texture), Some(link_img)) = (
                textures.links.get(index).and_then(|t| t.as_ref()),
                link.link_img.as_ref(),
            ) else {
                continue;
            };
            let origin = flatten(link_img.origin);
            let pos = worldmap_view_pos(&state.worldmap_view_state, base_origin, origin);
            let local = (mouse.0 - pos.0, mouse.1 - pos.1);
            let _ = texture;
            if alpha_hit(&link_img.rgba, link_img.size(), local) {
                hovered_link = Some(index);
                break;
            }
        }
    }
    if let Some(index) = hovered_link {
        let link = &view.links[index];
        if let (Some(texture), Some(link_img)) = (
            textures.links.get(index).and_then(|t| t.as_ref()),
            link.link_img.as_ref(),
        ) {
            items.push(DrawItem {
                texture,
                size: link_img.size(),
                pos: worldmap_view_pos(
                    &state.worldmap_view_state,
                    base_origin,
                    flatten(link_img.origin),
                ),
                z: link_img.z,
                target: Some(Target::Link(index)),
            });
        }
    }

    let mut spot_rects: Vec<RectF> = Vec::new();
    for (index, spot) in view.spots.iter().enumerate() {
        let Some(spot_type) = worldmap_resolved_spot_type(spot.spot_type, &spot_states[index])
        else {
            continue;
        };
        let Some(texture) = textures.map_images.get(&spot_type) else {
            continue;
        };
        let Some(map_texture) = view.map_images.get(&spot_type) else {
            continue;
        };
        let origin = worldmap_item_origin(
            (spot.x, spot.y),
            flatten(map_texture.origin),
            spot.is_prebb,
            base_img_origin,
        );
        let pos = worldmap_view_pos(&state.worldmap_view_state, base_origin, origin);
        let item_rect = RectF::new(
            pos.0,
            pos.1,
            map_texture.width as f32,
            map_texture.height as f32,
        );
        spot_rects.push(item_rect);
        items.push(DrawItem {
            texture,
            size: map_texture.size(),
            pos,
            z: 128 + map_texture.z,
            target: Some(Target::Spot(index)),
        });
        // 스팟 위에 마우스가 있으면 path 이미지를 추가로 그린다.
        if let (Some(mouse), Some(path)) = (mouse, spot.path.as_ref()) {
            if item_rect.contains(mouse) {
                if let Some(path_tex) = textures.paths.get(index).and_then(|t| t.as_ref()) {
                    items.push(DrawItem {
                        texture: path_tex,
                        size: path.size(),
                        pos: worldmap_view_pos(
                            &state.worldmap_view_state,
                            base_origin,
                            flatten(path.origin),
                        ),
                        z: path.z,
                        target: None,
                    });
                }
            }
        }
    }
    let _ = spot_rects;

    // Fog: 선택 인덱스까지 0..=index.
    let fog_count = worldmap_fog_draw_count(view.fogs.len(), state.worldmap_fog_selected);
    for (index, fog) in view.fogs.iter().take(fog_count).enumerate() {
        let (Some(image), Some(texture)) = (
            fog.image.as_ref(),
            textures.fogs.get(index).and_then(|t| t.as_ref()),
        ) else {
            continue;
        };
        items.push(DrawItem {
            texture,
            size: image.size(),
            pos: worldmap_view_pos(
                &state.worldmap_view_state,
                base_origin,
                flatten(image.origin),
            ),
            z: image.z,
            target: None,
        });
    }

    // 현재 맵 마커.
    let current_spot = state
        .worldmap_current_map
        .and_then(|map_id| worldmap_current_spot(&view.spot_map_nos(), map_id));
    if let (Some(index), Some(cur_pos), Some(texture)) = (
        current_spot,
        view.cur_pos.as_ref(),
        textures.cur_pos.as_ref(),
    ) {
        let spot = &view.spots[index];
        let origin = worldmap_item_origin(
            (spot.x, spot.y),
            flatten(cur_pos.origin),
            false,
            base_img_origin,
        );
        items.push(DrawItem {
            texture,
            size: cur_pos.size(),
            pos: worldmap_view_pos(&state.worldmap_view_state, base_origin, origin),
            z: 255,
            target: None,
        });
    }

    // z 정렬 (안정 정렬 = C# `OrderBy`).
    items.sort_by_key(|item| item.z);
    for item in &items {
        painter.image(
            item.texture.id(),
            egui::Rect::from_min_size(
                to_screen(item.pos),
                egui::vec2(
                    item.size.0 as f32 * display_scale,
                    item.size.1 as f32 * display_scale,
                ),
            ),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }

    // 툴팁 / 클릭: 그려진 순서의 역순 (`HitTest`).
    let mut hit: Option<Target> = None;
    if let Some(mouse) = mouse {
        for item in items.iter().rev() {
            let Some(target) = item.target else { continue };
            let rect = RectF::new(
                item.pos.0,
                item.pos.1,
                item.size.0 as f32,
                item.size.1 as f32,
            );
            if rect.contains(mouse) {
                hit = Some(target);
                break;
            }
        }
    }
    if let Some(target) = hit {
        let text = match target {
            Target::Spot(index) => {
                let spot = &view.spots[index];
                if spot.no_tooltip {
                    None
                } else {
                    Some(
                        [
                            spot.title.clone(),
                            spot.desc.clone(),
                            spot.map_nos.first().map(|id| format!("map {id}")),
                        ]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join("\n"),
                    )
                }
            }
            Target::Link(index) => {
                let link = &view.links[index];
                Some(
                    [link.tooltip.clone(), link.desc.clone()]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            }
        };
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            let _ = response.clone().on_hover_text_at_pointer(text);
        }
    }

    let drawn_items = items.len();
    drop(items);
    // 텍스처 캐시를 먼저 돌려놓는다. 아래 클릭 처리에서 새 월드맵을 로드하면
    // `worldmap_textures` 가 None 으로 초기화되므로 stale 캐시가 남지 않는다.
    state.worldmap_textures = Some(textures);

    if response.clicked() {
        if let Some(target) = hit {
            match target {
                Target::Spot(index) => {
                    if let Some(map_id) = view.spots[index].map_nos.first().copied() {
                        go_to(state, map_id);
                        state.worldmap_view_state.reset();
                    }
                }
                Target::Link(index) => {
                    if let Some(link_map) = view.links[index].link_map.clone() {
                        if state.worldmap_list.iter().any(|name| name == &link_map) {
                            state.worldmap_selected = link_map;
                            load_selected(state, shown_root(state));
                        }
                    }
                }
            }
        }
    }

    // 링크/스팟 라벨 (디버그/검증용).
    if let Some(name) = hovered_link
        .and_then(|index| view.links.get(index))
        .and_then(|link| link.link_map.clone())
    {
        ui.label(format!("링크: {name}"));
    }
    ui.label(
        egui::RichText::new(format!(
            "영역 {:.0}x{:.0} / 표시 {:.2} / 줌 {:.2} / 팬 {:.0},{:.0} / 그린 항목 {}",
            WORLDMAP_AREA.0,
            WORLDMAP_AREA.1,
            display_scale,
            state.worldmap_view_state.zoom,
            state.worldmap_view_state.pan.0,
            state.worldmap_view_state.pan.1,
            drawn_items
        ))
        .small()
        .color(egui::Color32::DARK_GRAY),
    );
}

fn flatten(value: (i32, i32)) -> (f32, f32) {
    (value.0 as f32, value.1 as f32)
}

fn worldmap_view_pos(
    view: &WorldMapViewState,
    base_origin: (f32, f32),
    item_origin: (f32, f32),
) -> (f32, f32) {
    view.item_pos(WORLDMAP_AREA, base_origin, item_origin)
}

fn texture(
    ctx: &egui::Context,
    image: &crate::worldmap::WorldMapTexture,
    name: &str,
) -> egui::TextureHandle {
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [image.width as usize, image.height as usize],
        &image.rgba,
    );
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

fn build_textures(ctx: &egui::Context, view: &crate::worldmap::WorldMapView) -> WorldMapTextures {
    let mut textures = WorldMapTextures::default();
    if let Some(base) = view.base.as_ref() {
        textures.base = Some(texture(ctx, base, "worldmap_base"));
    }
    if let Some(border) = view.border.as_ref() {
        textures.border = Some(texture(ctx, border, "worldmap_border"));
    }
    for (spot_type, image) in &view.map_images {
        textures.map_images.insert(
            *spot_type,
            texture(ctx, image, &format!("worldmap_spot_{spot_type}")),
        );
    }
    for (index, link) in view.links.iter().enumerate() {
        textures.links.push(
            link.link_img
                .as_ref()
                .map(|image| texture(ctx, image, &format!("worldmap_link_{index}"))),
        );
    }
    for (index, spot) in view.spots.iter().enumerate() {
        textures.paths.push(
            spot.path
                .as_ref()
                .map(|image| texture(ctx, image, &format!("worldmap_path_{index}"))),
        );
    }
    if let Some(cur_pos) = view.cur_pos.as_ref() {
        textures.cur_pos = Some(texture(ctx, cur_pos, "worldmap_curpos"));
    }
    for (index, quest) in view.quests.iter().enumerate() {
        textures.quest_bases.push(
            quest
                .base
                .as_ref()
                .map(|image| texture(ctx, image, &format!("worldmap_quest_{index}"))),
        );
    }
    for (index, fog) in view.fogs.iter().enumerate() {
        textures.fogs.push(
            fog.image
                .as_ref()
                .map(|image| texture(ctx, image, &format!("worldmap_fog_{index}"))),
        );
    }
    textures
}

fn load_selected(state: &mut AppState, root: Option<std::path::PathBuf>) {
    let Some(root) = root else {
        state.worldmap_status = "Data 루트 없음".into();
        return;
    };
    let name = state.worldmap_selected.clone();
    if name.is_empty() {
        state.worldmap_status = "월드맵을 선택하세요".into();
        return;
    }
    match crate::async_io::map_loader::load_worldmap_view(&root, &name) {
        Some(view) => {
            state.worldmap_status = format!("월드맵 로드: {}", view.display_name);
            // 원본은 항목이 있으면 SelectedIndex=0, 없으면 숨긴다.
            state.worldmap_quest_selected = if view.quests.is_empty() { -1 } else { 0 };
            state.worldmap_fog_selected = if view.fogs.is_empty() { -1 } else { 0 };
            state.worldmap_view = Some(view);
            state.worldmap_root = Some(root);
            state.worldmap_textures = None;
            state.worldmap_view_state.reset();
        }
        None => {
            state.worldmap_status = format!("월드맵을 찾지 못했습니다: {name}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 데이터 폴더에서 올린 월드맵은 열어 둔 파일이 없어도 고른 맵을 연다.
    #[test]
    fn a_spot_opens_its_map_without_an_open_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState {
            data_root: Some(dir.path().to_path_buf()),
            ..AppState::default()
        };
        go_to(&mut state, 100_000_000);
        let (root, id, _) = state.map_opening.as_ref().unwrap();
        assert_eq!((root.as_path(), *id), (dir.path(), 100_000_000));

        // 그 뒤에 다른 폴더의 장비를 올려도 보이는 월드맵의 폴더에서 연다.
        state.worldmap_root = state.data_root.replace("B".into());
        go_to(&mut state, 100_000_000);
        let (root, ..) = state.map_opening.as_ref().unwrap();
        assert_eq!(root, dir.path());
    }
}
