//! `map.minimap`: 원본 `UIMinimap2` 미니맵 창 한 장(#114, GPU 불필요).
//!
//! 프레임은 데이터의 `UI/UIWindow2.img/MiniMap/MaxMap`(`--mirror` 면 `MaxMapMirror`) 9-patch 를
//! 원본 `UIGraphics.LayoutNinePatch` 배치(`wz_db::map_ui::layout_nine_patch`)로 늘려 그린다. 창
//! 크기·맵 영역·캔버스 스크롤·아이콘 자리는 GUI 미니맵과 같은 `wz_db::map_ui` 계산을 쓰고,
//! 아이콘 분류는 `wz_db::minimap_icons`(원본 `AfterLoadMap`) 를 쓴다. 제목은 게임 폰트로 쓰며
//! 원본 GDI+ 굵은 글씨와 같은 픽셀은 목표로 하지 않는다(ADR-0008).
//!
//! 데이터 루트가 Classic World(Unity) 폴더면 맵·프레임은 WZJS 이미지로 읽고, 아이콘은
//! `Map/MapHelper.img/minimap` 이 없을 때 원본처럼 `UIMiniMap` 프리팹에서 읽는다(#173).

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::image::Node;
use wz_db::map_scene::SceneSprite;
use wz_db::map_ui::{
    layout_nine_patch, minimap_icon_rect, minimap_layout, minimap_map_region, world_to_canvas,
    NinePart, NinePatchSizes, MAP_UI_FONT_SIZE, MINIMAP_AREA_ALPHA, MINIMAP_LABEL_PADDING_RIGHT,
    MINIMAP_LABEL_POS, MINIMAP_MARK_POS, MINIMAP_MAX_SIZE,
};
use wz_db::minimap_icons::{build_icons, MinimapIconKind, NpcIconInfo};
use wz_db::MapData;
use wz_unity::classic::ClassicSource;

use super::canvas::{soft, PngImage};
use super::map::{int_value, Resources, Sprite};
use super::string::string_table;
use crate::workspace::{self, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces,
};

/// 프레임이 있는 UI 이미지.
const FRAME_IMAGE: &str = "UI/UIWindow2.img";
/// 지도 마크·미니맵 아이콘이 있는 이미지.
const HELPER_IMAGE: &str = "Map/MapHelper.img";
/// 원본 `UIMiniMap3.LoadWzResource`: `Map/MapHelper.img/minimap` 이 없으면(Classic World 데이터)
/// 미니맵 프리팹의 첫 MonoBehaviour 가 가리키는 스프라이트를 같은 열쇠 이름으로 쓴다.
const PREFAB_ICONS: &str = "_Prefab/UI/UIMiniMap.prefab/UIMiniMap/_Components/1";

/// `map.minimap` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MinimapRenderInput {
    /// 데이터 루트 폴더(`UI`·`Map/MapHelper.img`·`String`·`Npc`·`Mob` 과 게임 폰트를 함께 읽는다).
    /// Classic World(Unity) 클라이언트 폴더도 된다: `Map/MapHelper.img/minimap` 이 없으면 아이콘은
    /// `UIMiniMap` 프리팹에서 읽는다.
    pub root: String,
    /// 맵 이미지 가상 경로(`Map/Map/Map1/100000000.img`).
    pub path: String,
    /// 원본 `Mirror`: `MaxMapMirror` 프레임을 쓴다.
    #[serde(default)]
    pub mirror: bool,
    /// 카메라 중심 월드 좌표 `[x, y]`. 캔버스가 맵 영역보다 크면 이 자리를 영역 가운데에 둔다(캔버스 끝은 넘지 않는다).
    /// 생략하면 미니맵 영역의 가운데.
    #[serde(default)]
    pub center: Option<[i32; 2]>,
}

/// 창 안 맵 영역(창 좌상단 기준).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct MinimapArea {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

/// `map.minimap` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct MinimapRenderOutput {
    /// 창 너비(픽셀).
    pub width: u32,
    /// 창 높이(픽셀).
    pub height: u32,
    /// 프레임 안 맵 영역.
    pub area: MinimapArea,
    /// 미니맵 캔버스 크기 `[너비, 높이]`.
    pub canvas: [u32; 2],
    /// 그린 아이콘 수.
    pub icons: usize,
    /// 텍스처를 찾지 못해 건너뛴 아이콘 수.
    pub missing_icons: usize,
    /// 거리 이름(`String/Map.img` 의 `streetName`).
    pub street_name: Option<String>,
    /// 지도 이름(`mapName`).
    pub map_name: Option<String>,
    /// 게임 폰트를 찾아 제목을 그렸는지.
    pub names_drawn: bool,
    /// 지도 마크(`info/mapMark`)를 그렸는지.
    pub mark: bool,
    /// PNG.
    pub png: Artifact,
}

/// 그린 미니맵 창.
#[derive(Debug)]
pub struct RenderedMinimap {
    pub image: PngImage,
    /// PNG 로 만들기 전의 RGBA8(straight alpha).
    pub rgba: Vec<u8>,
    pub area: MinimapArea,
    pub canvas: [u32; 2],
    pub icons: usize,
    pub missing_icons: usize,
    pub street_name: Option<String>,
    pub map_name: Option<String>,
    pub names_drawn: bool,
    pub mark: bool,
}

/// 아이콘을 Unity 프리팹에서 읽어야 하면 그 데이터(`Map/MapHelper.img/minimap` 이 없고
/// 데이터 루트가 Classic World 일 때). 아니면 `None`(WZ `MapHelper` 에서 읽는다).
fn prefab_icons(
    engine: &Engine,
    ws: &Workspace,
    res: &Resources<'_>,
    cx: &OpContext,
) -> Result<Option<Arc<ClassicSource>>, AppError> {
    if !ws.is_unity() {
        return Ok(None);
    }
    let helper = res.image(HELPER_IMAGE)?;
    if helper.is_some_and(|image| workspace::named_child(&image.root, "minimap").is_some()) {
        return Ok(None);
    }
    cx.check_cancelled()?;
    soft(engine.unity_source(ws.root()))
}

/// 프리팹 아이콘 하나(`<PREFAB_ICONS>/<열쇠>`). 아이콘은 크기만 쓰므로 원점은 0 이다.
fn prefab_icon(source: &ClassicSource, key: &[String]) -> Result<Option<Arc<Sprite>>, AppError> {
    let path = format!("{PREFAB_ICONS}/{}", key.join("/"));
    let Some(image) = soft(super::unity_rgba(source, &path, None))?.flatten() else {
        return Ok(None);
    };
    Ok(Some(Arc::new(Sprite {
        info: SceneSprite {
            width: i32::try_from(image.width).unwrap_or(0),
            height: i32::try_from(image.height).unwrap_or(0),
            origin: (0, 0),
            z: 0,
        },
        rgba: image.rgba.clone(),
    })))
}

fn inner(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| (*p).to_owned()).collect()
}

/// `image` 안 `info/<key>` 정수.
fn info_int(root: &Node, key: &str) -> Option<i32> {
    let info = workspace::named_child(root, "info")?;
    workspace::named_child(info, key)?
        .value
        .as_ref()
        .and_then(int_value)
}

/// 9-patch 조각 텍스처(`UIMinimapResource.LoadResource`). `C` 는 원본도 읽지 않는다.
struct Frame {
    parts: HashMap<NinePart, std::sync::Arc<Sprite>>,
    sizes: NinePatchSizes,
}

fn load_frame(res: &Resources<'_>, mirror: bool, has_icon: bool) -> Result<Frame, AppError> {
    let base = if mirror { "MaxMapMirror" } else { "MaxMap" };
    let mut parts = HashMap::new();
    let mut sizes = NinePatchSizes::default();
    for part in NinePart::ALL {
        if part == NinePart::C {
            continue;
        }
        // 원본 `NW` 는 지도 마크가 있으면 `nw`, 없으면 `nw2`.
        let name = match part {
            NinePart::Nw if !has_icon => "nw2",
            other => other.wz_name(),
        };
        let Some(sprite) = res.sprite(FRAME_IMAGE, &inner(&["MiniMap", base, name]))? else {
            return Err(AppError::not_found(format!(
                "미니맵 프레임 `{FRAME_IMAGE}/MiniMap/{base}/{name}` 을 데이터 루트에서 찾지 못했다"
            )));
        };
        sizes.set(part, (sprite.info.width, sprite.info.height));
        parts.insert(part, sprite);
    }
    Ok(Frame { parts, sizes })
}

/// `Npc/<id>.img/info` 의 아이콘 분류 필드.
fn npc_info(res: &Resources<'_>, id: i32) -> Result<Option<NpcIconInfo>, AppError> {
    let Some(image) = res.image(&format!("Npc/{id:07}.img"))? else {
        return Ok(None);
    };
    let root = &image.root;
    Ok(Some(NpcIconInfo {
        hide: info_int(root, "hide").unwrap_or(0) != 0,
        shop: info_int(root, "shop").unwrap_or(0) != 0,
        mini_map_type: info_int(root, "miniMapType").unwrap_or(0),
        trunk_put: info_int(root, "trunkPut"),
    }))
}

/// `Mob/<id>.img/info/minimap`.
fn mob_minimap(res: &Resources<'_>, id: i32) -> Result<Option<i32>, AppError> {
    Ok(res
        .image(&format!("Mob/{id:07}.img"))?
        .and_then(|image| info_int(&image.root, "minimap")))
}

/// 제목 글씨(흰색, 원본 `FontStyle.Bold` 는 따르지 않는다). 너비는 글자 진행 폭 + 오른쪽 여백.
struct Label {
    width: f32,
    bitmap: Option<wz_avatar::GameLabel>,
}

fn label(root: &std::path::Path, text: Option<&str>) -> Label {
    let bitmap = text.and_then(|text| wz_avatar::render_game_label(root, text, MAP_UI_FONT_SIZE));
    Label {
        width: bitmap
            .as_ref()
            .map_or(0.0, |b| b.advance + MINIMAP_LABEL_PADDING_RIGHT),
        bitmap,
    }
}

fn draw(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    src: &[u8],
    src_w: u32,
    src_h: u32,
    at: (i32, i32),
) {
    wz_image::stretch_over(
        dst,
        dst_w,
        dst_h,
        src,
        src_w,
        src_h,
        (at.0, at.1, src_w as i32, src_h as i32),
    );
}

fn sprite_size(sprite: &Sprite) -> (u32, u32) {
    (
        u32::try_from(sprite.info.width).unwrap_or(0),
        u32::try_from(sprite.info.height).unwrap_or(0),
    )
}

/// 캔버스를 그릴 자리(영역 좌상단 기준). 영역이 캔버스보다 크거나 같으면 원본처럼 가운데 정렬하고,
/// 작으면 `center`(캔버스 좌표)가 영역 가운데에 오게 하되 캔버스 밖이 보이지 않게 민다.
fn centered_offset(area: (f32, f32), canvas: (u32, u32), center: (f32, f32)) -> (f32, f32) {
    let axis = |view: f32, size: f32, c: f32| {
        if view >= size {
            (view - size) * 0.5
        } else {
            -(c - view * 0.5).clamp(0.0, size - view)
        }
    };
    (
        axis(area.0, canvas.0 as f32, center.0),
        axis(area.1, canvas.1 as f32, center.1),
    )
}

/// `map.minimap` 과 `wz map-minimap` 이 함께 쓰는 렌더.
///
/// # Errors
///
/// 맵 이미지·미니맵 캔버스·프레임을 찾지 못하거나 취소되면 [`AppError`].
pub fn render_minimap(
    engine: &Engine,
    input: &MinimapRenderInput,
    cx: &OpContext,
) -> Result<RenderedMinimap, AppError> {
    let root = std::path::Path::new(&input.root);
    let ws = Workspace::open(root)?;
    let res = Resources::new(engine, cx, &ws);
    let Some(image) = res.image(&input.path)? else {
        return Err(AppError::not_found(format!(
            "맵 이미지를 찾지 못했다: {}",
            input.path
        )));
    };
    let mut map = MapData::parse_from_node(&image.root);
    if map.info.map_id.is_none() {
        // 파싱한 이미지 루트에는 이름이 없으므로 경로의 파일 이름(`100000000.img`)으로 정한다.
        map.info.map_id = input
            .path
            .rsplit(['/', '\\'])
            .next()
            .and_then(|name| name.trim_end_matches(".img").parse().ok());
    }
    let Some(canvas) = res.sprite(&input.path, &inner(&["miniMap", "canvas"]))? else {
        return Err(AppError::not_found(format!(
            "`{}` 에 미니맵 캔버스(`miniMap/canvas`)가 없다",
            input.path
        )));
    };
    let canvas_size = sprite_size(&canvas);

    let mark = match map.info.map_mark.as_deref().filter(|m| !m.is_empty()) {
        Some(name) => res.sprite(HELPER_IMAGE, &inner(&["mark", name]))?,
        None => None,
    };
    let frame = load_frame(&res, input.mirror, mark.is_some())?;
    cx.check_cancelled()?;

    // 제목: 문자열 표가 없으면 제목 없이 그린다.
    let names = match map.info.map_id {
        Some(id) => soft(string_table(engine, &ws, "String", cx))?.and_then(|linker| {
            linker
                .map_display_names(id)
                .map(|(street, name)| (street.to_owned(), name.to_owned()))
        }),
        None => None,
    };
    let street_name = names
        .as_ref()
        .map(|(s, _)| s.clone())
        .filter(|s| !s.is_empty());
    let map_name = names
        .as_ref()
        .map(|(_, n)| n.clone())
        .filter(|n| !n.is_empty());
    let labels = [
        label(root, street_name.as_deref()),
        label(root, map_name.as_deref()),
    ];

    let insets = frame.sizes.insets();
    let layout = minimap_layout(
        canvas_size,
        // 원본은 글씨가 있는 라벨만 잰다. 폰트가 없어 그리지 못하면 없는 것으로 친다.
        &labels
            .iter()
            .filter(|l| l.bitmap.is_some())
            .map(|l| l.width)
            .collect::<Vec<_>>(),
        insets,
        frame.sizes.min_size(),
        MINIMAP_MAX_SIZE,
    );
    let (width, height) = (layout.size.0.ceil() as u32, layout.size.1.ceil() as u32);
    let area = MinimapArea {
        left: insets.left,
        top: insets.top,
        width: layout.area.0.ceil() as u32,
        height: layout.area.1.ceil() as u32,
    };
    let mut rgba = vec![0u8; width as usize * height as usize * 4];

    // 1) 프레임(`NinePatchBrush`).
    for (part, rect) in layout_nine_patch(&frame.sizes, (width as i32, height as i32), false) {
        let Some(sprite) = frame.parts.get(&part) else {
            continue;
        };
        let (sw, sh) = sprite_size(sprite);
        wz_image::stretch_over(
            &mut rgba,
            width,
            height,
            &sprite.rgba,
            sw,
            sh,
            (rect.x, rect.y, rect.width, rect.height),
        );
    }

    // 2) 맵 영역: 반투명 검정 위에 캔버스와 아이콘(영역 밖은 잘린다).
    let mut area_rgba = vec![0u8; area.width as usize * area.height as usize * 4];
    wz_image::fill_over(
        &mut area_rgba,
        area.width,
        area.height,
        (0, 0, area.width as i32, area.height as i32),
        [0, 0, 0, MINIMAP_AREA_ALPHA],
    );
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
    let center = input
        .center
        .map_or_else(|| region.center(), |[x, y]| (x as f32, y as f32));
    // 헤드리스에는 카메라가 없으므로, 캔버스가 영역보다 크면 고른 자리를 영역 가운데에 둔다.
    let center_canvas = world_to_canvas(center, region, canvas_size);
    let offset = centered_offset(layout.area, canvas_size, center_canvas);
    draw(
        &mut area_rgba,
        area.width,
        area.height,
        &canvas.rgba,
        canvas_size.0,
        canvas_size.1,
        (offset.0.round() as i32, offset.1.round() as i32),
    );

    // 아이콘: 원본 삽입 순서대로(나중 것이 위).
    let mut npc_cache: HashMap<i32, Option<NpcIconInfo>> = HashMap::new();
    let mut mob_cache: HashMap<i32, Option<i32>> = HashMap::new();
    for life in &map.life {
        let Ok(id) = life.id.parse::<i32>() else {
            continue;
        };
        match life.life_type.as_str() {
            "n" | "N" if !npc_cache.contains_key(&id) => {
                npc_cache.insert(id, npc_info(&res, id)?);
            }
            "m" | "M" if !mob_cache.contains_key(&id) => {
                mob_cache.insert(id, mob_minimap(&res, id)?);
            }
            _ => {}
        }
    }
    cx.check_cancelled()?;
    let icons = build_icons(&map, &|id| npc_cache.get(&id).copied().flatten(), &|id| {
        mob_cache.get(&id).copied().flatten()
    });
    let prefab = prefab_icons(engine, &ws, &res, cx)?;
    let (mut drawn, mut missing) = (0, 0);
    // 프리팹 아이콘은 그림마다 아틀라스를 다시 풀므로, 같은 열쇠는 한 번만 읽는다(없음도 기억).
    let mut prefab_cache: HashMap<Vec<String>, Option<Arc<Sprite>>> = HashMap::new();
    for icon in &icons {
        let key = match icon.kind {
            MinimapIconKind::Mob(index) => vec!["mob".to_owned(), index.to_string()],
            kind => vec![kind.resource_key().to_owned()],
        };
        let texture = match &prefab {
            Some(source) => match prefab_cache.get(&key) {
                Some(cached) => cached.clone(),
                None => {
                    let texture = prefab_icon(source, &key)?;
                    prefab_cache.insert(key, texture.clone());
                    texture
                }
            },
            None => res.sprite(HELPER_IMAGE, &[vec!["minimap".to_owned()], key].concat())?,
        };
        let Some(texture) = texture else {
            missing += 1;
            continue;
        };
        let tex = sprite_size(&texture);
        let pos = world_to_canvas((icon.x as f32, icon.y as f32), region, canvas_size);
        let rect = minimap_icon_rect(offset, pos, tex);
        draw(
            &mut area_rgba,
            area.width,
            area.height,
            &texture.rgba,
            tex.0,
            tex.1,
            (rect.x, rect.y),
        );
        drawn += 1;
    }
    draw(
        &mut rgba,
        width,
        height,
        &area_rgba,
        area.width,
        area.height,
        (area.left, area.top),
    );

    // 3) 지도 마크와 제목.
    if let Some(mark) = &mark {
        let (mw, mh) = sprite_size(mark);
        draw(
            &mut rgba,
            width,
            height,
            &mark.rgba,
            mw,
            mh,
            MINIMAP_MARK_POS,
        );
    }
    let mut names_drawn = false;
    for (label, pos) in labels.iter().zip(MINIMAP_LABEL_POS) {
        if let Some(bitmap) = &label.bitmap {
            // 글씨 비트맵은 둘레에 2px 여백을 둔다.
            draw(
                &mut rgba,
                width,
                height,
                &bitmap.rgba,
                bitmap.width,
                bitmap.height,
                (pos.0 - 2, pos.1 - 2),
            );
            names_drawn = true;
        }
    }
    cx.check_cancelled()?;

    Ok(RenderedMinimap {
        image: PngImage {
            width,
            height,
            bytes: wz_image::encode_png_rgba8(width, height, &rgba),
        },
        rgba,
        area,
        canvas: [canvas_size.0, canvas_size.1],
        icons: drawn,
        missing_icons: missing,
        street_name,
        map_name,
        names_drawn,
        mark: mark.is_some(),
    })
}

/// `map.minimap`: 원본 미니맵 창(프레임·캔버스·아이콘·마크·제목) 한 장(PNG, GPU 불필요).
#[derive(Debug)]
pub struct MapMinimap;

impl Operation for MapMinimap {
    const NAME: &'static str = "map.minimap";
    type Input = MinimapRenderInput;
    type Output = MinimapRenderOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "맵 미니맵 창 한 장(PNG). UIWindow2 9-patch 프레임·미니맵 캔버스·포탈/NPC/몹 아이콘·지도 마크·제목을 원본 UIMinimap2 배치로 CPU 합성한다",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: MinimapRenderInput,
        cx: &OpContext,
    ) -> Result<MinimapRenderOutput, AppError> {
        let map = render_minimap(engine, &input, cx)?;
        let png = cx.artifacts().store(&map.image.bytes, "image/png", "png")?;
        Ok(MinimapRenderOutput {
            width: map.image.width,
            height: map.image.height,
            area: map.area,
            canvas: map.canvas,
            icons: map.icons,
            missing_icons: map.missing_icons,
            street_name: map.street_name,
            map_name: map.map_name,
            names_drawn: map.names_drawn,
            mark: map.mark,
            png,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::centered_offset;

    #[test]
    fn large_canvas_puts_the_center_in_the_middle_of_the_area() {
        // 영역이 크면 가운데 정렬.
        assert_eq!(
            centered_offset((30.0, 20.0), (20, 10), (0.0, 0.0)),
            (5.0, 5.0)
        );
        // 2000x2000 캔버스, 986x945 영역, 가운데 (1000,1000) → 그 자리가 영역 가운데.
        let (x, y) = centered_offset((986.0, 945.0), (2000, 2000), (1000.0, 1000.0));
        assert_eq!((x, y), (-507.0, -527.5));
        assert_eq!((1000.0 + x, 1000.0 + y), (493.0, 472.5));
        // 끝을 넘지 않는다.
        assert_eq!(
            centered_offset((100.0, 100.0), (200, 200), (0.0, 199.0)),
            (0.0, -100.0)
        );
    }
}
