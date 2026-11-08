//! `TileMode.cs` + `BackItem.GetBackTileMode` + `GetMeshBack` 좌표/타일 계산.
//!
//! 원본 `FrmMapRender2.SceneRendering.cs:1363-1470` 의 `GetMeshBack` 중
//! XNA/배처와 무관한 부분(스크롤 오프셋, 월드 위치, 타일 인덱스 범위)만 옮겼다.
//!
//! # 원본 의미론
//!
//! - WZ `type` 값(0..7)은 `TileMode` 비트와 **다르다**:
//!   `type 4` → `Horizontal | ScrollHorizontal` (=5),
//!   `type 6` → `BothTile | ScrollHorizontal` (=7).
//! - 스크롤 오프셋은 `(double)rate * referenceDistance * time / 20000.0` 이고
//!   `tileDistance > 0` 이면 그 주기로 `%` 한다.
//!   `referenceDistance` 는 `w && explicitDistance != 0` 일 때 `|wx|`, 아니면 100.
//! - 타일 축이 아니면 카메라 비율 스크롤
//!   `center * (100 + r) / 100` 을 쓴다.
//! - 타일 범위는 `ScaledClipRect` + 스프라이트 경계(`flip` 이면 X 경계가
//!   `[-width, 0]` 으로 뒤집힌다)로 계산하고 좌/상에 -1, 우/하에 +2 여유를 둔다.

use crate::map_ui::RectI;

// ── `TileMode.cs` ─────────────────────────────────────────────────────

pub const TILE_NONE: u8 = 0;
pub const TILE_HORIZONTAL: u8 = 1;
pub const TILE_VERTICAL: u8 = 2;
pub const TILE_BOTH: u8 = 3;
pub const SCROLL_HORIZONTAL: u8 = 4;
pub const SCROLL_VERTICAL: u8 = 8;

/// `BackItem.GetBackTileMode(int type)` — WZ `type` → `TileMode` 비트.
pub fn tile_mode_from_type(ty: i32) -> u8 {
    match ty {
        0 => TILE_NONE,
        1 => TILE_HORIZONTAL,
        2 => TILE_VERTICAL,
        3 => TILE_BOTH,
        4 => TILE_HORIZONTAL | SCROLL_HORIZONTAL,
        5 => TILE_VERTICAL | SCROLL_VERTICAL,
        6 => TILE_BOTH | SCROLL_HORIZONTAL,
        7 => TILE_BOTH | SCROLL_VERTICAL,
        _ => TILE_NONE,
    }
}

/// `(mode & TILE_BOTH) != 0` — 타일 축이 하나라도 있는지.
pub fn is_tiled(mode: u8) -> bool {
    mode & TILE_BOTH != 0
}

// ── `GetMeshBack` ─────────────────────────────────────────────────────

/// 배경 한 개의 좌표/타일 파라미터 (`BackItem` 의 관련 필드).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackgroundParams {
    pub x: i32,
    pub y: i32,
    pub rx: i32,
    pub ry: i32,
    pub cx: i32,
    pub cy: i32,
    /// `BackItem.W` — 스크롤 기준 거리로 `wx/wy` 를 쓸지 여부.
    pub w: bool,
    pub wx: i32,
    pub wy: i32,
    /// `BackItem.View.FlowX/FlowY` (`flowX`/`flowY` 노드).
    pub flow_x: Option<i32>,
    pub flow_y: Option<i32>,
    /// [`tile_mode_from_type`] 결과 (`TileMode` 비트).
    pub tile_mode: u8,
    pub flip: bool,
}

/// 유효 타일 크기 — `cx`/`cy` 가 0 이면 스프라이트 크기로 채운다.
pub fn effective_tile_size(p: &BackgroundParams, sprite: [i32; 2]) -> (i32, i32) {
    let mut cx = p.cx;
    let mut cy = p.cy;
    if is_tiled(p.tile_mode) && (cx == 0 || cy == 0) {
        if cx == 0 {
            cx = sprite[0];
        }
        if cy == 0 {
            cy = sprite[1];
        }
    }
    (cx, cy)
}

/// `GetBackScrollOffset` — 시간 기반 스크롤 오프셋.
pub fn scroll_offset(
    p: &BackgroundParams,
    rate: i32,
    explicit_distance: i32,
    tile_distance: i32,
    millis: i32,
) -> f32 {
    let reference_distance = if p.w && explicit_distance != 0 {
        explicit_distance.abs()
    } else {
        100
    };
    let mut offset = rate as f64 * reference_distance as f64 * millis as f64 / 20_000.0;
    if tile_distance > 0 {
        offset %= tile_distance as f64;
    }
    offset as f32
}

/// `GetMeshBack` 의 월드 위치 (floor 적용 후).
///
/// `sprite` 는 프레임 크기다 (`cx`/`cy` 가 0 일 때 타일 주기를 채우는 데 쓴다).
pub fn background_position(
    p: &BackgroundParams,
    sprite: [i32; 2],
    camera_center: [f32; 2],
    millis: i32,
) -> [f32; 2] {
    let (cx, cy) = effective_tile_size(p, sprite);
    let mut x = p.x as f32;
    let mut y = p.y as f32;

    if p.flow_x.is_some() || p.flow_y.is_some() {
        let flow_x = p.flow_x.unwrap_or(0);
        let flow_y = p.flow_y.unwrap_or(0);
        if flow_x != 0 {
            x += scroll_offset(p, flow_x, p.wx, cx, millis);
        }
        if flow_y != 0 {
            y += scroll_offset(p, flow_y, p.wy, cy, millis);
        }
    } else {
        if p.tile_mode & SCROLL_HORIZONTAL != 0 {
            x += scroll_offset(p, p.rx, p.wx, cx, millis);
        } else {
            x += camera_center[0] * (100 + p.rx) as f32 / 100.0;
        }
        if p.tile_mode & SCROLL_VERTICAL != 0 {
            y += scroll_offset(p, p.ry, p.wy, cy, millis);
        } else {
            y += camera_center[1] * (100 + p.ry) as f32 / 100.0;
        }
    }

    [x.floor(), y.floor()]
}

/// `GetMeshBack` 의 타일 인덱스 범위 `(left, top, right, bottom)` (배타적).
///
/// `camera_rect` 는 `Camera.ScaledClipRect`, `sprite` 는 프레임 크기다.
/// 원본은 `cx`/`cy` 를 [`effective_tile_size`] 로 먼저 채운 뒤 쓴다.
pub fn tile_range(
    p: &BackgroundParams,
    position: [f32; 2],
    camera_rect: RectI,
    sprite: [i32; 2],
) -> (i32, i32, i32, i32) {
    let (cx, cy) = effective_tile_size(p, sprite);
    let (bounds_left, bounds_right, bounds_top, bounds_bottom) = if p.flip {
        (-sprite[0], 0, 0, sprite[1])
    } else {
        (0, sprite[0], 0, sprite[1])
    };

    let (l, r) = if p.tile_mode & TILE_HORIZONTAL != 0 && cx > 0 {
        let left = ((camera_rect.x as f32 - position[0] - bounds_right as f32) / cx as f32).floor()
            as i32
            - 1;
        let right = ((camera_rect.right() as f32 - position[0] - bounds_left as f32) / cx as f32)
            .ceil() as i32
            + 2;
        (left, right)
    } else {
        (0, 1)
    };

    let (t, b) = if p.tile_mode & TILE_VERTICAL != 0 && cy > 0 {
        let top = ((camera_rect.y as f32 - position[1] - bounds_bottom as f32) / cy as f32).floor()
            as i32
            - 1;
        let bottom = ((camera_rect.bottom() as f32 - position[1] - bounds_top as f32) / cy as f32)
            .ceil() as i32
            + 2;
        (top, bottom)
    } else {
        (0, 1)
    };

    (l, t, r, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(ty: i32) -> BackgroundParams {
        BackgroundParams {
            x: 10,
            y: 20,
            rx: -15,
            ry: -15,
            cx: 0,
            cy: 0,
            w: false,
            wx: 0,
            wy: 0,
            flow_x: None,
            flow_y: None,
            tile_mode: tile_mode_from_type(ty),
            flip: false,
        }
    }

    #[test]
    fn wz_type_maps_to_tile_mode_bits() {
        assert_eq!(tile_mode_from_type(0), TILE_NONE);
        assert_eq!(tile_mode_from_type(1), TILE_HORIZONTAL);
        assert_eq!(tile_mode_from_type(3), TILE_BOTH);
        // type 4 → Horizontal | ScrollHorizontal (5)
        assert_eq!(tile_mode_from_type(4), 5);
        // type 5 → Vertical | ScrollVertical (10)
        assert_eq!(tile_mode_from_type(5), 10);
        // type 6 → BothTile | ScrollHorizontal (7)
        assert_eq!(tile_mode_from_type(6), 7);
        // type 7 → BothTile | ScrollVertical (11)
        assert_eq!(tile_mode_from_type(7), 11);
        assert_eq!(tile_mode_from_type(9), TILE_NONE);
    }

    #[test]
    fn camera_ratio_scrolls_non_tile_axis() {
        let p = params(1);
        let pos = background_position(&p, [1, 1], [100.0, 200.0], 0);
        assert_eq!(pos, [10.0 + 85.0, 20.0 + 170.0]);
    }

    #[test]
    fn scroll_offset_uses_explicit_distance_when_w_set() {
        let mut p = params(4);
        p.w = true;
        p.wx = 300;
        assert_eq!(scroll_offset(&p, 10, p.wx, 0, 1000), 150.0);
        p.w = false;
        assert_eq!(scroll_offset(&p, 10, p.wx, 0, 1000), 50.0);
        // 타일 주기로 나머지 연산.
        assert_eq!(scroll_offset(&p, 10, 0, 40, 1000), 10.0);
    }

    #[test]
    fn scroll_modes_advance_with_time() {
        let mut p = params(4);
        p.rx = -10;
        p.cx = 100;
        let a = background_position(&p, [1, 1], [0.0, 0.0], 0);
        let b = background_position(&p, [1, 1], [0.0, 0.0], 1000);
        assert_ne!(a[0], b[0]);
        // 수직 스크롤 비트(type 5)도 시간에 따라 움직인다.
        let mut v = params(5);
        v.ry = -10;
        v.cy = 100;
        assert_ne!(
            background_position(&v, [1, 1], [0.0, 0.0], 0)[1],
            background_position(&v, [1, 1], [0.0, 0.0], 1000)[1]
        );
    }

    #[test]
    fn flow_overrides_tile_scroll() {
        let mut p = params(0);
        p.flow_x = Some(10);
        p.flow_y = None;
        let pos = background_position(&p, [1, 1], [1000.0, 1000.0], 1000);
        // 흐름이 있으면 X 는 시간 스크롤, Y 는 흐름이 없으므로 카메라 비율이
        // 아니라 flowY==0 이므로 그대로 y.
        assert_eq!(pos[0], (10.0f32 + 50.0).floor());
        assert_eq!(pos[1], 20.0);
    }

    #[test]
    fn effective_size_fills_zero_axis_when_tiled() {
        let p = params(3);
        assert_eq!(effective_tile_size(&p, [100, 50]), (100, 50));
        let mut cy_only = params(2);
        cy_only.cy = 40;
        assert_eq!(effective_tile_size(&cy_only, [100, 50]), (100, 40));
        // 타일이 없으면 채우지 않는다.
        let none = params(0);
        assert_eq!(effective_tile_size(&none, [100, 50]), (0, 0));
    }

    #[test]
    fn tile_range_covers_visible_world() {
        let p = params(1);
        let rect = RectI::new(0, 0, 800, 600);
        let (l, t, r, b) = tile_range(&p, [0.0, 0.0], rect, [100, 50]);
        assert_eq!((l, r), (-2, 10));
        assert_eq!((t, b), (0, 1));
    }

    #[test]
    fn flip_mirrors_horizontal_bounds() {
        let p = params(1);
        let rect = RectI::new(0, 0, 800, 600);
        let normal = tile_range(&p, [0.0, 0.0], rect, [100, 50]);
        let mut flipped = p;
        flipped.flip = true;
        let mirror = tile_range(&flipped, [0.0, 0.0], rect, [100, 50]);
        assert_ne!(normal.0, mirror.0);
        assert_ne!(normal.2, mirror.2);
    }
}
