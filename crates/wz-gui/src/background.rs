//! 맵 배경 레이어 렌더링 계산 (`BackItem.cs`, `GetMeshBack`).
//!
//! 텍스처/프레임 로딩은 `async_io::map_loader` 가 담당하고, 여기서는
//! 카메라 비율 스크롤, 시간 스크롤, 타일 범위를 계산한다. 순수 계산은
//! [`wz_db::map_background`] 로 옮겼고 (C# `mapmath` 하네스와 bit-exact 검증),
//! 이 모듈은 [`BackgroundLayer`] ↔ [`BackgroundParams`] 변환만 담당한다.

use wz_db::map_background::{self, BackgroundParams};
use wz_db::map_ui::RectI;

pub use wz_db::map_background::tile_mode_from_type;

/// 배경 표시 조건 (`IsBackVisible`).
///
/// - `screenMode == 0` → 항상 표시.
/// - `(screenMode & 2) != 0` 이고 해상도가 1024x768 이면 표시.
/// - 그 밖에는 `screenMode == display_mode + 1` 일 때만 표시.
///
/// 원본 `displayMode` 는 `Camera.DisplayMode` (0=800x600, 1=1024x768,
/// 2=1366x768, 3=디스플레이) 이다.
pub fn is_back_visible(layer: &BackgroundLayer, display_mode: i32, viewport: [i32; 2]) -> bool {
    if layer.screen_mode == 0 {
        return true;
    }
    if layer.screen_mode & 2 != 0 && viewport == [1024, 768] {
        return true;
    }
    layer.screen_mode == display_mode + 1
}

/// `Map/Back/<bS>.img` 에서 읽은 배경 한 개.
#[derive(Debug, Clone, Default)]
pub struct BackgroundLayer {
    pub x: i32,
    pub y: i32,
    pub rx: i32,
    pub ry: i32,
    pub cx: i32,
    pub cy: i32,
    /// `TileMode` 비트 (`tile_mode_from_type(raw type)` 결과).
    pub tile_mode: u8,
    /// `BackItem.W` — 스크롤 기준 거리로 `wx`/`wy` 사용 여부.
    pub w: bool,
    pub wx: i32,
    pub wy: i32,
    pub flow_x: Option<i32>,
    pub flow_y: Option<i32>,
    pub screen_mode: i32,
    pub flip: bool,
    pub alpha: u8,
    pub front: bool,
    /// 각 프레임 `(width, height, rgba)`.
    pub frames: Vec<(u32, u32, Vec<u8>)>,
    pub delays: Vec<u32>,
}

impl BackgroundLayer {
    pub fn width(&self) -> u32 {
        self.frames.first().map(|f| f.0).unwrap_or(0)
    }
    pub fn height(&self) -> u32 {
        self.frames.first().map(|f| f.1).unwrap_or(0)
    }

    /// 지정 프레임의 스프라이트 크기 (원본 `View.Bounds`).
    pub fn sprite_size(&self, frame: usize) -> [i32; 2] {
        let f = self.frames.get(frame).or_else(|| self.frames.first());
        f.map(|(w, h, _)| [*w as i32, *h as i32]).unwrap_or([0, 0])
    }

    /// 원본 `BackItem` 의 좌표/타일 필드만 뽑아낸다.
    pub fn params(&self) -> BackgroundParams {
        BackgroundParams {
            x: self.x,
            y: self.y,
            rx: self.rx,
            ry: self.ry,
            cx: self.cx,
            cy: self.cy,
            w: self.w,
            wx: self.wx,
            wy: self.wy,
            flow_x: self.flow_x,
            flow_y: self.flow_y,
            tile_mode: self.tile_mode,
            flip: self.flip,
        }
    }

    pub fn frame_at(&self, millis: f64) -> usize {
        if self.frames.len() <= 1 {
            return 0;
        }
        let total: u32 = if self.delays.len() == self.frames.len() {
            self.delays.iter().copied().sum()
        } else {
            self.frames.len() as u32 * 100
        }
        .max(1);
        let mut t = (millis.max(0.0) as u64 % total as u64) as u32;
        for (i, delay) in self.delays.iter().enumerate().take(self.frames.len()) {
            let delay = (*delay).max(1);
            if t < delay {
                return i;
            }
            t -= delay;
        }
        0
    }
}

/// 유효 타일 크기 (`GetMeshBack` 의 `cx`/`cy`).
pub fn effective_tile_size(layer: &BackgroundLayer) -> (i32, i32) {
    map_background::effective_tile_size(
        &layer.params(),
        [layer.width() as i32, layer.height() as i32],
    )
}

/// 배경의 월드 위치 (`GetMeshBack` 좌표 계산).
///
/// `sprite` 는 현재 프레임 크기, `camera_center` 는 `Camera.Center`.
pub fn background_position(
    layer: &BackgroundLayer,
    sprite: [i32; 2],
    camera_center: [f32; 2],
    millis: f64,
) -> [f32; 2] {
    map_background::background_position(&layer.params(), sprite, camera_center, millis as i32)
}

/// 화면에 그릴 타일 인덱스 범위 `(left, top, right, bottom)` (배타적).
///
/// `camera_rect` 는 `Camera.ScaledClipRect` 에 해당하는 월드 사각형이다.
pub fn tile_range(
    layer: &BackgroundLayer,
    position: [f32; 2],
    camera_rect: RectI,
    sprite: [i32; 2],
) -> (i32, i32, i32, i32) {
    map_background::tile_range(&layer.params(), position, camera_rect, sprite)
}

/// GUI 카메라(연속 줌)의 `ScaledClipRect` 대응.
///
/// 원본은 `Center` 가 스케일된 좌표이고 `ClipRect` 를 `Scale` 로 나눈다.
/// GUI 는 `Center` 가 월드 좌표이고 `zoom` 이 배율이므로 같은 식이 된다.
pub fn camera_world_rect(center: [f32; 2], viewport: [f32; 2], zoom: f32) -> RectI {
    let zoom = zoom.max(0.01);
    let half_w = viewport[0] / (2.0 * zoom);
    let half_h = viewport[1] / (2.0 * zoom);
    RectI::new(
        (center[0] - half_w) as i32,
        (center[1] - half_h) as i32,
        (viewport[0] / zoom) as i32,
        (viewport[1] / zoom) as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_db::map_background::TILE_HORIZONTAL;

    fn layer() -> BackgroundLayer {
        BackgroundLayer {
            x: 10,
            y: 20,
            rx: -15,
            ry: -15,
            cx: 2000,
            cy: 0,
            tile_mode: TILE_HORIZONTAL,
            alpha: 255,
            frames: vec![(100, 50, vec![0; 100 * 50 * 4])],
            delays: vec![100],
            ..Default::default()
        }
    }

    #[test]
    fn camera_ratio_scrolls_non_tile_axis() {
        let l = layer();
        let pos = background_position(&l, [100, 50], [100.0, 200.0], 0.0);
        assert_eq!(pos, [10.0 + 85.0, 20.0 + 170.0]);
    }

    #[test]
    fn tile_range_covers_visible_world() {
        let l = layer();
        let rect = camera_world_rect([0.0, 0.0], [800.0, 600.0], 1.0);
        let (lft, top, rgt, bot) = tile_range(&l, [0.0, 0.0], rect, [100, 50]);
        assert!(lft <= -1 && rgt >= 2);
        assert_eq!((top, bot), (0, 1));
    }

    #[test]
    fn scroll_mode_advances_with_time() {
        let mut l = layer();
        // type 4 = Horizontal | ScrollHorizontal.
        l.tile_mode = tile_mode_from_type(4);
        l.rx = -10;
        l.cx = 100;
        let a = background_position(&l, [100, 50], [0.0, 0.0], 0.0);
        let b = background_position(&l, [100, 50], [0.0, 0.0], 1000.0);
        assert!(a[0] != b[0]);
        // type 5 = Vertical | ScrollVertical (bit 8) 도 시간 스크롤이다.
        let mut v = layer();
        v.tile_mode = tile_mode_from_type(5);
        v.ry = -10;
        v.cy = 100;
        assert_ne!(
            background_position(&v, [100, 50], [0.0, 0.0], 0.0)[1],
            background_position(&v, [100, 50], [0.0, 0.0], 1000.0)[1]
        );
    }

    #[test]
    fn frame_selection_uses_delays() {
        let mut l = layer();
        l.frames.push((1, 1, vec![0; 4]));
        l.delays = vec![100, 200];
        assert_eq!(l.frame_at(50.0), 0);
        assert_eq!(l.frame_at(150.0), 1);
        assert_eq!(l.frame_at(350.0), 0);
    }
}
