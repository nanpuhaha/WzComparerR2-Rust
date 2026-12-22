//! 미니맵 / 월드맵 UI 기하 계산 (`UIMinimap2.cs`, `UIMiniMap.cs`, `UIWorldMap.cs`).
//!
//! 위젯/이벤트(WinForms·EmptyKeys)는 포팅 대상이 아니므로, 원본이 화면에
//! 그리기 위해 계산하는 **순수 좌표/상태**만 옮긴다. C# 의존 동작을 그대로
//! 유지해야 하는 지점:
//!
//! - `Math.Round(float)` = **은행가 반올림** ([`round_half_even`]).
//! - `texture.Width / 2` 는 `int / int` → **정수 나눗셈** (홀수 크기에서 0.5 차이).
//! - `MathHelper.Clamp` = `min(max(v, lo), hi)`.
//! - `Rectangle.Contains` = 오른쪽/아래 경계 제외, `Rect.Contains` = 경계 포함.
//! - `Camera.ScaledClipRect` = 카메라 월드 사각형(줌 나눈 값).
//!
//! 미니맵 캔버스는 **스케일되지 않는다.** 컨트롤(맵 영역)이 캔버스보다 작으면
//! 카메라를 따라 스크롤하고 가장자리에서 클램프한다 ([`minimap_canvas_offset`]).
//! 원본에서 `MiniMap.mag` 는 UI 코드가 읽지 않으므로 여기서도 쓰지 않는다.

use crate::controls_input::round_half_even;

/// C# `Rect`(double) 대응. 경계 판정은 **포함**(WPF/EmptyKeys 의미론).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    /// `Rect.Contains(PointF)` — 오른쪽/아래 경계를 **포함**한다.
    pub fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 <= self.right() && p.1 >= self.y && p.1 <= self.bottom()
    }

    pub fn intersects(&self, other: &RectF) -> bool {
        self.x <= other.right()
            && other.x <= self.right()
            && self.y <= other.bottom()
            && other.y <= self.bottom()
    }
}

/// C# `System.Drawing.Rectangle` 대응. 경계 판정은 **제외**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl RectI {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// `Rectangle.Contains` — 오른쪽/아래 경계를 **제외**한다.
    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.x && p.0 < self.right() && p.1 >= self.y && p.1 < self.bottom()
    }

    pub fn intersects(&self, other: &RectI) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub fn as_f32(&self) -> RectF {
        RectF::new(
            self.x as f32,
            self.y as f32,
            self.width as f32,
            self.height as f32,
        )
    }
}

// ── 9-patch 프레임 (`UIGraphics.LayoutNinePatch`) ─────────────────────

/// 9-patch 조각 (`INinePatchResource` 의 `NW`..`SE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NinePart {
    Nw,
    N,
    Ne,
    W,
    C,
    E,
    Sw,
    S,
    Se,
}

impl NinePart {
    /// WZ UI 이미지에서 쓰는 이름(`nw`, `n`, … `se`).
    pub fn wz_name(self) -> &'static str {
        match self {
            Self::Nw => "nw",
            Self::N => "n",
            Self::Ne => "ne",
            Self::W => "w",
            Self::C => "c",
            Self::E => "e",
            Self::Sw => "sw",
            Self::S => "s",
            Self::Se => "se",
        }
    }

    pub const ALL: [Self; 9] = [
        Self::Nw,
        Self::N,
        Self::Ne,
        Self::W,
        Self::C,
        Self::E,
        Self::Sw,
        Self::S,
        Self::Se,
    ];
}

/// 조각별 텍스처 크기(너비, 높이). 없는 조각은 `(0, 0)`(C# `GetSize(null)` = `Point.Zero`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NinePatchSizes {
    pub nw: (i32, i32),
    pub n: (i32, i32),
    pub ne: (i32, i32),
    pub w: (i32, i32),
    pub c: (i32, i32),
    pub e: (i32, i32),
    pub sw: (i32, i32),
    pub s: (i32, i32),
    pub se: (i32, i32),
}

impl NinePatchSizes {
    pub fn get(&self, part: NinePart) -> (i32, i32) {
        match part {
            NinePart::Nw => self.nw,
            NinePart::N => self.n,
            NinePart::Ne => self.ne,
            NinePart::W => self.w,
            NinePart::C => self.c,
            NinePart::E => self.e,
            NinePart::Sw => self.sw,
            NinePart::S => self.s,
            NinePart::Se => self.se,
        }
    }

    pub fn set(&mut self, part: NinePart, size: (i32, i32)) {
        let slot = match part {
            NinePart::Nw => &mut self.nw,
            NinePart::N => &mut self.n,
            NinePart::Ne => &mut self.ne,
            NinePart::W => &mut self.w,
            NinePart::C => &mut self.c,
            NinePart::E => &mut self.e,
            NinePart::Sw => &mut self.sw,
            NinePart::S => &mut self.s,
            NinePart::Se => &mut self.se,
        };
        *slot = size;
    }

    /// 미니맵 프레임 여백(`UIMinimap2.CalcControlSize`: `N.Height`, `S.Height`, `W.Width`, `E.Width`).
    pub fn insets(&self) -> FrameInsets {
        FrameInsets {
            top: self.n.1,
            bottom: self.s.1,
            left: self.w.0,
            right: self.e.0,
        }
    }

    /// 미니맵 최소 크기(`NW.Width + NE.Width`, `NW.Height + SW.Height`).
    pub fn min_size(&self) -> (f32, f32) {
        (
            (self.nw.0 + self.ne.0) as f32,
            (self.nw.1 + self.sw.1) as f32,
        )
    }
}

/// `UIGraphics.LayoutNinePatch`: 크기 `size` 인 창을 덮는 조각과 사각형(그리는 순서).
///
/// 사각형은 창 좌상단 기준이고, 조각 텍스처를 그 사각형에 늘려 그린다. 원본처럼 위·왼쪽·
/// 오른쪽·아래 변이 모서리보다 얇으면 남는 띠를 `C` 로 채운다(변이 더 두꺼우면 그 변은
/// 그리지 않는다). 너비·높이가 0 이하인 사각형과 텍스처가 없는 조각은 그리는 쪽이 건너뛴다.
pub fn layout_nine_patch(
    sizes: &NinePatchSizes,
    size: (i32, i32),
    preserve_bottom_corner_widths: bool,
) -> Vec<(NinePart, RectI)> {
    let (nw, n, ne) = (sizes.nw, sizes.n, sizes.ne);
    let (w, e) = (sizes.w, sizes.e);
    let (sw, s, se) = (sizes.sw, sizes.s, sizes.se);
    let mut x = [0, nw.0, size.0 - ne.0, size.0];
    let y = [0, nw.1, size.1 - sw.1, size.1];
    let mut blocks = Vec::with_capacity(13);
    let rect = |x0: i32, y0: i32, x1: i32, y1: i32| RectI::new(x0, y0, x1 - x0, y1 - y0);

    blocks.push((NinePart::Nw, rect(x[0], y[0], x[1], y[1])));
    if nw.1 == n.1 {
        blocks.push((NinePart::N, rect(x[1], y[0], x[2], y[1])));
    } else if nw.1 > n.1 {
        blocks.push((NinePart::N, RectI::new(x[1], y[0], x[2] - x[1], n.1)));
        blocks.push((NinePart::C, RectI::new(x[1], n.1, x[2] - x[1], y[1] - n.1)));
    }
    blocks.push((NinePart::Ne, rect(x[2], y[0], x[3], y[1])));

    if nw.0 == w.0 {
        blocks.push((NinePart::W, rect(x[0], y[1], x[1], y[2])));
    } else if nw.0 > w.0 {
        blocks.push((NinePart::W, RectI::new(x[0], y[1], w.0, y[2] - y[1])));
        blocks.push((NinePart::C, RectI::new(w.0, y[1], x[1] - w.0, y[2] - y[1])));
    }
    blocks.push((NinePart::C, rect(x[1], y[1], x[2], y[2])));
    if ne.0 == e.0 {
        blocks.push((NinePart::E, rect(x[2], y[1], x[3], y[2])));
    } else if ne.0 > e.0 {
        blocks.push((NinePart::E, RectI::new(x[3] - e.0, y[1], e.0, y[2] - y[1])));
        blocks.push((
            NinePart::C,
            RectI::new(x[2], y[1], x[3] - x[2] - e.0, y[2] - y[1]),
        ));
    }

    if preserve_bottom_corner_widths {
        x[1] = sw.0;
        x[2] = size.0 - se.0;
    }
    blocks.push((NinePart::Sw, rect(x[0], y[2], x[1], y[3])));
    if sw.1 == s.1 {
        blocks.push((NinePart::S, rect(x[1], y[2], x[2], y[3])));
    } else if sw.1 > s.1 {
        blocks.push((NinePart::S, RectI::new(x[1], y[3] - s.1, x[2] - x[1], s.1)));
        blocks.push((
            NinePart::C,
            RectI::new(x[1], y[2], x[2] - x[1], y[3] - y[2] - s.1),
        ));
    }
    blocks.push((NinePart::Se, rect(x[2], y[2], x[3], y[3])));
    blocks
}

/// `UIGraphics.LayoutLCR`: 왼쪽(`W`)·가운데(`C`)·오른쪽(`E`)을 창 높이만큼 늘린다.
pub fn layout_lcr(sizes: &NinePatchSizes, size: (i32, i32)) -> Vec<(NinePart, RectI)> {
    let x = [0, sizes.w.0, size.0 - sizes.e.0, size.0];
    vec![
        (NinePart::W, RectI::new(x[0], 0, x[1] - x[0], size.1)),
        (NinePart::C, RectI::new(x[1], 0, x[2] - x[1], size.1)),
        (NinePart::E, RectI::new(x[2], 0, x[3] - x[2], size.1)),
    ]
}

/// `UIGraphics.LayoutTCB`: 위(`N`)·가운데(`C`)·아래(`S`)를 창 너비만큼 늘린다.
pub fn layout_tcb(sizes: &NinePatchSizes, size: (i32, i32)) -> Vec<(NinePart, RectI)> {
    let y = [0, sizes.n.1, size.1 - sizes.s.1, size.1];
    vec![
        (NinePart::N, RectI::new(0, y[0], size.0, y[1] - y[0])),
        (NinePart::C, RectI::new(0, y[1], size.0, y[2] - y[1])),
        (NinePart::S, RectI::new(0, y[2], size.0, y[3] - y[2])),
    ]
}

/// 미니맵 창 안 맵 영역 배경(`SolidColorBrush(0, 0, 0, 0.6)`)의 알파(0..=255).
pub const MINIMAP_AREA_ALPHA: u8 = 153;

/// 미니맵 제목 라벨 위치(`Canvas.SetLeft/SetTop`): 거리 이름, 지도 이름.
pub const MINIMAP_LABEL_POS: [(i32, i32); 2] = [(48, 20), (48, 34)];

/// 미니맵 제목 라벨 오른쪽 여백(`Padding(0, 0, 6, 0)`).
pub const MINIMAP_LABEL_PADDING_RIGHT: f32 = 6.0;

/// 지도 마크 위치(`imgMapMark`).
pub const MINIMAP_MARK_POS: (i32, i32) = (7, 17);

/// 월드맵 창 안 맵 영역 위치(`Canvas.SetLeft(mapArea, 7)`, `SetTop(mapArea, 44)`). 창 배경은
/// `UIWindow2.img/WorldMap/Border/0` 을 늘리지 않고 그린다(`Stretch.None`).
pub const WORLDMAP_AREA_POS: (i32, i32) = (7, 44);

/// 원본 맵 UI 글꼴 크기(`MapRenderResourceKey.DefaultFontSize`).
pub const MAP_UI_FONT_SIZE: f32 = 12.0;

// ── 미니맵 ────────────────────────────────────────────────────────────

/// 미니맵 프레임(9-patch) 안쪽 여백.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameInsets {
    pub top: i32,
    pub bottom: i32,
    pub left: i32,
    pub right: i32,
}

/// `UIWindow2.img/MiniMap/MaxMap.{n,s,w,e}` 실측값.
///
/// C# 은 `N.Height`/`S.Height`/`W.Width`/`E.Width` 를 그대로 쓴다.
pub const MINIMAP_FRAME_INSETS: FrameInsets = FrameInsets {
    top: 61,
    bottom: 9,
    left: 9,
    right: 9,
};

/// `MinWidth`/`MinHeight` = `NW.Width + NE.Width`, `NW.Height + SW.Height`.
pub const MINIMAP_MIN_SIZE: (f32, f32) = (128.0, 94.0);

/// `MaxWidth`/`MaxHeight`.
pub const MINIMAP_MAX_SIZE: (f32, f32) = (1000.0, 1000.0);

/// 미니맵 창 크기와 그 안의 맵 영역 크기.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MiniMapLayout {
    /// 컨트롤 전체 크기 (프레임 포함).
    pub size: (f32, f32),
    /// 프레임 안쪽 맵 영역 크기 (`MapAreaControl.Width/Height`).
    pub area: (f32, f32),
}

/// `UIMinimap2.CalcControlSize` — 캔버스/라벨/프레임으로 창·맵 영역 크기를 정한다.
///
/// - `canvas`: 미니맵 캔버스 텍스처 크기 (없으면 0,0)
/// - `label_widths`: 거리/지도 이름 라벨의 `MeasureString` 폭 (Canvas.Left 는 48 고정)
/// - `insets`: 프레임 여백
/// - `min_size`/`max_size`: `MinWidth/Height`, `MaxWidth/Height`
pub fn minimap_layout(
    canvas: (u32, u32),
    label_widths: &[f32],
    insets: FrameInsets,
    min_size: (f32, f32),
    max_size: (f32, f32),
) -> MiniMapLayout {
    let mut desire_w = canvas.0 as f32 + (insets.left + insets.right) as f32;
    let desire_h = canvas.1 as f32 + (insets.top + insets.bottom) as f32;

    // C#: Canvas.GetLeft(lbl) 는 48, 거리/지도 이름 라벨 둘 다 48.
    let label_right = label_widths
        .iter()
        .fold(0.0f32, |acc, width| acc.max(48.0 + *width));
    desire_w = desire_w.max(label_right);

    let width = desire_w.clamp(min_size.0, max_size.0);
    let height = desire_h.clamp(min_size.1, max_size.1);
    let area_w = 0.0f32.max(width - (insets.left + insets.right) as f32);
    let area_h = 0.0f32.max(height - (insets.top + insets.bottom) as f32);
    MiniMapLayout {
        size: (width, height),
        area: (area_w, area_h),
    }
}

/// `MapRegion` 선택 — `miniMap` 크기가 있으면 `(-centerX, -centerY, w, h)`,
/// 없으면 맵 `VRect`(left, top, right, bottom)를 쓴다.
pub fn minimap_map_region(
    mini_map: (i32, i32, i32, i32),
    vrect: Option<(i32, i32, i32, i32)>,
) -> RectF {
    let (width, height, center_x, center_y) = mini_map;
    if width > 0 && height > 0 {
        return RectF::new(
            -center_x as f32,
            -center_y as f32,
            width as f32,
            height as f32,
        );
    }
    match vrect {
        Some((left, top, right, bottom)) => RectF::new(
            left as f32,
            top as f32,
            (right - left) as f32,
            (bottom - top) as f32,
        ),
        None => RectF::default(),
    }
}

/// 월드 → 캔버스 배율 (`canvas / mapRegion`).
pub fn minimap_scale(region: RectF, canvas: (u32, u32)) -> (f32, f32) {
    if region.width <= 0.0 || region.height <= 0.0 {
        return (0.0, 0.0);
    }
    (
        canvas.0 as f32 / region.width,
        canvas.1 as f32 / region.height,
    )
}

/// 월드 좌표 → 미니맵 캔버스 픽셀.
pub fn world_to_canvas(world: (f32, f32), region: RectF, canvas: (u32, u32)) -> (f32, f32) {
    let (sx, sy) = minimap_scale(region, canvas);
    ((world.0 - region.x) * sx, (world.1 - region.y) * sy)
}

/// 미니맵 캔버스 픽셀 → 월드 좌표 (역변환).
pub fn canvas_to_world(canvas_pos: (f32, f32), region: RectF, canvas: (u32, u32)) -> (f32, f32) {
    let (sx, sy) = minimap_scale(region, canvas);
    if sx == 0.0 || sy == 0.0 {
        return (region.x, region.y);
    }
    (canvas_pos.0 / sx + region.x, canvas_pos.1 / sy + region.y)
}

/// 캔버스 좌표를 `[0, canvas]` 로 클램프한다.
pub fn minimap_clamp_canvas(p: (f32, f32), canvas: (u32, u32)) -> (f32, f32) {
    (
        p.0.clamp(0.0, canvas.0 as f32),
        p.1.clamp(0.0, canvas.1 as f32),
    )
}

/// 캔버스 픽셀 → 위젯(스크린) 좌표. `offset` 은 [`minimap_canvas_offset`] 값.
pub fn canvas_to_view(canvas_pos: (f32, f32), offset: (f32, f32)) -> (f32, f32) {
    (canvas_pos.0 + offset.0, canvas_pos.1 + offset.1)
}

/// 위젯(스크린) → 캔버스 픽셀.
pub fn view_to_canvas(view_pos: (f32, f32), offset: (f32, f32)) -> (f32, f32) {
    (view_pos.0 - offset.0, view_pos.1 - offset.1)
}

/// 위젯(스크린) → 캔버스 픽셀, 캔버스 범위로 클램프.
pub fn view_to_canvas_clamped(
    view_pos: (f32, f32),
    offset: (f32, f32),
    canvas: (u32, u32),
) -> (f32, f32) {
    minimap_clamp_canvas(view_to_canvas(view_pos, offset), canvas)
}

/// 위젯(스크린) → 월드 좌표.
pub fn view_to_world(
    view_pos: (f32, f32),
    offset: (f32, f32),
    region: RectF,
    canvas: (u32, u32),
) -> (f32, f32) {
    canvas_to_world(view_to_canvas(view_pos, offset), region, canvas)
}

/// `CameraViewPort` — 카메라 월드 사각형을 미니맵 캔버스 좌표로 옮긴다.
///
/// C#: `cameraPos = transform(vp.X, vp.Y)`,
/// `cameraSize = (vp.Width * sx, vp.Height * sy)`.
pub fn minimap_camera_rect(camera_world: RectF, region: RectF, canvas: (u32, u32)) -> RectF {
    let (sx, sy) = minimap_scale(region, canvas);
    RectF::new(
        (camera_world.x - region.x) * sx,
        (camera_world.y - region.y) * sy,
        camera_world.width * sx,
        camera_world.height * sy,
    )
}

/// `MapArea.OnDraw` 의 캔버스 스크롤 오프셋 (`canvasPosCache`).
///
/// C# 은 **이전 프레임 오프셋을 부호 반전**해 시작값으로 쓰기 때문에
/// 히스테리시스가 있다 (`canvasPos = -canvasPosCache`).
/// - `view_w >= canvas_w`: 가로 중앙 정렬
/// - 아니면: 카메라가 왼쪽/위로 나가면 따라가고, 오른쪽/아래로 나가면 밀고,
///   마지막에 `-clamp(x, 0, canvas - view)`
///
/// `prev` 는 이전 프레임의 **반환값(오프셋)** 이다.
/// 반환값은 위젯 좌상단 기준 캔버스 그리기 위치(음수 = 왼쪽으로 잘림).
pub fn minimap_canvas_offset(
    view: (f32, f32),
    canvas: (u32, u32),
    camera: RectF,
    prev: (f32, f32),
) -> (f32, f32) {
    let (canvas_w, canvas_h) = (canvas.0 as f32, canvas.1 as f32);
    let x = minimap_axis_offset(view.0, canvas_w, camera.x, camera.width, prev.0);
    let y = minimap_axis_offset(view.1, canvas_h, camera.y, camera.height, prev.1);
    (x, y)
}

fn minimap_axis_offset(
    view: f32,
    canvas: f32,
    camera_pos: f32,
    camera_size: f32,
    prev: f32,
) -> f32 {
    if view >= canvas {
        return (view - canvas) * 0.5;
    }
    // C#: `canvasPosCache` 는 오프셋이고, 다음 프레임 시작값은 그 반전이다.
    let mut pos = -prev;
    if camera_pos < pos {
        pos = camera_pos;
    } else if camera_pos + camera_size > pos + view {
        pos = camera_pos + camera_size - view;
    }
    -pos.clamp(0.0, canvas - view)
}

/// 미니맵 아이콘 사각형 (위젯 좌상단 기준, 정수 픽셀).
///
/// C#: `Round(iconPos.X - texture.Width / 2)`,
/// `Round(iconPos.Y - texture.Height / 2 - 5)`.
/// `texture.Width / 2` 는 **정수 나눗셈**이고 마지막 `-5` 는 세로 보정이다.
pub fn minimap_icon_rect(
    canvas_offset: (f32, f32),
    icon_canvas: (f32, f32),
    tex: (u32, u32),
) -> RectI {
    let half_w = (tex.0 / 2) as f32;
    let half_h = (tex.1 / 2) as f32;
    RectI::new(
        round_half_even(canvas_offset.0 + icon_canvas.0 - half_w),
        round_half_even(canvas_offset.1 + icon_canvas.1 - half_h - 5.0),
        tex.0 as i32,
        tex.1 as i32,
    )
}

// ── 월드맵 ────────────────────────────────────────────────────────────

/// CMS `WorldMap177` 보정 임계값(px).
pub const WORLDMAP_OVERFLOW_THRESHOLD: f32 = 10.0;

/// `WorldMapArea.OnDraw` 의 `baseOrigin`.
///
/// 기본은 영역 중심 `(W/2, H/2)`. 베이스 이미지가 영역을 10px 넘게 벗어나면
/// 베이스 이미지 중심이 영역 중심에 오도록 원점을 이동한다(CMS WorldMap177).
pub fn worldmap_base_origin(
    area: (f32, f32),
    base_origin: (f32, f32),
    base_size: (u32, u32),
) -> (f32, f32) {
    let origin = (area.0 * 0.5, area.1 * 0.5);
    if base_size.0 == 0 || base_size.1 == 0 {
        return origin;
    }
    let rect = RectF::new(
        origin.0 - base_origin.0,
        origin.1 - base_origin.1,
        base_size.0 as f32,
        base_size.1 as f32,
    );
    if rect.x < -WORLDMAP_OVERFLOW_THRESHOLD
        || rect.right() > area.0 + WORLDMAP_OVERFLOW_THRESHOLD
        || rect.y < -WORLDMAP_OVERFLOW_THRESHOLD
        || rect.bottom() > area.1 + WORLDMAP_OVERFLOW_THRESHOLD
    {
        // C#: `new PointF(texture.Width / 2, texture.Height / 2)` — 정수 나눗셈.
        let new_origin = ((base_size.0 / 2) as f32, (base_size.1 / 2) as f32);
        return (
            origin.0 - (new_origin.0 - base_origin.0),
            origin.1 - (new_origin.1 - base_origin.1),
        );
    }
    origin
}

/// 스팟/링크/현재위치 아이템의 `TextureItem.Origin`.
///
/// C#: `(-spot.Spot.X + texture.Origin.X, -spot.Spot.Y + texture.Origin.Y)`.
/// pre-BB 스팟은 베이스 이미지 원점을 더한다.
pub fn worldmap_item_origin(
    spot: (f32, f32),
    tex_origin: (f32, f32),
    is_prebb: bool,
    base_img_origin: (f32, f32),
) -> (f32, f32) {
    let mut origin = (-spot.0 + tex_origin.0, -spot.1 + tex_origin.1);
    if is_prebb {
        origin.0 += base_img_origin.0;
        origin.1 += base_img_origin.1;
    }
    origin
}

/// `pos = baseOrigin - item.Origin`.
pub fn worldmap_draw_pos(base_origin: (f32, f32), item_origin: (f32, f32)) -> (f32, f32) {
    (base_origin.0 - item_origin.0, base_origin.1 - item_origin.1)
}

/// 히트테스트용 아이템 사각형.
pub fn worldmap_item_rect(
    base_origin: (f32, f32),
    item_origin: (f32, f32),
    tex_size: (u32, u32),
) -> RectF {
    let (x, y) = worldmap_draw_pos(base_origin, item_origin);
    RectF::new(x, y, tex_size.0 as f32, tex_size.1 as f32)
}

/// `HitMap` 픽셀 판정 — 알파가 0이면 히트 아님, 범위 밖도 히트 아님.
pub fn alpha_hit(rgba: &[u8], size: (u32, u32), local: (f32, f32)) -> bool {
    let x = local.0.floor();
    let y = local.1.floor();
    if x < 0.0 || y < 0.0 || x >= size.0 as f32 || y >= size.1 as f32 {
        return false;
    }
    let index = ((y as usize) * size.0 as usize + x as usize) * 4 + 3;
    rgba.get(index).is_some_and(|alpha| *alpha != 0)
}

/// 뒤에서부터(위에 있는 것 먼저) 히트한 인덱스.
pub fn hit_test_topmost(rects: &[RectF], probe: (f32, f32)) -> Option<usize> {
    (0..rects.len())
        .rev()
        .find(|index| rects[*index].contains(probe))
}

/// `QuestLimitInfo` 중 그리기에 필요한 부분.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestLimitRule {
    /// 공개할 스팟 인덱스.
    pub open_maps: Vec<usize>,
    /// 닫을 스팟 인덱스.
    pub close_maps: Vec<usize>,
    /// 이 규칙이 기본값이면 모든 스팟을 먼저 숨긴다.
    pub is_default: bool,
    /// 닫힌 스팟에 쓸 이미지 타입 (`closeMapImageType`).
    pub close_map_image_type: Option<i32>,
    /// `QuestLimit/<n>/0` 베이스 이미지가 있는가.
    pub has_base_img: bool,
}

/// 스팟 하나의 퀘스트 제한 상태 (`WorldMapArea.SpotState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpotState {
    pub is_override: bool,
    pub is_visible: bool,
    pub is_open: bool,
    pub img_type: i32,
}

/// 선택된 퀘스트 인덱스까지 누적 적용한 스팟 상태.
///
/// C# 은 `for (i = 0; i <= SelectedQuestIndex; i++)` 로 앞에서부터 덮어쓴다.
/// 범위 밖 인덱스는 원본이 예외를 내지만 여기서는 무시한다.
pub fn worldmap_spot_states(
    count: usize,
    rules: &[QuestLimitRule],
    selected: Option<usize>,
) -> Vec<SpotState> {
    let mut states = vec![SpotState::default(); count];
    let Some(selected) = selected else {
        return states;
    };
    for rule in rules.iter().take(selected + 1) {
        if rule.is_default {
            for state in &mut states {
                state.is_override = true;
                state.is_visible = false;
            }
        }
        for &index in &rule.close_maps {
            if let Some(state) = states.get_mut(index) {
                state.is_override = true;
                state.is_visible = true;
                state.is_open = false;
                state.img_type = rule.close_map_image_type.unwrap_or(-1);
            }
        }
        for &index in &rule.open_maps {
            if let Some(state) = states.get_mut(index) {
                state.is_override = true;
                state.is_visible = true;
                state.is_open = true;
                state.img_type = -1;
            }
        }
    }
    states
}

/// 스팟 상태를 반영한 뒤 실제로 그릴 이미지 타입. `None` 이면 그리지 않는다.
pub fn worldmap_resolved_spot_type(spot_type: i32, state: &SpotState) -> Option<i32> {
    if !state.is_override {
        return Some(spot_type);
    }
    if !state.is_visible {
        return None;
    }
    if !state.is_open && state.img_type > -1 {
        return Some(state.img_type);
    }
    Some(spot_type)
}

/// 선택된 퀘스트까지 적용한 최종 베이스 이미지의 출처.
///
/// `Some(index)` = `rules[index]` 의 베이스 이미지, `None` = 원본 `BaseImg`.
pub fn worldmap_base_override(rules: &[QuestLimitRule], selected: Option<usize>) -> Option<usize> {
    let selected = selected?;
    let mut source = None;
    for (index, rule) in rules.iter().enumerate().take(selected + 1) {
        if rule.has_base_img {
            source = Some(index);
        } else if rule.is_default {
            source = None;
        }
    }
    source
}

/// `Fog` 를 그릴 개수 — `SelectedFogIndex` 가 유효하면 `0..=index`.
pub fn worldmap_fog_draw_count(count: usize, selected: i32) -> usize {
    if selected < 0 || selected as usize >= count {
        return 0;
    }
    selected as usize + 1
}

/// 현재 맵 마커를 붙일 스팟 인덱스 — `mapNo` 에 현재 맵이 있으면 마지막 스팟.
pub fn worldmap_current_spot(spot_map_nos: &[Vec<i32>], current_map: i32) -> Option<usize> {
    let mut found = None;
    for (index, map_nos) in spot_map_nos.iter().enumerate() {
        if map_nos.contains(&current_map) {
            found = Some(index);
        }
    }
    found
}

/// `UIWorldMap.JumpToCurrentMap` — 현재 맵을 담은 월드맵 중 parent 체인이
/// 가장 깊은 것. 동률이면 먼저 나온 것. 없으면 첫 번째 월드맵.
pub fn worldmap_jump_target(
    names: &[String],
    parents: &[Option<String>],
    contains_current: &[bool],
) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    let mut best: Option<(usize, usize)> = None;
    for index in 0..names.len() {
        if !contains_current.get(index).copied().unwrap_or(false) {
            continue;
        }
        let level = parent_level(names, parents, index);
        match best {
            Some((_, best_level)) if level <= best_level => {}
            _ => best = Some((index, level)),
        }
    }
    Some(best.map(|(index, _)| index).unwrap_or(0))
}

fn parent_level(names: &[String], parents: &[Option<String>], index: usize) -> usize {
    let mut visited = std::collections::HashSet::new();
    let mut current = Some(index);
    let mut level = 0;
    while let Some(index) = current {
        if !visited.insert(index) {
            break;
        }
        level += 1;
        current = parents
            .get(index)
            .and_then(|parent| parent.as_ref())
            .and_then(|name| names.iter().position(|candidate| candidate == name));
    }
    level
}

/// 월드맵 확대/이동 상태. 기본값(`zoom=1`, `pan=(0,0)`)이면 원본 C# 과 동일하다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldMapViewState {
    pub zoom: f32,
    pub pan: (f32, f32),
}

impl Default for WorldMapViewState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: (0.0, 0.0),
        }
    }
}

impl WorldMapViewState {
    pub fn is_identity(&self) -> bool {
        self.zoom == 1.0 && self.pan == (0.0, 0.0)
    }

    /// 영역 중심을 기준으로 확대/이동한 화면 위치.
    ///
    /// `zoom=1`, `pan=0` 이면 `base_origin - item_origin` 으로 떨어진다.
    pub fn item_pos(
        &self,
        area: (f32, f32),
        base_origin: (f32, f32),
        item_origin: (f32, f32),
    ) -> (f32, f32) {
        let base = worldmap_draw_pos(base_origin, item_origin);
        let center = (area.0 * 0.5, area.1 * 0.5);
        (
            center.0 + (base.0 - center.0) * self.zoom + self.pan.0,
            center.1 + (base.1 - center.1) * self.zoom + self.pan.1,
        )
    }

    /// 커서 아래 지점을 고정한 채 확대/축소한다.
    pub fn zoom_at(&mut self, area: (f32, f32), cursor: (f32, f32), new_zoom: f32) {
        let old_zoom = self.zoom;
        let new_zoom = new_zoom.clamp(0.5, 4.0);
        if new_zoom == old_zoom {
            return;
        }
        let center = (area.0 * 0.5, area.1 * 0.5);
        // 화면 커서 아래의 "확대 전 기준점".
        let anchor = (
            center.0 + (cursor.0 - center.0 - self.pan.0) / old_zoom,
            center.1 + (cursor.1 - center.1 - self.pan.1) / old_zoom,
        );
        self.zoom = new_zoom;
        self.pan = (
            cursor.0 - center.0 - (anchor.0 - center.0) * new_zoom,
            cursor.1 - center.1 - (anchor.1 - center.1) * new_zoom,
        );
        self.clamp_pan(area);
    }

    /// 이동 후 영역 밖으로 나가지 않게 클램프한다.
    ///
    /// 확대 배율만큼만 이동할 수 있다: `|pan| <= area/2 * (zoom - 1)`.
    pub fn clamp_pan(&mut self, area: (f32, f32)) {
        let max_x = area.0 * 0.5 * (self.zoom - 1.0);
        let max_y = area.1 * 0.5 * (self.zoom - 1.0);
        self.pan.0 = self.pan.0.clamp(-max_x.max(0.0), max_x.max(0.0));
        self.pan.1 = self.pan.1.clamp(-max_y.max(0.0), max_y.max(0.0));
    }

    pub fn pan_by(&mut self, area: (f32, f32), delta: (f32, f32)) {
        self.pan.0 += delta.0;
        self.pan.1 += delta.1;
        self.clamp_pan(area);
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {

    fn nine(edges: [(i32, i32); 4]) -> NinePatchSizes {
        // 모서리: nw 4x5, ne 6x5, sw 4x7, se 6x7. 변: n, w, e, s.
        NinePatchSizes {
            nw: (4, 5),
            n: edges[0],
            ne: (6, 5),
            w: edges[1],
            c: (1, 1),
            e: edges[2],
            sw: (4, 7),
            s: edges[3],
            se: (6, 7),
        }
    }

    #[test]
    fn nine_patch_matches_layout_nine_patch_when_edges_fit_corners() {
        use NinePart::*;
        let sizes = nine([(1, 5), (4, 1), (6, 1), (1, 7)]);
        assert_eq!(
            layout_nine_patch(&sizes, (20, 30), false),
            vec![
                (Nw, RectI::new(0, 0, 4, 5)),
                (N, RectI::new(4, 0, 10, 5)),
                (Ne, RectI::new(14, 0, 6, 5)),
                (W, RectI::new(0, 5, 4, 18)),
                (C, RectI::new(4, 5, 10, 18)),
                (E, RectI::new(14, 5, 6, 18)),
                (Sw, RectI::new(0, 23, 4, 7)),
                (S, RectI::new(4, 23, 10, 7)),
                (Se, RectI::new(14, 23, 6, 7)),
            ]
        );
        assert_eq!(
            sizes.insets(),
            FrameInsets {
                top: 5,
                bottom: 7,
                left: 4,
                right: 6
            }
        );
        assert_eq!(sizes.min_size(), (10.0, 12.0));
    }

    #[test]
    fn nine_patch_fills_thin_edges_with_center_and_skips_thick_ones() {
        use NinePart::*;
        // 변이 모서리보다 얇으면 남는 띠를 C 로 채운다.
        let thin = nine([(1, 3), (2, 1), (4, 1), (1, 5)]);
        assert_eq!(
            layout_nine_patch(&thin, (20, 30), false),
            vec![
                (Nw, RectI::new(0, 0, 4, 5)),
                (N, RectI::new(4, 0, 10, 3)),
                (C, RectI::new(4, 3, 10, 2)),
                (Ne, RectI::new(14, 0, 6, 5)),
                (W, RectI::new(0, 5, 2, 18)),
                (C, RectI::new(2, 5, 2, 18)),
                (C, RectI::new(4, 5, 10, 18)),
                (E, RectI::new(16, 5, 4, 18)),
                (C, RectI::new(14, 5, 2, 18)),
                (Sw, RectI::new(0, 23, 4, 7)),
                (S, RectI::new(4, 25, 10, 5)),
                (C, RectI::new(4, 23, 10, 2)),
                (Se, RectI::new(14, 23, 6, 7)),
            ]
        );
        // 변이 더 두꺼우면 원본처럼 그 변은 그리지 않는다.
        let thick = nine([(1, 9), (4, 1), (6, 1), (1, 7)]);
        let parts: Vec<NinePart> = layout_nine_patch(&thick, (20, 30), false)
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        assert_eq!(parts, vec![Nw, Ne, W, C, E, Sw, S, Se]);
    }

    #[test]
    fn nine_patch_can_keep_bottom_corner_widths() {
        use NinePart::*;
        let mut sizes = nine([(1, 5), (4, 1), (6, 1), (1, 7)]);
        sizes.sw = (8, 7);
        sizes.se = (2, 7);
        let blocks = layout_nine_patch(&sizes, (20, 30), true);
        assert_eq!(
            &blocks[6..],
            &[
                (Sw, RectI::new(0, 23, 8, 7)),
                (S, RectI::new(8, 23, 10, 7)),
                (Se, RectI::new(18, 23, 2, 7)),
            ]
        );
        // 끄면 위 모서리 너비를 쓴다.
        let blocks = layout_nine_patch(&sizes, (20, 30), false);
        assert_eq!(blocks[6], (Sw, RectI::new(0, 23, 4, 7)));
    }

    #[test]
    fn lcr_and_tcb_stretch_across_the_other_axis() {
        use NinePart::*;
        let sizes = nine([(1, 5), (4, 1), (6, 1), (1, 7)]);
        assert_eq!(
            layout_lcr(&sizes, (20, 9)),
            vec![
                (W, RectI::new(0, 0, 4, 9)),
                (C, RectI::new(4, 0, 10, 9)),
                (E, RectI::new(14, 0, 6, 9)),
            ]
        );
        assert_eq!(
            layout_tcb(&sizes, (9, 30)),
            vec![
                (N, RectI::new(0, 0, 9, 5)),
                (C, RectI::new(0, 5, 9, 18)),
                (S, RectI::new(0, 23, 9, 7)),
            ]
        );
    }

    use super::*;

    #[test]
    fn layout_uses_canvas_and_labels() {
        let layout = minimap_layout(
            (200, 150),
            &[10.0, 40.0],
            MINIMAP_FRAME_INSETS,
            MINIMAP_MIN_SIZE,
            MINIMAP_MAX_SIZE,
        );
        // 폭: 200 + 18 = 218, 라벨 48+40 = 88 → 218
        assert_eq!(layout.size, (218.0, 220.0));
        assert_eq!(layout.area, (200.0, 150.0));
    }

    #[test]
    fn layout_clamps_to_max_and_min() {
        let large = minimap_layout(
            (3000, 2000),
            &[],
            MINIMAP_FRAME_INSETS,
            MINIMAP_MIN_SIZE,
            MINIMAP_MAX_SIZE,
        );
        assert_eq!(large.size, (1000.0, 1000.0));
        assert_eq!(large.area, (982.0, 930.0));

        let small = minimap_layout(
            (0, 0),
            &[],
            MINIMAP_FRAME_INSETS,
            MINIMAP_MIN_SIZE,
            MINIMAP_MAX_SIZE,
        );
        assert_eq!(small.size, (128.0, 94.0));
        assert_eq!(small.area, (110.0, 24.0));
    }

    #[test]
    fn long_label_widens_window() {
        let layout = minimap_layout(
            (100, 100),
            &[200.0],
            MINIMAP_FRAME_INSETS,
            MINIMAP_MIN_SIZE,
            MINIMAP_MAX_SIZE,
        );
        assert_eq!(layout.size.0, 248.0);
        assert_eq!(layout.area.0, 230.0);
    }

    #[test]
    fn map_region_falls_back_to_vrect() {
        let region = minimap_map_region((100, 50, 10, 20), Some((-5, -6, 95, 44)));
        assert_eq!(region, RectF::new(-10.0, -20.0, 100.0, 50.0));
        let region = minimap_map_region((0, 0, 0, 0), Some((-5, -6, 95, 44)));
        assert_eq!(region, RectF::new(-5.0, -6.0, 100.0, 50.0));
    }

    #[test]
    fn world_canvas_roundtrip() {
        let region = RectF::new(-500.0, -300.0, 2000.0, 1200.0);
        let canvas = (400, 240);
        let canvas_pos = world_to_canvas((0.0, 0.0), region, canvas);
        assert_eq!(canvas_pos, (100.0, 60.0));
        let world = canvas_to_world(canvas_pos, region, canvas);
        assert_eq!(world, (0.0, 0.0));
    }

    #[test]
    fn canvas_offset_centers_when_view_is_larger() {
        let offset = minimap_canvas_offset(
            (230.0, 100.0),
            (200, 100),
            RectF::new(0.0, 0.0, 50.0, 50.0),
            (-50.0, -50.0),
        );
        assert_eq!(offset, (15.0, 0.0));
    }

    #[test]
    fn canvas_offset_follows_camera_and_clamps() {
        // 캔버스 1000x1000, 뷰 300x300.
        let view = (300.0, 300.0);
        let canvas = (1000, 1000);
        // 초기(prev=0): 카메라가 뷰 안에 있으면 스크롤하지 않는다.
        let camera = RectF::new(100.0, 120.0, 100.0, 100.0);
        assert_eq!(
            minimap_canvas_offset(view, canvas, camera, (0.0, 0.0)),
            (0.0, 0.0)
        );
        // 이전 오프셋이 -150 이면 시작값은 +150. 카메라(100)가 왼쪽으로
        // 나갔으므로 그 위치로 따라간다.
        assert_eq!(
            minimap_canvas_offset(view, canvas, camera, (-150.0, -150.0)),
            (-100.0, -120.0)
        );
        // 카메라는 캔버스 밖(-20)이어도 오프셋은 0 에서 멈춘다.
        let camera = RectF::new(-20.0, -20.0, 100.0, 100.0);
        assert_eq!(
            minimap_canvas_offset(view, canvas, camera, (-100.0, -100.0)),
            (0.0, 0.0)
        );
        // 카메라가 오른쪽/아래로 나가면 민다.
        let camera = RectF::new(900.0, 900.0, 50.0, 50.0);
        assert_eq!(
            minimap_canvas_offset(view, canvas, camera, (0.0, 0.0)),
            (-(900.0 + 50.0 - 300.0), -(900.0 + 50.0 - 300.0))
        );
        // 히스테리시스: 뷰가 500..800 에 있으면 카메라(400)가 왼쪽으로
        // 나간 것으로 보고 400 으로 따라간다 (푸시가 아님).
        let camera = RectF::new(400.0, 400.0, 100.0, 100.0);
        assert_eq!(
            minimap_canvas_offset(view, canvas, camera, (-500.0, -500.0)),
            (-400.0, -400.0)
        );
        // 클램프: 캔버스 끝을 넘지 않는다.
        let camera = RectF::new(5000.0, 5000.0, 50.0, 50.0);
        assert_eq!(
            minimap_canvas_offset(view, canvas, camera, (0.0, 0.0)),
            (-(1000.0 - 300.0), -(1000.0 - 300.0))
        );
    }

    #[test]
    fn icon_rect_uses_integer_half_and_five_px_lift() {
        // 홀수 크기: 9/2 = 4, 7/2 = 3. 세로는 -5 보정.
        let rect = minimap_icon_rect((10.0, 20.0), (100.0, 100.0), (9, 7));
        assert_eq!(rect, RectI::new(106, 112, 9, 7));
        // 반올림은 은행가: 0.5 → 0, -3.5 → -4.
        let rect = minimap_icon_rect((0.0, 0.0), (4.5, 6.5), (10, 10));
        assert_eq!(rect, RectI::new(0, -4, 10, 10));
        let rect = minimap_icon_rect((0.0, 0.0), (6.5, 8.5), (10, 10));
        assert_eq!(rect, RectI::new(2, -2, 10, 10));
    }

    #[test]
    fn canvas_points_clamp_to_canvas() {
        assert_eq!(
            minimap_clamp_canvas((-10.0, 500.0), (100, 200)),
            (0.0, 200.0)
        );
        assert_eq!(
            minimap_clamp_canvas((50.0, 100.0), (100, 200)),
            (50.0, 100.0)
        );
        assert_eq!(
            minimap_clamp_canvas((1000.0, -1000.0), (100, 200)),
            (100.0, 0.0)
        );
    }

    #[test]
    fn view_canvas_roundtrip_and_world_mapping() {
        let offset = (-30.0, -40.0);
        let canvas = (144, 99);
        let region = RectF::new(-1338.0, -796.0, 2313.0, 1592.0);
        let view_pos = canvas_to_view((12.0, 20.0), offset);
        assert_eq!(view_pos, (-18.0, -20.0));
        assert_eq!(view_to_canvas(view_pos, offset), (12.0, 20.0));
        // 클램프: 음수 캔버스 좌표는 0 으로.
        assert_eq!(
            view_to_canvas_clamped((0.0, 0.0), offset, canvas),
            (30.0, 40.0)
        );
        assert_eq!(
            view_to_canvas_clamped((-100.0, -100.0), offset, canvas),
            (0.0, 0.0)
        );
        let world = view_to_world(view_pos, offset, region, canvas);
        let expected = canvas_to_world((12.0, 20.0), region, canvas);
        assert_eq!(world, expected);
    }

    #[test]
    fn camera_rect_scales_into_canvas() {
        let region = RectF::new(-1000.0, -500.0, 2000.0, 1000.0);
        let camera = RectF::new(-100.0, -50.0, 200.0, 100.0);
        let rect = minimap_camera_rect(camera, region, (1000, 500));
        assert_eq!(rect, RectF::new(450.0, 225.0, 100.0, 50.0));
    }

    #[test]
    fn base_origin_centers_and_fixes_overflow() {
        // 정상: 원점 (320,235), 크기 640x470, 영역 640x480.
        assert_eq!(
            worldmap_base_origin((640.0, 480.0), (320.0, 235.0), (640, 470)),
            (320.0, 240.0)
        );
        // 넘침: 원점 (0,0), 크기 700x500. 중심 (350,250) 기준으로 옮긴다.
        // baseOrigin = (320 - (350-0), 240 - (250-0)) = (-30,-10).
        assert_eq!(
            worldmap_base_origin((640.0, 480.0), (0.0, 0.0), (700, 500)),
            (-30.0, -10.0)
        );
        // 크기 없음 → 중심.
        assert_eq!(
            worldmap_base_origin((640.0, 480.0), (10.0, 10.0), (0, 0)),
            (320.0, 240.0)
        );
    }

    #[test]
    fn spot_origin_and_draw_pos_follow_csharp() {
        let origin = worldmap_item_origin((10.0, 20.0), (9.0, 9.0), false, (320.0, 235.0));
        assert_eq!(origin, (-1.0, -11.0));
        let pos = worldmap_draw_pos((320.0, 240.0), origin);
        assert_eq!(pos, (321.0, 251.0));

        let origin = worldmap_item_origin((10.0, 20.0), (9.0, 9.0), true, (320.0, 235.0));
        assert_eq!(origin, (319.0, 224.0));
    }

    #[test]
    fn quest_state_machine_matches_csharp() {
        let rules = vec![
            QuestLimitRule {
                is_default: true,
                close_maps: vec![9],
                open_maps: vec![3, 5],
                ..Default::default()
            },
            QuestLimitRule {
                close_maps: vec![7],
                open_maps: vec![3],
                close_map_image_type: Some(4),
                ..Default::default()
            },
        ];
        let states = worldmap_spot_states(10, &rules, None);
        assert!(states.iter().all(|state| !state.is_override));

        let states = worldmap_spot_states(10, &rules, Some(0));
        assert!(!states[0].is_visible);
        assert_eq!(worldmap_resolved_spot_type(1, &states[0]), None);
        assert!(states[3].is_visible);
        assert!(states[3].is_open);
        assert!(states[5].is_open);
        assert!(!states[9].is_open);
        // closeMapImageType 이 없으면(-1) 원래 타입으로 그린다.
        assert_eq!(worldmap_resolved_spot_type(0, &states[9]), Some(0));

        let states = worldmap_spot_states(10, &rules, Some(1));
        // 7 은 닫히고 closeMapImageType 4 로 바뀐다.
        assert!(!states[7].is_open);
        assert_eq!(worldmap_resolved_spot_type(1, &states[7]), Some(4));
        // 3 은 1번 규칙에서 다시 열린다.
        assert!(states[3].is_open);
        assert_eq!(worldmap_resolved_spot_type(1, &states[3]), Some(1));
    }

    #[test]
    fn out_of_range_quest_indices_are_ignored() {
        let rules = vec![QuestLimitRule {
            open_maps: vec![99],
            close_maps: vec![100],
            ..Default::default()
        }];
        let states = worldmap_spot_states(3, &rules, Some(0));
        assert!(states.iter().all(|state| !state.is_override));
    }

    #[test]
    fn base_override_prefers_image_then_default_reset() {
        let rules = vec![
            QuestLimitRule {
                is_default: true,
                ..Default::default()
            },
            QuestLimitRule {
                has_base_img: true,
                ..Default::default()
            },
        ];
        assert_eq!(worldmap_base_override(&rules, None), None);
        assert_eq!(worldmap_base_override(&rules, Some(0)), None);
        assert_eq!(worldmap_base_override(&rules, Some(1)), Some(1));
    }

    #[test]
    fn fog_draw_count_is_inclusive() {
        assert_eq!(worldmap_fog_draw_count(3, 0), 1);
        assert_eq!(worldmap_fog_draw_count(3, 2), 3);
        assert_eq!(worldmap_fog_draw_count(3, 3), 0);
        assert_eq!(worldmap_fog_draw_count(3, -1), 0);
    }

    #[test]
    fn current_spot_uses_last_match() {
        let spots = vec![vec![1, 2], vec![3], vec![2, 5]];
        assert_eq!(worldmap_current_spot(&spots, 3), Some(1));
        assert_eq!(worldmap_current_spot(&spots, 2), Some(2));
        assert_eq!(worldmap_current_spot(&spots, 9), None);
    }

    #[test]
    fn jump_target_prefers_deepest_parent_chain() {
        let names = vec![
            "WorldMap".to_string(),
            "WorldMap010".to_string(),
            "WorldMap0103".to_string(),
        ];
        let parents = vec![
            None,
            Some("WorldMap".to_string()),
            Some("WorldMap010".to_string()),
        ];
        // WorldMap 이 먼저 매칭되지만 더 깊은 WorldMap0103 을 고른다.
        assert_eq!(
            worldmap_jump_target(&names, &parents, &[true, true, true]),
            Some(2)
        );
        assert_eq!(
            worldmap_jump_target(&names, &parents, &[false, false, false]),
            Some(0)
        );
        assert_eq!(worldmap_jump_target(&[], &[], &[]), None);
    }

    #[test]
    fn jump_target_survives_parent_cycle() {
        let names = vec!["A".to_string(), "B".to_string()];
        let parents = vec![Some("B".to_string()), Some("A".to_string())];
        assert_eq!(
            worldmap_jump_target(&names, &parents, &[true, false]),
            Some(0)
        );
    }

    #[test]
    fn view_state_default_matches_csharp() {
        let view = WorldMapViewState::default();
        assert!(view.is_identity());
        let area = (640.0, 480.0);
        let base_origin = (320.0, 240.0);
        let item_origin = (-1.0, -11.0);
        assert_eq!(
            view.item_pos(area, base_origin, item_origin),
            worldmap_draw_pos(base_origin, item_origin)
        );
    }

    #[test]
    fn zoom_at_keeps_cursor_point_fixed() {
        let mut view = WorldMapViewState::default();
        let area = (640.0, 480.0);
        let base_origin = (320.0, 240.0);
        let item_origin = (-1.0, -11.0);
        let cursor = (400.0, 300.0);
        let before = view.item_pos(area, base_origin, item_origin);
        view.zoom_at(area, cursor, 2.0);
        let after = view.item_pos(area, base_origin, item_origin);
        // 화면 = center + (before - center) * 2 + pan 이고, 커서 고정 조건으로
        // after = cursor + (before - cursor) * 2.
        assert!((after.0 - (cursor.0 + (before.0 - cursor.0) * 2.0)).abs() < 1e-3);
        assert!((after.1 - (cursor.1 + (before.1 - cursor.1) * 2.0)).abs() < 1e-3);
    }

    #[test]
    fn pan_is_clamped_to_zoom() {
        let mut view = WorldMapViewState {
            zoom: 2.0,
            pan: (1000.0, -1000.0),
        };
        let area = (640.0, 480.0);
        view.clamp_pan(area);
        assert_eq!(view.pan, (320.0, -240.0));

        let mut view = WorldMapViewState::default();
        view.pan_by(area, (50.0, 50.0));
        assert_eq!(view.pan, (0.0, 0.0));
    }

    #[test]
    fn hit_test_returns_topmost() {
        let rects = vec![
            RectF::new(0.0, 0.0, 10.0, 10.0),
            RectF::new(5.0, 5.0, 10.0, 10.0),
        ];
        assert_eq!(hit_test_topmost(&rects, (6.0, 6.0)), Some(1));
        assert_eq!(hit_test_topmost(&rects, (1.0, 1.0)), Some(0));
        assert_eq!(hit_test_topmost(&rects, (20.0, 20.0)), None);
    }

    #[test]
    fn alpha_hit_matches_hitmap() {
        let rgba = vec![0, 0, 0, 0, 0, 0, 0, 255];
        assert!(!alpha_hit(&rgba, (2, 1), (0.0, 0.0)));
        assert!(alpha_hit(&rgba, (2, 1), (1.0, 0.0)));
        assert!(!alpha_hit(&rgba, (2, 1), (2.0, 0.0)));
        assert!(!alpha_hit(&rgba, (2, 1), (-1.0, 0.0)));
    }
}
