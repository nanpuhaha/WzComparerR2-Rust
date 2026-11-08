//! 미니맵 패널 (`UIMinimap2.cs`).
//!
//! 원본은 9-patch 프레임 + 제목 라벨 + 맵 영역을 그린다. 여기서는 프레임 아트를
//! 재현하지 않고 **맵 영역**만 그리되, 크기/스크롤/아이콘 좌표는 원본 계산을
//! [`wz_db::map_ui`] 로 그대로 쓴다.
//!
//! 원본과 다른 점(문서화):
//! - 프레임 PNG(9-patch)와 비트맵 폰트는 그리지 않는다 → 제목은 인스펙터의
//!   egui 라벨을 쓰고, 여기서는 폭 계산에만 반영한다.
//! - `MiniMap.mag`, `ExtraCanvas`(`canvas1..n`)는 UI 코드가 쓰지 않으므로 무시.
//! - 플레이어 마커는 원본 MapRender 에 없다 → 카메라 영역 사각형이 그 역할.

use crate::state::{AppState, MinimapIconTextures};
use wz_db::map_ui::{
    minimap_camera_rect, minimap_canvas_offset, minimap_icon_rect, minimap_layout,
    minimap_map_region, world_to_canvas, RectF, RectI, MINIMAP_FRAME_INSETS, MINIMAP_MAX_SIZE,
    MINIMAP_MIN_SIZE,
};

/// 미니맵 제목(거리/지도 이름).
pub fn map_names(state: &AppState) -> (Option<String>, Option<String>) {
    let Some(id) = state.current_map.as_ref().and_then(|m| m.info.map_id) else {
        return (None, None);
    };
    let Some(linker) = state.string_linker.as_ref() else {
        return (None, None);
    };
    let Some((street, name)) = linker.map_display_names(id) else {
        return (None, None);
    };
    (
        (!street.is_empty()).then(|| street.to_string()),
        (!name.is_empty()).then(|| name.to_string()),
    )
}

/// 현재 맵의 미니맵 영역(월드 좌표).
pub fn map_region(state: &AppState) -> Option<RectF> {
    let map = state.current_map.as_ref()?;
    let mini = map.mini_map.as_ref();
    let vrect = map
        .info
        .vrect
        .map(|vr| (vr.left, vr.top, vr.right, vr.bottom));
    let region = minimap_map_region(
        mini.map(|m| (m.width, m.height, m.center_x, m.center_y))
            .unwrap_or((0, 0, 0, 0)),
        vrect,
    );
    (region.width > 0.0 && region.height > 0.0).then_some(region)
}

/// GUI 세로 공간 제한 (원본 `MaxHeight` 는 1000). 인스펙터 패널에서 다른
/// 섹션을 가리지 않도록 줄인다. 스크롤/클램프 알고리즘은 동일하다.
const GUI_MINIMAP_MAX_HEIGHT: f32 = 420.0;

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    let (street, name) = map_names(state);
    let Some(region) = map_region(state) else {
        ui.label("미니맵 데이터 없음");
        return;
    };
    let Some((canvas_w, canvas_h, rgba, _)) = state.map_minimap.as_ref() else {
        ui.label(format!(
            "미니맵 캔버스 없음 (region {:.0}x{:.0})",
            region.width, region.height
        ));
        return;
    };
    let canvas = (*canvas_w, *canvas_h);
    if state.map_minimap_texture.is_none() {
        let image =
            egui::ColorImage::from_rgba_unmultiplied([canvas.0 as usize, canvas.1 as usize], rgba);
        state.map_minimap_texture = Some(ui.ctx().load_texture(
            "map_minimap",
            image,
            egui::TextureOptions::NEAREST,
        ));
    }
    let Some(texture) = state.map_minimap_texture.clone() else {
        return;
    };

    let label_width = |ui: &egui::Ui, text: &Option<String>| -> f32 {
        let Some(text) = text else { return 0.0 };
        ui.ctx().fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(
                    text.clone(),
                    egui::FontId::proportional(12.0),
                    egui::Color32::WHITE,
                )
                .size()
                .x
        })
    };
    let labels = [label_width(ui, &street), label_width(ui, &name)];
    // C# MaxWidth/MaxHeight=1000. GUI 패널 폭이 더 좁으면 그만큼만 쓴다.
    let max_w = ui
        .available_width()
        .max(MINIMAP_MIN_SIZE.0)
        .min(MINIMAP_MAX_SIZE.0);
    ui.checkbox(&mut state.minimap_camera_region, "카메라 영역");
    let layout = minimap_layout(
        canvas,
        &labels,
        MINIMAP_FRAME_INSETS,
        MINIMAP_MIN_SIZE,
        (max_w, GUI_MINIMAP_MAX_HEIGHT),
    );
    state.map_minimap_area = layout.area;
    let area_size = egui::vec2(layout.area.0.max(1.0), layout.area.1.max(1.0));
    let (area_rect, response) = ui.allocate_exact_size(area_size, egui::Sense::hover());
    let painter = ui.painter_at(area_rect);
    painter.rect_filled(area_rect, 0.0, egui::Color32::from_black_alpha(160));

    // 카메라 월드 사각형 (`Camera.ScaledClipRect`).
    let zoom = state.camera.zoom.max(0.01);
    let camera_world = RectF::new(
        state.camera.center.x - state.camera.viewport_size.x / (2.0 * zoom),
        state.camera.center.y - state.camera.viewport_size.y / (2.0 * zoom),
        state.camera.viewport_size.x / zoom,
        state.camera.viewport_size.y / zoom,
    );
    let camera = minimap_camera_rect(camera_world, region, canvas);
    let offset =
        minimap_canvas_offset(layout.area, canvas, camera, state.map_minimap_canvas_offset);
    state.map_minimap_canvas_offset = offset;

    // 캔버스 (스케일 없음, 잘라내기만).
    let canvas_min = area_rect.min + egui::vec2(offset.0, offset.1);
    painter.image(
        texture.id(),
        egui::Rect::from_min_size(canvas_min, egui::vec2(canvas.0 as f32, canvas.1 as f32)),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );

    if state.minimap_camera_region {
        let rect = egui::Rect::from_min_size(
            canvas_min + egui::vec2(camera.x, camera.y),
            egui::vec2(camera.width, camera.height),
        );
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, egui::Color32::YELLOW),
            egui::StrokeKind::Middle,
        );
    }

    // 아이콘 텍스처.
    if state.map_minimap_icon_textures.is_none() {
        if let Some(icons) = &state.map_minimap_icons {
            state.map_minimap_icon_textures = Some(load_icon_textures(ui.ctx(), icons));
        }
    }
    let textures = state.map_minimap_icon_textures.clone();
    let area_i = RectI::new(0, 0, area_size.x.round() as i32, area_size.y.round() as i32);
    let mut icon_rects: Vec<(RectI, &crate::minimap::MinimapIcon)> = Vec::new();
    if let Some(textures) = &textures {
        for marker in &state.map_minimap_markers {
            let Some(icon) = textures.for_kind(marker.kind) else {
                continue;
            };
            let icon_canvas = world_to_canvas((marker.x as f32, marker.y as f32), region, canvas);
            let rect = minimap_icon_rect(
                offset,
                icon_canvas,
                (icon.size()[0] as u32, icon.size()[1] as u32),
            );
            if !rect.intersects(&area_i) {
                continue;
            }
            let icon_min = area_rect.min + egui::vec2(rect.x as f32, rect.y as f32);
            painter.image(
                icon.id(),
                egui::Rect::from_min_size(
                    icon_min,
                    egui::vec2(rect.width as f32, rect.height as f32),
                ),
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            icon_rects.push((rect, marker));
        }
    }

    // 툴팁: 위에 있는 아이콘부터 (C# `iconRectCache.Reverse`).
    if let Some(pos) = response.hover_pos() {
        let local = pos - area_rect.min;
        let hit = icon_rects
            .iter()
            .rev()
            .find(|(rect, _)| rect.as_f32().contains((local.x, local.y)))
            .map(|(_, marker)| marker);
        if let Some(marker) = hit {
            if let Some(text) = marker_tooltip(state, &marker.target) {
                let _ = response.clone().on_hover_text_at_pointer(text);
            }
        }
    }

    ui.label(
        egui::RichText::new(format!(
            "canvas {}x{} / area {:.0}x{:.0} / offset {:.0},{:.0} / 카메라 {:.0},{:.0} {:.0}x{:.0} / 아이콘 {}",
            canvas.0,
            canvas.1,
            layout.area.0,
            layout.area.1,
            offset.0,
            offset.1,
            camera.x,
            camera.y,
            camera.width,
            camera.height,
            icon_rects.len()
        ))
        .small()
        .color(egui::Color32::DARK_GRAY),
    );
}

fn make_texture(ctx: &egui::Context, raw: &(u32, u32, Vec<u8>), name: &str) -> egui::TextureHandle {
    let image = egui::ColorImage::from_rgba_unmultiplied([raw.0 as usize, raw.1 as usize], &raw.2);
    ctx.load_texture(name, image, egui::TextureOptions::NEAREST)
}

fn assign_texture(
    ctx: &egui::Context,
    raw: &Option<(u32, u32, Vec<u8>)>,
    slot: &mut Option<egui::TextureHandle>,
    name: &str,
) {
    if let Some(raw) = raw {
        *slot = Some(make_texture(ctx, raw, name));
    }
}

fn load_icon_textures(
    ctx: &egui::Context,
    icons: &crate::state::MinimapIcons,
) -> MinimapIconTextures {
    let mut textures = MinimapIconTextures::default();
    assign_texture(ctx, &icons.portal, &mut textures.portal, "minimap_portal");
    assign_texture(
        ctx,
        &icons.enchant_portal,
        &mut textures.enchant_portal,
        "minimap_enchantportal",
    );
    assign_texture(
        ctx,
        &icons.hidden_portal,
        &mut textures.hidden_portal,
        "minimap_hiddenportal",
    );
    assign_texture(
        ctx,
        &icons.transport,
        &mut textures.transport,
        "minimap_transport",
    );
    assign_texture(ctx, &icons.npc, &mut textures.npc, "minimap_npc");
    assign_texture(
        ctx,
        &icons.event_npc,
        &mut textures.event_npc,
        "minimap_eventnpc",
    );
    assign_texture(ctx, &icons.shop, &mut textures.shop, "minimap_shop");
    assign_texture(ctx, &icons.trunk, &mut textures.trunk, "minimap_trunk");
    assign_texture(
        ctx,
        &icons.arrow_up,
        &mut textures.arrow_up,
        "minimap_arrowup",
    );
    assign_texture(
        ctx,
        &icons.another,
        &mut textures.another,
        "minimap_another",
    );
    for (index, raw) in icons.mob.iter().enumerate() {
        while textures.mob.len() <= index {
            textures.mob.push(None);
        }
        if let Some(raw) = raw {
            textures.mob[index] = Some(make_texture(ctx, raw, &format!("minimap_mob_{index}")));
        }
    }
    textures
}

/// 아이콘 툴팁 문자열 (C# `MapIcon.Tooltip` / StringLinker).
pub fn marker_tooltip(
    state: &AppState,
    target: &crate::minimap::MinimapIconTarget,
) -> Option<String> {
    use crate::minimap::MinimapIconTarget;
    let linker = state.string_linker.as_ref();
    match target {
        MinimapIconTarget::None => None,
        MinimapIconTarget::Portal { to_map, to_name } => {
            if let (Some(linker), Some(id)) = (linker, to_map) {
                if let Some((_, name)) = linker.map_display_names(*id) {
                    if !name.is_empty() {
                        return Some(name.to_string());
                    }
                }
            }
            to_name.clone().or_else(|| to_map.map(|id| id.to_string()))
        }
        MinimapIconTarget::Npc(id) => linker
            .and_then(|linker| linker.get(wz_db::StringDomain::Npc, *id))
            .map(|result| result.name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| Some(format!("NPC {id}"))),
        MinimapIconTarget::Mob(id) => linker
            .and_then(|linker| linker.get(wz_db::StringDomain::Mob, *id))
            .map(|result| result.name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| Some(format!("Mob {id}"))),
    }
}
