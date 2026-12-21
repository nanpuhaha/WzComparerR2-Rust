//! 맵 장면의 그리기 목록 — GPU 없이 쓰는 장면 구성(#101).
//!
//! 원본 `MapScene` 의 노드 순서와 `FrmMapRender2.GetDrawableItems` 의 정렬을 옮겼다.
//!
//! - 순서: 뒤 배경(`Back`) → 레이어 0..=7(각각 `Obj` → `Tile`) → 앞 배경(`Front`).
//!   생명체·포털·반응체·파티클은 아직 넣지 않는다.
//! - 한 컨테이너 안에서는 `(Z0, Z1)` 오름차순, 같으면 원래 순서(`MeshItem.CompareTo` +
//!   안정 정렬). 배경은 `(index, -1)`, 오브젝트는 `(z, index)`, 타일은 `(프레임 z, index)`.
//! - 배경 좌표는 [`crate::map_background`] 의 `GetMeshBack` 포트를 그대로 쓴다.
//!
//! 스프라이트(크기·origin·z)는 부르는 쪽이 [`SceneRef`] 로 찾아 준다. 그래서 이 모듈은 WZ 를
//! 읽지 않고, CLI·MCP 의 `map.render` 와 GUI 가 같은 순서를 쓴다.

use crate::map::MapData;
use crate::map_background::{self as bg, BackgroundParams};
use crate::map_ui::RectI;

/// 장면 항목 하나. 값은 [`MapData`] 의 해당 벡터 위치다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SceneRef {
    /// `map.backgrounds[i]`.
    Back(usize),
    /// `map.objects[i]`.
    Obj(usize),
    /// `map.tiles[i]`.
    Tile(usize),
}

/// 스프라이트 한 장(첫 프레임)의 크기와 기준점.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SceneSprite {
    pub width: i32,
    pub height: i32,
    /// 캔버스 `origin`. 그리는 왼쪽 위는 `위치 - origin` 이다.
    pub origin: (i32, i32),
    /// 캔버스 `z`. 타일 정렬에만 쓴다.
    pub z: i32,
}

/// 그릴 스프라이트 한 번.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneDraw {
    pub item: SceneRef,
    /// 월드 좌표의 왼쪽 위.
    pub left: i32,
    /// 월드 좌표의 왼쪽 위.
    pub top: i32,
    pub width: i32,
    pub height: i32,
    /// 좌우 반전.
    pub flip: bool,
    /// 불투명도(0..=255).
    pub alpha: u8,
}

/// 왼쪽 위 좌표. 반전이면 origin 도 거울처럼 뒤집힌다(XNA `SpriteEffects.FlipHorizontally`).
fn top_left(x: i32, y: i32, sprite: &SceneSprite, flip: bool) -> (i32, i32) {
    // 파일 값이 i32 끝에 있어도 넘치지 않게 포화 연산을 쓴다.
    let ox = if flip {
        sprite.width.saturating_sub(sprite.origin.0)
    } else {
        sprite.origin.0
    };
    (x.saturating_sub(ox), y.saturating_sub(sprite.origin.1))
}

/// 레이어(오브젝트·타일)의 그리기 순서. 레이어 0..=7, 각 레이어에서 오브젝트 다음 타일.
///
/// `tile_z` 는 타일 스프라이트의 z 다(찾지 못하면 0). 배경은 들어가지 않는다.
pub fn layer_order(map: &MapData, mut tile_z: impl FnMut(usize) -> i32) -> Vec<SceneRef> {
    let mut out = Vec::with_capacity(map.objects.len() + map.tiles.len());
    for layer in 0..=7 {
        let mut objs: Vec<(i32, i64, usize)> = map
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.layer == layer)
            .map(|(i, o)| (o.z, o.index as i64, i))
            .collect();
        objs.sort_by_key(|&(z0, z1, _)| (z0, z1));
        out.extend(objs.into_iter().map(|(_, _, i)| SceneRef::Obj(i)));

        let mut tiles: Vec<(i32, i64, usize)> = map
            .tiles
            .iter()
            .enumerate()
            .filter(|(_, t)| t.layer == layer)
            .map(|(i, t)| (tile_z(i), t.index as i64, i))
            .collect();
        tiles.sort_by_key(|&(z0, z1, _)| (z0, z1));
        out.extend(tiles.into_iter().map(|(_, _, i)| SceneRef::Tile(i)));
    }
    out
}

/// 배경의 `screenMode` 표시 조건. 헤드리스 렌더는 표시 모드가 없으니 0 만 그린다
/// (`IsBackVisible` 의 `screenMode == 0` 분기).
fn back_visible(screen_mode: i32) -> bool {
    screen_mode == 0
}

/// 한 장면이 펼칠 수 있는 그리기 항목 수 상한. 작은 캔버스를 큰 사각형에 타일로 깔면
/// 반복마다 항목이 하나씩 생기므로, 합성 전에 목록이 메모리를 다 쓰지 않게 막는다.
pub const MAX_SCENE_DRAWS: usize = 1 << 21;

/// 그리기 항목이 [`MAX_SCENE_DRAWS`] 를 넘는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneTooLarge {
    /// 넘기 직전까지 셌거나 더하려던 항목 수(최소치).
    pub draws: u64,
}

impl std::fmt::Display for SceneTooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "그리기 항목이 너무 많다: {}개 이상 (상한 {MAX_SCENE_DRAWS})",
            self.draws
        )
    }
}

impl std::error::Error for SceneTooLarge {}

fn back_params(back: &crate::map::BackItem) -> BackgroundParams {
    BackgroundParams {
        x: back.x,
        y: back.y,
        rx: back.rx,
        ry: back.ry,
        cx: back.cx,
        cy: back.cy,
        w: back.w,
        wx: back.wx,
        wy: back.wy,
        flow_x: back.flow_x,
        flow_y: back.flow_y,
        tile_mode: bg::tile_mode_from_type(back.tile_mode),
        flip: back.flip,
    }
}

/// 배경 하나를 `camera` 에 맞춰 펼친 그리기 목록(시각 0).
fn push_back(
    out: &mut Vec<SceneDraw>,
    map: &MapData,
    i: usize,
    sprite: &SceneSprite,
    camera: RectI,
) -> Result<(), SceneTooLarge> {
    let back = &map.backgrounds[i];
    let params = back_params(back);
    let size = [sprite.width, sprite.height];
    let center = [
        (camera.x + camera.width / 2) as f32,
        (camera.y + camera.height / 2) as f32,
    ];
    let pos = bg::background_position(&params, size, center, 0);
    let (cx, cy) = bg::effective_tile_size(&params, size);
    let (l, t, r, b) = if bg::is_tiled(params.tile_mode) {
        // 원본은 `View.Bounds`(origin 을 뺀 경계, 반전이면 `X = -Right`)로 범위를 잡는다.
        // `tile_range` 는 origin 없는 경계를 쓰므로, 그 차이만큼 위치를 옮겨 넘긴다.
        let shift_x = if back.flip {
            sprite.origin.0
        } else {
            -sprite.origin.0
        };
        let shifted = [pos[0] + shift_x as f32, pos[1] - sprite.origin.1 as f32];
        bg::tile_range(&params, shifted, camera, size)
    } else {
        (0, 0, 1, 1)
    };
    let count = i64::from((r - l).max(0)) * i64::from((b - t).max(0));
    let total = out.len() as u64 + count.max(0) as u64;
    if total > MAX_SCENE_DRAWS as u64 {
        return Err(SceneTooLarge { draws: total });
    }
    out.reserve(count as usize);
    let alpha = back.alpha.clamp(0, 255) as u8;
    for ty in t..b {
        for tx in l..r {
            let x = (pos[0] as i32).saturating_add(tx.saturating_mul(cx));
            let y = (pos[1] as i32).saturating_add(ty.saturating_mul(cy));
            let (left, top) = top_left(x, y, sprite, back.flip);
            out.push(SceneDraw {
                item: SceneRef::Back(i),
                left,
                top,
                width: sprite.width,
                height: sprite.height,
                flip: back.flip,
                alpha,
            });
        }
    }
    Ok(())
}

fn backs(map: &MapData, front: bool) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..map.backgrounds.len())
        .filter(|&i| {
            map.backgrounds[i].front == front && back_visible(map.backgrounds[i].screen_mode)
        })
        .collect();
    idx.sort_by_key(|&i| map.backgrounds[i].index);
    idx
}

/// 장면 전체의 그리기 목록. `camera` 는 렌더할 월드 사각형이다(배경 시차·타일 범위에 쓴다).
///
/// `sprite` 가 `None` 을 돌려준 항목(리소스 없음·스파인 등)은 건너뛴다.
///
/// # Errors
///
/// 타일 배경을 펼친 항목이 [`MAX_SCENE_DRAWS`] 를 넘으면 [`SceneTooLarge`].
pub fn map_scene(
    map: &MapData,
    camera: RectI,
    mut sprite: impl FnMut(SceneRef) -> Option<SceneSprite>,
) -> Result<Vec<SceneDraw>, SceneTooLarge> {
    let mut sprites = std::collections::HashMap::new();
    let mut get = |r: SceneRef| *sprites.entry(r).or_insert_with(|| sprite(r));

    let mut out = Vec::new();
    for i in backs(map, false) {
        if let Some(s) = get(SceneRef::Back(i)) {
            push_back(&mut out, map, i, &s, camera)?;
        }
    }
    let order = layer_order(map, |i| get(SceneRef::Tile(i)).map_or(0, |s| s.z));
    for r in order {
        let Some(s) = get(r) else { continue };
        let (x, y, flip) = match r {
            SceneRef::Obj(i) => (map.objects[i].x, map.objects[i].y, map.objects[i].flip),
            SceneRef::Tile(i) => (map.tiles[i].x, map.tiles[i].y, false),
            SceneRef::Back(_) => continue,
        };
        let (left, top) = top_left(x, y, &s, flip);
        out.push(SceneDraw {
            item: r,
            left,
            top,
            width: s.width,
            height: s.height,
            flip,
            alpha: 255,
        });
    }
    for i in backs(map, true) {
        if let Some(s) = get(SceneRef::Back(i)) {
            push_back(&mut out, map, i, &s, camera)?;
        }
    }
    Ok(out)
}

/// 오브젝트·타일이 차지하는 월드 사각형(배경 제외). 맵에 `VRLeft` 등이 없을 때 렌더 범위로 쓴다.
pub fn layer_bounds(draws: &[SceneDraw]) -> Option<RectI> {
    let mut it = draws
        .iter()
        .filter(|d| !matches!(d.item, SceneRef::Back(_)) && d.width > 0 && d.height > 0);
    let first = it.next()?;
    let (mut l, mut t, mut r, mut b) = (
        first.left,
        first.top,
        first.left.saturating_add(first.width),
        first.top.saturating_add(first.height),
    );
    for d in it {
        l = l.min(d.left);
        t = t.min(d.top);
        r = r.max(d.left.saturating_add(d.width));
        b = b.max(d.top.saturating_add(d.height));
    }
    Some(RectI::new(l, t, r.saturating_sub(l), b.saturating_sub(t)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{BackItem, ObjItem, TileItem};

    fn obj(layer: usize, index: usize, z: i32) -> ObjItem {
        ObjItem {
            layer,
            index,
            z,
            x: 10,
            y: 20,
            ..Default::default()
        }
    }

    fn tile(layer: usize, index: usize) -> TileItem {
        TileItem {
            layer,
            index,
            ..Default::default()
        }
    }

    #[test]
    fn layers_draw_objects_then_tiles_sorted_by_z_then_index() {
        let map = MapData {
            objects: vec![obj(1, 0, 5), obj(0, 2, 3), obj(0, 1, 3), obj(0, 0, 9)],
            tiles: vec![tile(0, 0), tile(0, 1), tile(1, 0)],
            ..Default::default()
        };
        // 타일 0 의 z 가 더 커서 타일 1 뒤에 그린다.
        let order = layer_order(&map, |i| if i == 0 { 2 } else { 1 });
        use SceneRef::{Obj, Tile};
        assert_eq!(
            order,
            vec![Obj(2), Obj(1), Obj(3), Tile(1), Tile(0), Obj(0), Tile(2)]
        );
    }

    #[test]
    fn scene_puts_backs_around_layers_and_applies_origin_and_flip() {
        let mut flipped = obj(0, 0, 0);
        flipped.flip = true;
        let map = MapData {
            objects: vec![obj(0, 1, 0), flipped],
            backgrounds: vec![
                BackItem {
                    index: 1,
                    front: true,
                    rx: -100,
                    ry: -100,
                    alpha: 128,
                    ..Default::default()
                },
                BackItem {
                    index: 0,
                    rx: -100,
                    ry: -100,
                    alpha: 255,
                    ..Default::default()
                },
                BackItem {
                    index: 2,
                    screen_mode: 1,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let sprite = SceneSprite {
            width: 6,
            height: 4,
            origin: (2, 3),
            z: 0,
        };
        let draws = map_scene(&map, RectI::new(0, 0, 100, 100), |_| Some(sprite)).unwrap();
        let items: Vec<SceneRef> = draws.iter().map(|d| d.item).collect();
        assert_eq!(
            items,
            vec![
                SceneRef::Back(1),
                SceneRef::Obj(1),
                SceneRef::Obj(0),
                SceneRef::Back(0)
            ]
        );
        // 배경: rx=ry=-100 이면 카메라와 상관없이 (x, y) - origin.
        assert_eq!((draws[0].left, draws[0].top), (-2, -3));
        // 오브젝트: (10, 20) - origin, 반전이면 origin.x 가 width - origin.x 로.
        // `objects[1]` 은 index 0 이라 먼저 그린다.
        assert_eq!((draws[1].left, draws[1].top, draws[1].flip), (6, 17, true));
        assert_eq!((draws[2].left, draws[2].top, draws[2].flip), (8, 17, false));
        assert_eq!(draws[3].alpha, 128);
    }

    #[test]
    fn tiled_back_covers_the_camera() {
        let map = MapData {
            backgrounds: vec![BackItem {
                tile_mode: 1,
                rx: -100,
                ry: -100,
                alpha: 255,
                ..Default::default()
            }],
            ..Default::default()
        };
        let sprite = SceneSprite {
            width: 10,
            height: 10,
            ..Default::default()
        };
        let camera = RectI::new(0, 0, 50, 10);
        let draws = map_scene(&map, camera, |_| Some(sprite)).unwrap();
        let min = draws.iter().map(|d| d.left).min().unwrap();
        let max = draws.iter().map(|d| d.left + d.width).max().unwrap();
        assert!(min <= 0 && max >= 50, "{min}..{max}");
        assert!(draws.iter().all(|d| d.top == 0));
    }

    #[test]
    fn tiny_tiled_back_over_a_huge_camera_is_refused() {
        let map = MapData {
            backgrounds: vec![BackItem {
                tile_mode: 3,
                rx: -100,
                ry: -100,
                alpha: 255,
                ..Default::default()
            }],
            ..Default::default()
        };
        let sprite = SceneSprite {
            width: 1,
            height: 1,
            ..Default::default()
        };
        let err = map_scene(&map, RectI::new(0, 0, 8192, 8192), |_| Some(sprite)).unwrap_err();
        assert!(err.draws > MAX_SCENE_DRAWS as u64, "{err}");
        // 같은 배경도 작은 사각형이면 그린다.
        let draws = map_scene(&map, RectI::new(0, 0, 64, 64), |_| Some(sprite)).unwrap();
        assert!(draws.len() >= 64 * 64);
    }

    #[test]
    fn tiled_back_range_accounts_for_origin_and_flip() {
        for flip in [false, true] {
            let map = MapData {
                backgrounds: vec![BackItem {
                    tile_mode: 1,
                    rx: -100,
                    ry: -100,
                    alpha: 255,
                    flip,
                    ..Default::default()
                }],
                ..Default::default()
            };
            let sprite = SceneSprite {
                width: 10,
                height: 10,
                origin: (100, 0),
                z: 0,
            };
            let camera = RectI::new(0, 0, 50, 10);
            let draws = map_scene(&map, camera, |_| Some(sprite)).unwrap();
            for x in 0..50 {
                assert!(
                    draws.iter().any(|d| d.left <= x && x < d.left + d.width),
                    "flip={flip}: x={x} 가 덮이지 않는다"
                );
            }
        }
    }

    #[test]
    fn bounds_skip_backs() {
        let draws = [
            SceneDraw {
                item: SceneRef::Back(0),
                left: -1000,
                top: -1000,
                width: 10,
                height: 10,
                flip: false,
                alpha: 255,
            },
            SceneDraw {
                item: SceneRef::Obj(0),
                left: 5,
                top: -3,
                width: 10,
                height: 4,
                flip: false,
                alpha: 255,
            },
            SceneDraw {
                item: SceneRef::Tile(0),
                left: -2,
                top: 0,
                width: 3,
                height: 9,
                flip: false,
                alpha: 255,
            },
        ];
        assert_eq!(layer_bounds(&draws), Some(RectI::new(-2, -3, 17, 12)));
        assert_eq!(layer_bounds(&draws[..1]), None);
    }
}
