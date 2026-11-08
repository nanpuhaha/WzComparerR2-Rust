//! `Camera.cs` 의 XNA 비의존 순수 계산 포트.
//!
//! 원본 `WzComparerR2.MapRender/Camera.cs` 는 `GraphicsDeviceManager` 에서
//! 뷰포트 크기만 읽고, 나머지는 정수 사각형/줌 레벨 계산이다. 여기서는
//! `graphics` 를 [`MapCamera::width`]/[`MapCamera::height`] 로 대체했다.
//!
//! 기존 [`wz_render::camera::Camera2D`] 는 wgpu 유니폼용 **연속 줌(f32)**
//! 카메라이고, 이 [`MapCamera`] 는 원본 UI/컬링 코드의 **이산 줌 레벨 +
//! 정수 ClipRect** 카메라다. 둘은 병행하며 서로의 API 를 깨지 않는다.
//!
//! # 원본에서 그대로 옮긴 함정
//!
//! - `ClipRect` 는 `(int)center.X - Width / 2` — 중심은 **버림**, 폭은
//!   **정수 나눗셈**이다.
//! - `ScaledClipRect` 는 정수 사각형을 만든 뒤 `Scale` 로 나눠 다시 버린다
//!   (중심에서 바로 나누는 것과 1px 차이가 난다).
//! - `CameraToWorld` 는 `int / float` 나눗셈 후 버림이라 음수에서 0 방향이다.
//! - `Scale` 은 `(float)Math.Pow(1.1, zoomLevel)` — 1.1 은 double 상수다.

use crate::map_ui::RectI;

/// 원본 `ChangeDisplayMode` 의 고정 해상도 표 (mode 3 은 런타임 디스플레이).
pub const DISPLAY_SIZES: [(i32, i32); 3] = [(800, 600), (1024, 768), (1366, 768)];

/// `Rectangle.Center.X/Y` (`X + Width / 2`, 정수 나눗셈).
fn rect_center(rect: &RectI) -> (i32, i32) {
    (rect.x + rect.width / 2, rect.y + rect.height / 2)
}

/// `MathHelper.Clamp(value, min, max)`.
fn clamp(value: f32, min: f32, max: f32) -> f32 {
    if value > max {
        max
    } else if value < min {
        min
    } else {
        value
    }
}

/// `WzComparerR2.MapRender.Camera` 대응 (XNA `GraphicsDeviceManager` 비의존).
#[derive(Debug, Clone, PartialEq)]
pub struct MapCamera {
    /// 카메라 중심의 월드 좌표 (`Camera.Center`).
    pub center: [f32; 2],
    /// 뷰포트 폭 (`GraphicsDeviceManager.PreferredBackBufferWidth`).
    pub width: i32,
    /// 뷰포트 높이.
    pub height: i32,
    /// 월드 경계 (`Camera.WorldRect`). `use_world_rect` 가 켜지면 그대로 클립된다.
    pub world_rect: RectI,
    pub use_world_rect: bool,
    /// 이산 줌 레벨 (`Scale = 1.1^zoomLevel`).
    pub zoom_level: i32,
    /// 월드 경계로 중심을 클램프할지 여부 (`Camera.AdjustRectEnabled`).
    pub adjust_rect_enabled: bool,
}

impl Default for MapCamera {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            width: DISPLAY_SIZES[0].0,
            height: DISPLAY_SIZES[0].1,
            world_rect: RectI::default(),
            use_world_rect: false,
            zoom_level: 0,
            adjust_rect_enabled: true,
        }
    }
}

impl MapCamera {
    pub fn new(width: i32, height: i32, center: [f32; 2]) -> Self {
        Self {
            width,
            height,
            center,
            ..Default::default()
        }
    }

    /// `Camera.Scale` — `(float)Math.Pow(1.1, zoomLevel)`.
    pub fn scale(&self) -> f32 {
        (1.1f64).powf(self.zoom_level as f64) as f32
    }

    /// `Camera.ClipRect` — 화면(스케일된 좌표계) 사각형.
    pub fn clip_rect(&self) -> RectI {
        if self.use_world_rect {
            self.world_rect
        } else {
            RectI::new(
                self.center[0] as i32 - self.width / 2,
                self.center[1] as i32 - self.height / 2,
                self.width,
                self.height,
            )
        }
    }

    /// `Camera.ScaledClipRect` — 클립 사각형을 줌으로 나눈 월드 사각형.
    pub fn scaled_clip_rect(&self) -> RectI {
        let rect = self.clip_rect();
        let scale = self.scale();
        RectI::new(
            (rect.x as f32 / scale) as i32,
            (rect.y as f32 / scale) as i32,
            (rect.width as f32 / scale) as i32,
            (rect.height as f32 / scale) as i32,
        )
    }

    /// `Camera.Origin` — 클립 사각형 좌상단 (float).
    pub fn origin(&self) -> [f32; 2] {
        let rect = self.clip_rect();
        [rect.x as f32, rect.y as f32]
    }

    /// `Camera.AdjustToWorldRect` — 중심을 월드 경계 안으로 클램프한다.
    ///
    /// 원본은 `useWorldRect` 이거나 `AdjustRectEnabled == false` 면 아무 것도
    /// 하지 않는다.
    pub fn adjust_to_world_rect(&mut self) {
        if self.use_world_rect {
            return;
        }
        if !self.adjust_rect_enabled {
            return;
        }
        let scale = self.scale();
        let half_w = (self.width / 2) as f32;
        let half_h = (self.height / 2) as f32;
        let (cx, cy) = rect_center(&self.world_rect);

        if self.width as f32 > self.world_rect.width as f32 * scale {
            self.center[0] = cx as f32 * scale;
        } else {
            self.center[0] = clamp(
                self.center[0],
                self.world_rect.x as f32 * scale + half_w,
                self.world_rect.right() as f32 * scale - half_w,
            );
        }

        if self.height as f32 > self.world_rect.height as f32 * scale {
            self.center[1] = cy as f32 * scale;
        } else {
            self.center[1] = clamp(
                self.center[1],
                self.world_rect.y as f32 * scale + half_h,
                self.world_rect.bottom() as f32 * scale - half_h,
            );
        }
    }

    /// `Camera.MeasureDrawingRect` — 스프라이트 그리기 사각형 (버림).
    ///
    /// `flip_x` 면 X 원점을 텍스처 폭 기준으로 뒤집는다.
    pub fn measure_drawing_rect(
        width: i32,
        height: i32,
        position: [f32; 2],
        origin: [f32; 2],
        flip_x: bool,
    ) -> RectI {
        let x = if flip_x {
            (position[0] + origin[0] - width as f32) as i32
        } else {
            (position[0] - origin[0]) as i32
        };
        let y = (position[1] - origin[1]) as i32;
        RectI::new(x, y, width, height)
    }

    /// `Camera.CheckSpriteVisible` — 그리기 사각형과 클립 사각형의 교차.
    ///
    /// 원본 `CheckSpriteVisible(frame, position, flip, out drawingRect)` 의
    /// `frame.Texture == null → false` 조건은 텍스처 크기를 인자로 받는
    /// 여기서는 호출자 몫이다 (`width/height <= 0` 이면 보이지 않음).
    pub fn check_sprite_visible(
        &self,
        size: [i32; 2],
        position: [f32; 2],
        origin: [f32; 2],
        flip_x: bool,
    ) -> bool {
        if size[0] <= 0 || size[1] <= 0 {
            return false;
        }
        let drawing = Self::measure_drawing_rect(size[0], size[1], position, origin, flip_x);
        self.clip_rect().intersects(&drawing)
    }

    /// `Camera.CheckSpriteVisible` 의 `out` 사각형까지 돌려주는 버전.
    pub fn sprite_visible_rect(
        &self,
        size: [i32; 2],
        position: [f32; 2],
        origin: [f32; 2],
        flip_x: bool,
    ) -> (bool, RectI) {
        let drawing = Self::measure_drawing_rect(size[0], size[1], position, origin, flip_x);
        let visible = size[0] > 0 && size[1] > 0 && self.clip_rect().intersects(&drawing);
        (visible, drawing)
    }

    /// `Camera.CameraToWorld` — 화면 점 → 월드 점.
    pub fn camera_to_world(&self, point: [i32; 2]) -> [i32; 2] {
        let rect = self.clip_rect();
        self.divide_by_scale([point[0] + rect.x, point[1] + rect.y])
    }

    /// `Camera.DivideByScale` — `(int)(p / Scale)` (0 방향 버림).
    pub fn divide_by_scale(&self, point: [i32; 2]) -> [i32; 2] {
        let scale = self.scale();
        [
            (point[0] as f32 / scale) as i32,
            (point[1] as f32 / scale) as i32,
        ]
    }

    /// `ChangeDisplayMode` 의 고정 해상도 (mode 0~2). 그 밖은 `None`.
    pub fn display_mode_size(mode: i32) -> Option<(i32, i32)> {
        DISPLAY_SIZES.get(mode as usize).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> MapCamera {
        MapCamera::new(800, 600, [400.0, 300.0])
    }

    #[test]
    fn clip_rect_truncates_center_and_halves_int() {
        let mut cam = camera();
        cam.center = [400.7, 300.9];
        assert_eq!(cam.clip_rect(), RectI::new(0, 0, 800, 600));
        cam.center = [-3.7, -0.5];
        assert_eq!(cam.clip_rect(), RectI::new(-403, -300, 800, 600));
        // 홀수 폭은 정수 나눗셈으로 절반이 버려진다.
        cam.width = 801;
        assert_eq!(cam.clip_rect().x, -3 - 400);
    }

    #[test]
    fn scale_uses_discrete_levels() {
        let mut cam = camera();
        assert_eq!(cam.scale(), 1.0);
        cam.zoom_level = 3;
        assert_eq!(cam.scale(), (1.1f64).powf(3.0) as f32);
        cam.zoom_level = -2;
        assert!(cam.scale() < 1.0);
    }

    #[test]
    fn scaled_clip_rect_divides_integer_rect() {
        let mut cam = camera();
        cam.zoom_level = 1;
        let scaled = cam.scaled_clip_rect();
        let scale = cam.scale();
        assert_eq!(scaled.x, (0.0f32 / scale) as i32);
        assert_eq!(scaled.width, (800.0f32 / scale) as i32);
    }

    #[test]
    fn adjust_clamps_center_inside_world() {
        let mut cam = camera();
        cam.world_rect = RectI::new(0, 0, 2000, 1200);
        cam.center = [-100.0, 5000.0];
        cam.adjust_to_world_rect();
        assert_eq!(cam.center, [400.0, 1200.0 - 300.0]);
        // 월드가 뷰포트보다 작으면 중앙 고정.
        cam.world_rect = RectI::new(0, 0, 400, 200);
        cam.center = [0.0, 0.0];
        cam.adjust_to_world_rect();
        assert_eq!(cam.center, [200.0, 100.0]);
    }

    #[test]
    fn adjust_respects_flags() {
        let mut cam = camera();
        cam.world_rect = RectI::new(0, 0, 2000, 1200);
        cam.center = [-100.0, -100.0];
        cam.adjust_rect_enabled = false;
        cam.adjust_to_world_rect();
        assert_eq!(cam.center, [-100.0, -100.0]);
        cam.adjust_rect_enabled = true;
        cam.use_world_rect = true;
        cam.adjust_to_world_rect();
        assert_eq!(cam.center, [-100.0, -100.0]);
    }

    #[test]
    fn measure_drawing_rect_handles_flip() {
        let rect = MapCamera::measure_drawing_rect(10, 20, [100.0, 50.0], [3.0, 4.0], false);
        assert_eq!(rect, RectI::new(97, 46, 10, 20));
        let flipped = MapCamera::measure_drawing_rect(10, 20, [100.0, 50.0], [3.0, 4.0], true);
        assert_eq!(flipped, RectI::new(93, 46, 10, 20));
    }

    #[test]
    fn sprite_culling_uses_clip_rect() {
        let cam = camera();
        assert!(cam.check_sprite_visible([10, 10], [405.0, 305.0], [5.0, 5.0], false));
        assert!(!cam.check_sprite_visible([10, 10], [900.0, 305.0], [5.0, 5.0], false));
        assert!(!cam.check_sprite_visible([0, 10], [405.0, 305.0], [5.0, 5.0], false));
        let (visible, rect) = cam.sprite_visible_rect([10, 10], [900.0, 305.0], [5.0, 5.0], false);
        assert!(!visible);
        assert_eq!(rect, RectI::new(895, 300, 10, 10));
    }

    #[test]
    fn camera_to_world_truncates_toward_zero() {
        let mut cam = camera();
        cam.center = [400.0, 300.0];
        assert_eq!(cam.camera_to_world([0, 0]), [0, 0]);
        cam.zoom_level = 1;
        let p = cam.camera_to_world([-7, -7]);
        assert_eq!(
            p,
            [
                (-7.0f32 / cam.scale()) as i32,
                (-7.0f32 / cam.scale()) as i32
            ]
        );
    }
}
