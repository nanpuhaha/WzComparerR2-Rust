//! `map.render`: 맵 장면(배경·오브젝트·타일)을 GPU 없이 그린 PNG(#101).
//!
//! 장면 구성(순서·좌표·배경 시차와 타일)은 `wz_db::map_scene` 이 정하고, 여기서는 그 목록의
//! 스프라이트를 데이터 루트에서 찾아 CPU 로 합성한다. 생명체·포털·반응체·파티클·스파인 배경은
//! 아직 그리지 않는다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node, PngRef};
use wz_core::WzArchive;
use wz_db::map_scene::{self, SceneRef, SceneSprite};
use wz_db::map_ui::RectI;
use wz_db::MapData;

use super::canvas::{soft, CanvasPixels, PngImage};
use super::model::load_image;
use crate::workspace::{self, Located, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces,
};

/// 한 변의 최대 픽셀. 넘으면 `rect` 로 범위를 줄이라고 알려 준다.
const MAX_SIDE: i32 = 16_384;
/// 최대 픽셀 수(RGBA 256 MiB).
const MAX_PIXELS: i64 = 64 << 20;
/// UOL 이 UOL 을 가리킬 때 따라가는 최대 단계(순환 방지).
const MAX_UOL_HOPS: usize = 16;

/// 월드 좌표 사각형(오른쪽·아래는 포함하지 않는다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MapRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl MapRect {
    fn to_rect(self) -> RectI {
        RectI::new(
            self.left,
            self.top,
            self.right.saturating_sub(self.left),
            self.bottom.saturating_sub(self.top),
        )
    }

    fn from_rect(r: RectI) -> Self {
        Self {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        }
    }
}

/// `map.render` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MapRenderInput {
    /// 데이터 루트 폴더(`Map/Tile`·`Map/Obj`·`Map/Back` 을 함께 읽는다). Classic World(Unity)
    /// 클라이언트 폴더도 된다(WZJS 이미지와 스프라이트시트).
    pub root: String,
    /// 맵 이미지 가상 경로(`Map/Map/Map1/100000000.img`).
    pub path: String,
    /// 그릴 월드 사각형. 생략하면 맵의 `VRLeft`…`VRBottom`, 없으면 오브젝트·타일이 차지하는 범위.
    #[serde(default)]
    pub rect: Option<MapRect>,
}

/// 합성 결과 요약.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct MapRenderCounts {
    /// 그린 배경 조각 수(타일 반복 포함).
    pub backs: usize,
    /// 그린 오브젝트 수.
    pub objects: usize,
    /// 그린 타일 수.
    pub tiles: usize,
    /// 리소스를 찾지 못해 건너뛴 항목(배경·오브젝트·타일).
    pub missing: usize,
}

/// `map.render` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct MapRenderOutput {
    /// 너비(픽셀).
    pub width: u32,
    /// 높이(픽셀).
    pub height: u32,
    /// 이미지가 덮는 월드 사각형(이미지 (0, 0) = `rect.left`, `rect.top`).
    pub rect: MapRect,
    pub counts: MapRenderCounts,
    /// PNG.
    pub png: Artifact,
}

/// 그린 맵.
#[derive(Debug)]
pub struct RenderedMap {
    pub image: PngImage,
    /// PNG 로 만들기 전의 RGBA8(straight alpha, `width * height * 4`).
    pub rgba: Vec<u8>,
    pub rect: MapRect,
    pub counts: MapRenderCounts,
}

/// 찾은 스프라이트(첫 프레임).
pub(super) struct Sprite {
    pub(super) info: SceneSprite,
    pub(super) rgba: Vec<u8>,
}

/// 파싱한 이미지 하나.
pub(super) struct LoadedImage {
    pixels: Pixels,
    pub(super) root: Node,
}

/// 캔버스 픽셀을 어디서 푸는지.
enum Pixels {
    Wz(Arc<WzArchive>),
    /// Classic World(Unity) WZJS 이미지(#173). 캔버스는 스프라이트시트에서 `key/안 경로` 로 찾는다.
    Unity {
        source: Arc<wz_unity::classic::ClassicSource>,
        key: String,
    },
}

fn too_large(err: map_scene::SceneTooLarge) -> AppError {
    AppError::invalid_input(format!("{err}. rect 를 줄여라"))
}

/// 리소스 이미지·안쪽 경로별로 한 번 디코딩한 스프라이트.
type SpriteCache = HashMap<(String, Vec<String>), Option<Arc<Sprite>>>;

/// 데이터 루트의 `Map/<kind>/<set>.img` 를 열어 둔다.
pub(super) struct Resources<'a> {
    engine: &'a Engine,
    cx: &'a OpContext,
    ws: &'a Workspace,
    images: RefCell<HashMap<String, Option<Arc<LoadedImage>>>>,
    /// (이미지, 안 경로) → 풀어 둔 스프라이트. 같은 캔버스를 여러 번 놓아도 한 번만 푼다.
    sprites: RefCell<SpriteCache>,
}

impl<'a> Resources<'a> {
    pub(super) fn new(engine: &'a Engine, cx: &'a OpContext, ws: &'a Workspace) -> Self {
        Self {
            engine,
            cx,
            ws,
            images: RefCell::default(),
            sprites: RefCell::default(),
        }
    }

    pub(super) fn image(&self, path: &str) -> Result<Option<Arc<LoadedImage>>, AppError> {
        if let Some(found) = self.images.borrow().get(path) {
            return Ok(found.clone());
        }
        let loaded = match soft(self.ws.resolve(self.engine, path, self.cx))? {
            Some(Located::Image(image)) => soft(workspace::parse(&image))?.map(|root| {
                Arc::new(LoadedImage {
                    pixels: Pixels::Wz(Arc::clone(&image.archive)),
                    root,
                })
            }),
            Some(Located::Unity(at)) => {
                // 가상 경로·그림 찾기(`WzjsNode::find`)는 같은 이름이면 첫 것에 닿으므로, 정보도
                // 첫 것에서 읽게 형제를 정리한다(`named_child` 는 마지막 것을 고른다).
                soft(super::unity_ws::image_tree(&at))?
                    .flatten()
                    .map(|mut root| {
                        super::unity_ws::keep_first_siblings(&mut root);
                        Arc::new(LoadedImage {
                            pixels: Pixels::Unity {
                                source: Arc::clone(&at.source),
                                key: at.path.clone(),
                            },
                            root,
                        })
                    })
            }
            _ => None,
        };
        self.images
            .borrow_mut()
            .insert(path.to_owned(), loaded.clone());
        Ok(loaded)
    }

    /// [`Self::decode_sprite`] 를 (이미지, 안 경로)별로 한 번만 한다.
    pub(super) fn sprite(
        &self,
        image: &str,
        inner: &[String],
    ) -> Result<Option<Arc<Sprite>>, AppError> {
        let key = (image.to_owned(), inner.to_vec());
        if let Some(found) = self.sprites.borrow().get(&key) {
            return Ok(found.clone());
        }
        let parts: Vec<&str> = inner.iter().map(String::as_str).collect();
        let found = self.decode_sprite(image, &parts)?.map(Arc::new);
        self.sprites.borrow_mut().insert(key, found.clone());
        Ok(found)
    }

    /// `image` 안 `inner` 경로의 캔버스(UOL 은 따라간다). 캔버스가 아니면 그 아래 `0`.
    fn decode_sprite(&self, image: &str, inner: &[&str]) -> Result<Option<Sprite>, AppError> {
        let Some(loaded) = self.image(image)? else {
            return Ok(None);
        };
        let Some((canvas, png, path)) = find_canvas(&loaded.root, inner) else {
            return Ok(None);
        };
        let decoded = match &loaded.pixels {
            Pixels::Wz(archive) => soft(
                CanvasPixels::with_root(
                    self.engine,
                    Arc::clone(archive),
                    &loaded.root,
                    Some(self.ws.root()),
                    self.cx,
                )
                .decode(canvas, png),
            )?,
            Pixels::Unity { source, key } => {
                let full = format!("{key}/{}", path.join("/"));
                soft(super::unity_rgba(source, &full, None))?
                    .flatten()
                    .map(|image| (image.width, image.height, image.rgba.clone()))
            }
        };
        let Some((width, height, rgba)) = decoded else {
            return Ok(None);
        };
        let origin = match wz_image::node_property(canvas, "origin") {
            Some(ImageValue::Vector(v)) => (v.x, v.y),
            _ => (0, 0),
        };
        let z = wz_image::node_property(canvas, "z")
            .and_then(int_value)
            .unwrap_or(0);
        Ok(Some(Sprite {
            info: SceneSprite {
                width: i32::try_from(width).unwrap_or(0),
                height: i32::try_from(height).unwrap_or(0),
                origin,
                z,
            },
            rgba,
        }))
    }
}

pub(super) fn int_value(value: &ImageValue) -> Option<i32> {
    match value {
        ImageValue::Short(v) => Some(i32::from(*v)),
        ImageValue::Int(v) => Some(*v),
        ImageValue::Long(v) => i32::try_from(*v).ok(),
        ImageValue::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// `root` 아래 `inner` 경로를 따라간다. 도중의 UOL 은 그 부모 기준으로 푼다.
/// 캔버스 마디와 UOL 을 푼 뒤의 이미지 안 경로도 돌려준다(Unity 그림은 그 경로로 찾는다).
fn find_canvas<'n>(root: &'n Node, inner: &[&str]) -> Option<(&'n Node, &'n PngRef, Vec<String>)> {
    let mut path: Vec<String> = Vec::new();
    let mut node = root;
    for segment in inner.iter().filter(|s| !s.is_empty()) {
        node = workspace::named_child(node, segment)?;
        path.push((*segment).to_owned());
        // UOL 이 다시 UOL 을 가리키면 끝까지 따라간다. 각 UOL 은 자기 부모 기준이다.
        let mut hops = 0;
        while let Some(ImageValue::Uol(target)) = &node.value {
            hops += 1;
            if hops > MAX_UOL_HOPS {
                return None;
            }
            path.pop();
            let (resolved, resolved_path) =
                wz_avatar::chara_node::resolve_uol_path(root, &path, target)?;
            node = resolved;
            path = resolved_path;
        }
    }
    match &node.value {
        Some(ImageValue::Png(png)) => Some((node, png, path)),
        _ => {
            let first = workspace::named_child(node, "0")?;
            path.push("0".to_owned());
            match &first.value {
                Some(ImageValue::Png(png)) => Some((first, png, path)),
                _ => None,
            }
        }
    }
}

/// 장면 항목의 리소스 위치(`Map/<kind>/<set>.img`, 그 안 경로).
fn resource_of(map: &MapData, item: SceneRef) -> Option<(String, Vec<String>)> {
    match item {
        SceneRef::Back(i) => {
            let back = &map.backgrounds[i];
            if back.b_s.is_empty() {
                return None;
            }
            let inner = match back.ani {
                0 => vec!["back".to_owned(), back.no.clone()],
                1 => vec!["ani".to_owned(), back.no.clone(), "0".to_owned()],
                // 2 는 스파인 배경(#111).
                _ => return None,
            };
            Some((format!("Map/Back/{}.img", back.b_s), inner))
        }
        SceneRef::Obj(i) => {
            let obj = &map.objects[i];
            if obj.o_s.is_empty() {
                return None;
            }
            Some((
                format!("Map/Obj/{}.img", obj.o_s),
                vec![
                    obj.l0.clone(),
                    obj.l1.clone(),
                    obj.l2.clone(),
                    "0".to_owned(),
                ],
            ))
        }
        SceneRef::Tile(i) => {
            let tile = &map.tiles[i];
            if tile.t_s.is_empty() {
                return None;
            }
            Some((
                format!("Map/Tile/{}.img", tile.t_s),
                vec![tile.u.clone(), tile.no.clone()],
            ))
        }
    }
}

/// 큰 스프라이트를 겹치는 동안 취소를 보는 간격(행).
const CANCEL_ROWS: i64 = 64;

/// straight alpha 위에 straight alpha 스프라이트를 겹친다(source-over).
///
/// `left`·`top` 은 출력 기준 좌표로, 월드 좌표에서 빼다가 넘치지 않게 `i64` 로 받는다.
/// `cancelled` 가 참을 돌려주면 그 자리에서 멈추고 `false` 를 돌려준다.
#[allow(clippy::too_many_arguments)]
fn blit(
    dst: &mut [u8],
    dst_w: i32,
    dst_h: i32,
    src: &[u8],
    src_w: i32,
    src_h: i32,
    left: i64,
    top: i64,
    flip: bool,
    alpha: u8,
    cancelled: &dyn Fn() -> bool,
) -> bool {
    if alpha == 0 || src_w <= 0 || src_h <= 0 {
        return true;
    }
    let (dst_w, dst_h, src_w, src_h) = (
        i64::from(dst_w),
        i64::from(dst_h),
        i64::from(src_w),
        i64::from(src_h),
    );
    let x0 = left.max(0);
    let y0 = top.max(0);
    let x1 = left.saturating_add(src_w).min(dst_w);
    let y1 = top.saturating_add(src_h).min(dst_h);
    for y in y0..y1 {
        if (y - y0) % CANCEL_ROWS == 0 && cancelled() {
            return false;
        }
        let sy = y - top;
        for x in x0..x1 {
            let sx = if flip {
                src_w - 1 - (x - left)
            } else {
                x - left
            };
            let (Ok(s), Ok(d)) = (
                usize::try_from((sy * src_w + sx) * 4),
                usize::try_from((y * dst_w + x) * 4),
            ) else {
                continue;
            };
            let (Some(sp), true) = (src.get(s..s + 4), d + 4 <= dst.len()) else {
                continue;
            };
            let px = [sp[0], sp[1], sp[2], sp[3]];
            wz_image::blend_over(&mut dst[d..d + 4], px, alpha);
        }
    }
    true
}

/// `map.render` 와 `wz map-render` 가 함께 쓰는 렌더.
///
/// # Errors
///
/// 맵 이미지를 찾지 못하거나, 그릴 범위가 없거나 너무 크거나, 취소되면 [`AppError`].
pub fn render_map(
    engine: &Engine,
    input: &MapRenderInput,
    cx: &OpContext,
) -> Result<RenderedMap, AppError> {
    let root = std::path::Path::new(&input.root);
    let (node, _) = load_image(engine, root, &input.path, cx)?;
    let map = MapData::parse_from_node(&node);
    let ws = Workspace::open(root)?;
    let res = Resources::new(engine, cx, &ws);

    let sprites: RefCell<HashMap<SceneRef, Option<Arc<Sprite>>>> = RefCell::default();
    let failure: RefCell<Option<AppError>> = RefCell::default();
    let lookup = |item: SceneRef| -> Option<SceneSprite> {
        if failure.borrow().is_some() {
            return None;
        }
        if let Some(found) = sprites.borrow().get(&item) {
            return found.as_ref().map(|s| s.info);
        }
        let found =
            resource_of(&map, item).and_then(|(image, inner)| match res.sprite(&image, &inner) {
                Ok(found) => found,
                Err(err) => {
                    *failure.borrow_mut() = Some(err);
                    None
                }
            });
        let info = found.as_ref().map(|s| s.info);
        sprites.borrow_mut().insert(item, found);
        info
    };

    let rect = match (input.rect, map.info.vrect) {
        (Some(rect), _) => rect.to_rect(),
        (None, Some(vr)) => RectI::new(
            vr.left,
            vr.top,
            vr.right.saturating_sub(vr.left),
            vr.bottom.saturating_sub(vr.top),
        ),
        (None, None) => {
            // 배경 없이 레이어만 먼저 펼쳐 범위를 잡는다.
            let probe =
                map_scene::map_scene(&map, RectI::new(0, 0, 0, 0), lookup).map_err(too_large)?;
            map_scene::layer_bounds(&probe).ok_or_else(|| {
                AppError::invalid_input("그릴 범위가 없다: 맵에 VR 도 오브젝트·타일도 없다")
            })?
        }
    };
    if let Some(err) = failure.borrow_mut().take() {
        return Err(err);
    }
    if rect.width <= 0 || rect.height <= 0 {
        return Err(AppError::invalid_input(format!(
            "rect 가 비었다: left {}, top {}, right {}, bottom {}",
            rect.x,
            rect.y,
            rect.right(),
            rect.bottom()
        )));
    }
    if rect.width > MAX_SIDE
        || rect.height > MAX_SIDE
        || i64::from(rect.width) * i64::from(rect.height) > MAX_PIXELS
    {
        return Err(AppError::invalid_input(format!(
            "범위가 너무 크다: {}x{} (한 변 {MAX_SIDE}, {MAX_PIXELS} 픽셀까지). rect 로 줄인다",
            rect.width, rect.height
        )));
    }

    let draws = map_scene::map_scene(&map, rect, lookup).map_err(too_large)?;
    if let Some(err) = failure.borrow_mut().take() {
        return Err(err);
    }
    cx.check_cancelled()?;
    let sprites = sprites.into_inner();

    let mut counts = MapRenderCounts {
        missing: (0..map.backgrounds.len())
            .map(SceneRef::Back)
            .chain((0..map.objects.len()).map(SceneRef::Obj))
            .chain((0..map.tiles.len()).map(SceneRef::Tile))
            .filter(|r| match r {
                // 표시 조건으로 빠진 배경은 없는 것이 아니다.
                SceneRef::Back(i) => {
                    map.backgrounds[*i].screen_mode == 0
                        && sprites.get(r).is_some_and(Option::is_none)
                }
                _ => sprites.get(r).is_some_and(Option::is_none),
            })
            .count(),
        ..MapRenderCounts::default()
    };
    let (w, h) = (rect.width, rect.height);
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    let cancelled = || cx.is_cancelled();
    for draw in &draws {
        cx.check_cancelled()?;
        let Some(Some(sprite)) = sprites.get(&draw.item) else {
            continue;
        };
        let done = blit(
            &mut rgba,
            w,
            h,
            &sprite.rgba,
            sprite.info.width,
            sprite.info.height,
            i64::from(draw.left) - i64::from(rect.x),
            i64::from(draw.top) - i64::from(rect.y),
            draw.flip,
            draw.alpha,
            &cancelled,
        );
        if !done {
            return Err(AppError::cancelled());
        }
        match draw.item {
            SceneRef::Back(_) => counts.backs += 1,
            SceneRef::Obj(_) => counts.objects += 1,
            SceneRef::Tile(_) => counts.tiles += 1,
        }
    }
    cx.check_cancelled()?;
    let (width, height) = (w as u32, h as u32);
    Ok(RenderedMap {
        image: PngImage {
            width,
            height,
            bytes: wz_image::encode_png_rgba8(width, height, &rgba),
        },
        rgba,
        rect: MapRect::from_rect(rect),
        counts,
    })
}

/// 맵에 놓인 타일이나 오브젝트 하나([`map_layers`]).
#[derive(Debug)]
pub struct MapLayer {
    /// 타일이면 참, 오브젝트면 거짓.
    pub tile: bool,
    /// 월드 좌표의 왼쪽(`위치 - origin`).
    pub left: i32,
    /// 월드 좌표의 위쪽.
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// RGBA8(straight alpha). 좌우 반전은 이미 했다.
    pub rgba: Vec<u8>,
}

/// [`map_layers`] 가 내는 픽셀의 상한. 큰 그림을 아주 많이 놓은 맵이 메모리를 다 쓰지 않게 한다.
const LAYER_BYTES: usize = 2 << 30;

/// 맵의 오브젝트와 타일 첫 프레임을 그리는 순서대로 준다. `map.render` 와 같은 자리와 순서다.
/// 데이터에 그림이 없는 것은 뺀다.
///
/// # Errors
///
/// 데이터 루트를 열지 못하거나, 놓인 것이 너무 많거나 크거나, 취소되면 [`AppError`].
pub fn map_layers(
    engine: &Engine,
    root: &std::path::Path,
    map: &MapData,
    cx: &OpContext,
) -> Result<Vec<MapLayer>, AppError> {
    let ws = Workspace::open(root)?;
    let res = Resources::new(engine, cx, &ws);
    let failure: RefCell<Option<AppError>> = RefCell::default();
    let sprite_of = |item: SceneRef| {
        if matches!(item, SceneRef::Back(_)) || failure.borrow().is_some() {
            return None;
        }
        let (image, inner) = resource_of(map, item)?;
        res.sprite(&image, &inner).unwrap_or_else(|err| {
            *failure.borrow_mut() = Some(err);
            None
        })
    };
    let draws = map_scene::map_scene(map, RectI::new(0, 0, 0, 0), |item| {
        sprite_of(item).map(|s| s.info)
    })
    .map_err(too_large)?;
    let mut bytes = 0usize;
    let layers = draws
        .iter()
        .filter_map(|draw| {
            let sprite = sprite_of(draw.item)?;
            bytes = bytes.saturating_add(sprite.rgba.len());
            if bytes > LAYER_BYTES {
                let mut failure = failure.borrow_mut();
                failure.get_or_insert_with(|| {
                    AppError::invalid_input("맵에 놓인 그림이 너무 크다".to_owned())
                });
                return None;
            }
            let width = u32::try_from(sprite.info.width).ok().filter(|w| *w > 0)?;
            let mut rgba = sprite.rgba.clone();
            if draw.flip {
                for row in rgba.chunks_exact_mut(width as usize * 4) {
                    let (pixels, _) = row.as_chunks_mut::<4>();
                    pixels.reverse();
                }
            }
            Some(MapLayer {
                tile: matches!(draw.item, SceneRef::Tile(_)),
                left: draw.left,
                top: draw.top,
                width,
                height: u32::try_from(sprite.info.height).ok()?,
                rgba,
            })
        })
        .collect();
    match failure.into_inner() {
        Some(err) => Err(err),
        None => Ok(layers),
    }
}

/// `map.render`: 맵 장면 한 장(PNG, GPU 불필요).
#[derive(Debug)]
pub struct MapRender;

impl Operation for MapRender {
    const NAME: &'static str = "map.render";
    type Input = MapRenderInput;
    type Output = MapRenderOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "맵 장면 한 장(PNG). 배경·오브젝트·타일을 원본 MapRender 순서로 CPU 합성한다(생명체·포털 제외)",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: MapRenderInput,
        cx: &OpContext,
    ) -> Result<MapRenderOutput, AppError> {
        let map = render_map(engine, &input, cx)?;
        let png = cx.artifacts().store(&map.image.bytes, "image/png", "png")?;
        Ok(MapRenderOutput {
            width: map.image.width,
            height: map.image.height,
            rect: map.rect,
            counts: map.counts,
            png,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blit_clips_flips_and_blends_straight_alpha() {
        // 2x1 소스: 빨강(불투명), 파랑(반투명).
        let src = [255, 0, 0, 255, 0, 0, 255, 128];
        let mut dst = vec![0u8; 3 * 4];
        blit(&mut dst, 3, 1, &src, 2, 1, 1, 0, false, 255, &|| false);
        assert_eq!(&dst[4..8], &[255, 0, 0, 255]);
        // 빈 곳 위 반투명은 색은 그대로, 알파만 반.
        assert_eq!(&dst[8..12], &[0, 0, 255, 128]);

        // 반전하면 파랑이 왼쪽, 화면 밖(-1)은 잘린다.
        let mut dst = vec![0u8; 2 * 4];
        blit(&mut dst, 2, 1, &src, 2, 1, -1, 0, true, 255, &|| false);
        assert_eq!(&dst[0..4], &[255, 0, 0, 255]);
        assert_eq!(&dst[4..8], &[0, 0, 0, 0]);

        // 불투명 위 반투명은 섞인다.
        let mut dst = vec![255, 255, 255, 255];
        blit(
            &mut dst,
            1,
            1,
            &[0, 0, 0, 255],
            1,
            1,
            0,
            0,
            false,
            128,
            &|| false,
        );
        assert_eq!(dst, vec![127, 127, 127, 255]);

        // 월드 좌표가 i32 끝에 있어도 넘치지 않고 화면 밖으로 잘린다.
        let mut dst = vec![0u8; 4];
        let left = i64::from(0) - i64::from(i32::MIN);
        assert!(blit(
            &mut dst,
            1,
            1,
            &src,
            2,
            1,
            left,
            0,
            false,
            255,
            &|| false
        ));
        assert!(blit(
            &mut dst,
            1,
            1,
            &src,
            2,
            1,
            i64::from(i32::MIN) * 2,
            0,
            true,
            255,
            &|| false
        ));
        assert_eq!(dst, vec![0, 0, 0, 0]);

        // 취소되면 바로 멈춘다.
        let mut dst = vec![0u8; 4];
        assert!(!blit(&mut dst, 1, 1, &src, 2, 1, 0, 0, false, 255, &|| {
            true
        }));
        assert_eq!(dst, vec![0, 0, 0, 0]);
    }

    fn leaf(name: &str, value: ImageValue) -> Node {
        let mut node = Node::new(name);
        node.value = Some(value);
        node
    }

    fn parent(name: &str, children: Vec<Node>) -> Node {
        let mut node = Node::new(name);
        node.children = children;
        node
    }

    fn png(width: i32) -> ImageValue {
        ImageValue::Png(PngRef {
            width,
            height: 1,
            format: 2,
            scale: 0,
            pages: 0,
            unknown1: 0,
            data_len: 0,
            offset: 0,
            sub_property: None,
        })
    }

    #[test]
    fn find_canvas_follows_uol_chains_and_stops_on_loops() {
        // a/b/link1 -> link2 -> ../../c/0 (캔버스). 각 UOL 은 자기 부모 기준.
        let root = parent(
            "",
            vec![
                parent(
                    "a",
                    vec![parent(
                        "b",
                        vec![
                            leaf("link1", ImageValue::Uol("link2".into())),
                            leaf("link2", ImageValue::Uol("../../c/0".into())),
                        ],
                    )],
                ),
                parent("c", vec![leaf("0", png(7))]),
                parent(
                    "loop",
                    vec![
                        leaf("x", ImageValue::Uol("y".into())),
                        leaf("y", ImageValue::Uol("x".into())),
                    ],
                ),
            ],
        );
        let (_, found, path) = find_canvas(&root, &["a", "b", "link1"]).expect("chain resolves");
        assert_eq!(found.width, 7);
        // Unity 그림은 UOL 을 푼 경로로 찾는다.
        assert_eq!(path, ["c", "0"]);
        // 캔버스가 아닌 마디는 그 아래 `0`.
        let (_, _, path) = find_canvas(&root, &["c"]).expect("first frame");
        assert_eq!(path, ["c", "0"]);
        assert!(find_canvas(&root, &["loop", "x"]).is_none());
    }
}
