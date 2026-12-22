//! 애니메이션 오버레이(여러 층 겹치기)의 헤드리스 핵심.
//!
//! WzComparerR2 의 `OverlayOptions`·`OverlayAnimator`(시간·변환 계산),
//! `AnimationRecoder.GetGifTimeLine`(내보낼 프레임 시각), `PictureBoxEx.SaveAsGif`(캔버스 범위)와
//! `AnimationGraphics.DrawLayers`(층 그리기·Erase/Keep 마스크)를 GPU 없이 옮겼다.
//!
//! 그림은 원본처럼 8비트 렌더 타깃에 premultiplied 색으로 쌓고(`NonPremultipled_Hidef` 블렌드),
//! 마지막에 `PngEffect` 처럼 알파로 나눠 straight RGBA 로 돌려준다. 텍스처는 `LinearClamp` 처럼
//! 이중선형으로 읽는다. GPU 래스터화와 한두 단계 값이 다를 수 있다(ADR-0008).

use std::collections::BTreeSet;
use std::sync::Arc;

pub use crate::overlay_shape::{
    auto_area_timeline, circle_frames, hitbox_layer, polygon_frames, rect_frames, HitboxError,
    ShapeStep, MAX_SHAPE_SIDE,
};

/// 마스크 종류(`OverlayMaskingType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaskingType {
    /// 마스크 아님: 보통 층.
    #[default]
    None,
    /// 층이 덮은 곳을 아래 그림에서 지운다.
    Erase,
    /// 층이 덮은 곳만 아래 그림에 남긴다.
    Keep,
}

/// 범위 외곽선 모양(`OverlayOutlineStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutlineStyle {
    #[default]
    Solid,
    /// 5px 선, 5px 틈.
    Dashed,
}

/// 범위 도형(`OverlayShapeType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShapeType {
    #[default]
    Rectangle,
    Circle,
    Polygon,
}

/// 한 층의 설정(`OverlayOptions`). 시간은 ms, 크기·알파는 백분율.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayOptions {
    /// 전체 시간줄에서 층이 시작하는 시각.
    pub ani_offset: i32,
    pub ani_start_index: i32,
    /// 음수면 마지막 프레임까지.
    pub ani_end_index: i32,
    /// 원본 창의 입력 범위에만 쓰인다(계산에는 안 쓰임).
    pub ani_start_time: i32,
    pub ani_end_time: i32,
    pub pos_x: i32,
    pub pos_y: i32,
    /// 한 프레임짜리 층(PNG)의 재생 길이.
    pub png_delay: i32,
    pub move_start_time: i32,
    pub full_move: bool,
    /// 초당 px. 부호가 움직이는 방향이다.
    pub speed_x: i32,
    pub speed_y: i32,
    /// 움직일 거리(px, 절댓값만 쓰임).
    pub go_x: i32,
    pub go_y: i32,
    pub flip_x: bool,
    pub flip_y: bool,
    /// 도(°), 시계 방향.
    pub angle: i32,
    pub rotation_start_time: i32,
    /// 초당 도.
    pub rotation_speed: i32,
    pub rotation_amount: i32,
    pub full_rotate: bool,
    pub scale: i32,
    pub scale_gradation: bool,
    pub scale_dst: i32,
    pub scale_start_time: i32,
    pub scale_end_time: i32,
    pub full_scale: bool,
    pub masking_type: MaskingType,
    pub mask_outside: bool,
    pub outline_style: OutlineStyle,
    pub rect_auto_area: bool,
    pub rect_lt: (i32, i32),
    pub rect_rb: (i32, i32),
    pub shape_type: ShapeType,
    pub rect_radius: i32,
    /// 층에 곱하는 색(RGBA).
    pub color: [u8; 4],
    pub alpha: i32,
    pub alpha_gradation: bool,
    pub alpha_dst: i32,
    pub alpha_start: i32,
    pub alpha_end: i32,
    pub vertices: Vec<(i32, i32)>,
}

impl Default for OverlayOptions {
    /// `new OverlayOptions()` 와 같은 값(색은 투명 검정, 알파 0).
    fn default() -> Self {
        Self {
            ani_offset: 0,
            ani_start_index: 0,
            ani_end_index: 0,
            ani_start_time: 0,
            ani_end_time: 0,
            pos_x: 0,
            pos_y: 0,
            png_delay: 0,
            move_start_time: 0,
            full_move: true,
            speed_x: 0,
            speed_y: 0,
            go_x: 0,
            go_y: 0,
            flip_x: false,
            flip_y: false,
            angle: 0,
            rotation_start_time: 0,
            rotation_speed: 0,
            rotation_amount: 0,
            full_rotate: true,
            scale: 100,
            scale_gradation: false,
            scale_dst: 100,
            scale_start_time: 0,
            scale_end_time: 0,
            full_scale: true,
            masking_type: MaskingType::None,
            mask_outside: false,
            outline_style: OutlineStyle::Solid,
            rect_auto_area: false,
            rect_lt: (0, 0),
            rect_rb: (0, 0),
            shape_type: ShapeType::Rectangle,
            rect_radius: 0,
            color: [0, 0, 0, 0],
            alpha: 0,
            alpha_gradation: false,
            alpha_dst: 0,
            alpha_start: 0,
            alpha_end: 0,
            vertices: Vec::new(),
        }
    }
}

impl OverlayOptions {
    /// `PictureBoxEx.AddOverlayLayer` 가 새 층에 주는 기본값. `source_length` 는 원본 애니메이션
    /// 길이(ms), `is_png` 는 한 장짜리 그림을 층으로 올렸는지.
    pub fn for_source(source_length: i32, is_png: bool) -> Self {
        let length = source_length.max(1);
        Self {
            color: [255, 255, 255, 255],
            alpha: 100,
            ani_end_index: -1,
            alpha_end: if is_png { 120 } else { length },
            png_delay: if is_png { 120 } else { length },
            ..Self::default()
        }
    }
}

/// 정수 사각형(`Rectangle`): 왼쪽 위와 너비·높이.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const EMPTY: Rect = Rect {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };

    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// 너비나 높이가 0 이하.
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.height)
    }

    /// `UnionVisibleBounds`: 빈 사각형은 건너뛰고 합친다.
    pub fn union_visible(self, other: Rect) -> Rect {
        if other.is_empty() {
            return self;
        }
        if self.is_empty() {
            return other;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect::new(
            x,
            y,
            self.right().max(other.right()).saturating_sub(x),
            self.bottom().max(other.bottom()).saturating_sub(y),
        )
    }
}

/// 층의 한 프레임(`Frame`). `rgba` 는 straight alpha RGBA8, 빈 텍스처면 크기 0.
#[derive(Debug, Clone)]
pub struct OverlayFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    pub origin: (i32, i32),
    /// ms. 원본처럼 0 은 시간줄에 길이를 더하지 않는다.
    pub delay: i32,
    pub a0: i32,
    pub a1: i32,
    /// 자동 범위(`RectAutoArea`)가 읽는 `lt`·`rb`.
    pub lt: (i32, i32),
    pub rb: (i32, i32),
}

impl OverlayFrame {
    /// 텍스처가 있는 프레임. `a0`·`a1` 은 255.
    pub fn new(
        width: u32,
        height: u32,
        rgba: impl Into<Arc<[u8]>>,
        origin: (i32, i32),
        delay: i32,
    ) -> Self {
        Self {
            width,
            height,
            rgba: rgba.into(),
            origin,
            delay,
            a0: 255,
            a1: 255,
            lt: (0, 0),
            rb: (0, 0),
        }
    }

    /// 텍스처가 없는 프레임(원본의 `new Frame(null, …)`): 시간만 차지한다.
    pub fn empty(origin: (i32, i32), delay: i32) -> Self {
        Self::new(0, 0, Vec::new(), origin, delay)
    }

    /// 그릴 텍스처가 있는지.
    pub fn has_texture(&self) -> bool {
        (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            .is_some_and(|bytes| bytes > 0 && self.rgba.len() >= bytes)
    }

    /// `Frame.Rectangle`: 원점 기준 텍스처 자리. 텍스처가 없으면 빈 사각형.
    pub fn rect(&self) -> Rect {
        if !self.has_texture() {
            return Rect::EMPTY;
        }
        Rect::new(
            // i32::MIN 원점은 i32::MAX 로 붙인다(캔버스 밖이라 그려지지 않는다).
            self.origin.0.saturating_neg(),
            self.origin.1.saturating_neg(),
            self.width.min(i32::MAX as u32) as i32,
            self.height.min(i32::MAX as u32) as i32,
        )
    }
}

/// 2D 아핀 변환(XNA 행 벡터 규약: `p' = p · M`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub m11: f32,
    pub m12: f32,
    pub m21: f32,
    pub m22: f32,
    pub m41: f32,
    pub m42: f32,
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        m11: 1.0,
        m12: 0.0,
        m21: 0.0,
        m22: 1.0,
        m41: 0.0,
        m42: 0.0,
    };

    pub fn translation(x: f32, y: f32) -> Self {
        Self {
            m41: x,
            m42: y,
            ..Self::IDENTITY
        }
    }

    pub fn scale(x: f32, y: f32) -> Self {
        Self {
            m11: x,
            m22: y,
            ..Self::IDENTITY
        }
    }

    /// `Matrix.CreateRotationZ`.
    pub fn rotation(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self {
            m11: c,
            m12: s,
            m21: -s,
            m22: c,
            m41: 0.0,
            m42: 0.0,
        }
    }

    /// `self * other`: 먼저 `self`, 그다음 `other`.
    pub fn then(self, b: Affine) -> Affine {
        let a = self;
        Affine {
            m11: a.m11 * b.m11 + a.m12 * b.m21,
            m12: a.m11 * b.m12 + a.m12 * b.m22,
            m21: a.m21 * b.m11 + a.m22 * b.m21,
            m22: a.m21 * b.m12 + a.m22 * b.m22,
            m41: a.m41 * b.m11 + a.m42 * b.m21 + b.m41,
            m42: a.m41 * b.m12 + a.m42 * b.m22 + b.m42,
        }
    }

    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x * self.m11 + y * self.m21 + self.m41,
            x * self.m12 + y * self.m22 + self.m42,
        )
    }

    /// 역변환(f64). 축소돼 없어진 변환이면 `None`.
    fn inverse(&self) -> Option<[f64; 6]> {
        let (a, b, c, d) = (
            f64::from(self.m11),
            f64::from(self.m12),
            f64::from(self.m21),
            f64::from(self.m22),
        );
        let det = a * d - b * c;
        if !det.is_finite() || det.abs() < 1e-12 {
            return None;
        }
        let (e, f) = (f64::from(self.m41), f64::from(self.m42));
        // x' = x·a + y·c + e, y' = x·b + y·d + f 의 역.
        let ia = d / det;
        let ib = -b / det;
        let ic = -c / det;
        let id = a / det;
        let ie = -(e * ia + f * ic);
        let if_ = -(e * ib + f * id);
        Some([ia, ib, ic, id, ie, if_])
    }

    /// `TransformBounds`: 사각형 네 꼭짓점을 옮긴 뒤 감싸는 정수 사각형.
    pub fn transform_bounds(&self, rect: Rect) -> Rect {
        if rect.is_empty() {
            return Rect::EMPTY;
        }
        let (l, t) = (rect.x as f32, rect.y as f32);
        let (r, b) = (rect.right() as f32, rect.bottom() as f32);
        let pts = [
            self.apply(l, t),
            self.apply(r, t),
            self.apply(l, b),
            self.apply(r, b),
        ];
        let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
        let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
        let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        if !(min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite()) {
            return Rect::EMPTY;
        }
        let left = to_i32(min_x.floor());
        let top = to_i32(min_y.floor());
        Rect::new(
            left,
            top,
            to_i32(max_x.ceil()).saturating_sub(left),
            to_i32(max_y.ceil()).saturating_sub(top),
        )
    }
}

fn to_i32(v: f32) -> i32 {
    // `as` 는 범위 밖을 포화한다(C# 의 미정의 값 대신).
    v as i32
}

/// 지연 시간들을 누적한 시간줄(`FrameAnimator.CreateTimeline`).
fn timeline_of(frames: &[OverlayFrame]) -> Vec<i64> {
    let mut out = Vec::with_capacity(frames.len() + 1);
    let mut t = 0i64;
    out.push(0);
    for f in frames {
        t += i64::from(f.delay);
        out.push(t);
    }
    out
}

/// `GetProcessFromTimeline`: 시간줄에서 프레임 번호와 프레임 안 진행도.
fn process_from_timeline(timeline: &[i64], offset: i64) -> (usize, f32) {
    let frames = timeline.len().saturating_sub(1);
    if frames == 0 {
        return (0, 0.0);
    }
    let index = timeline
        .partition_point(|&p| p <= offset)
        .saturating_sub(1)
        .min(frames - 1);
    if timeline[index] == offset {
        return (index, 0.0);
    }
    let span = timeline[index + 1] - timeline[index];
    let progress = if span > 0 {
        (offset - timeline[index]) as f32 / span as f32
    } else {
        0.0
    };
    (index, progress)
}

/// `MathHelper.Lerp`.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `TravelLength`: 거리를 다 가는 데 걸리는 ms.
fn travel_length(speed: i32, distance: i32) -> i64 {
    if speed == 0 || distance == 0 {
        return 0;
    }
    let ms = ((f64::from(distance) / f64::from(speed)).abs() * 1000.0).ceil();
    ms.min(f64::from(i32::MAX)) as i64
}

/// `GetProgressOffset`: `time` ms 동안 움직인 양(부호는 `speed`).
fn progress_offset(speed: i32, distance: i32, time: i64) -> f32 {
    if speed == 0 || distance == 0 {
        return 0.0;
    }
    let moved = (f64::from(distance))
        .abs()
        .min(f64::from(speed).abs() * time as f64 / 1000.0);
    (f64::from(speed.signum()) * moved) as f32
}

/// 한 시각의 층 상태(`Seek` 결과).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerPose {
    /// 층 안 시각(ms).
    pub local_time: i64,
    /// 보이는 프레임 번호(프레임이 없으면 `None`).
    pub frame: Option<usize>,
    /// `a0`→`a1` 보간 값.
    pub frame_alpha: i32,
    /// 외곽선 프레임 번호.
    pub outline: Option<usize>,
    pub transform: Affine,
    /// 0..=1.
    pub opacity: f32,
}

/// 오버레이 층 하나(`OverlayAnimator`).
#[derive(Debug, Clone)]
pub struct OverlayLayer {
    pub name: String,
    pub frames: Vec<OverlayFrame>,
    /// 범위 층의 외곽선 프레임(없으면 빈 목록).
    pub outline: Vec<OverlayFrame>,
    pub options: OverlayOptions,
    pub is_hitbox: bool,
    pub visible: bool,
}

impl OverlayLayer {
    /// 보이는 보통 층.
    pub fn new(
        name: impl Into<String>,
        frames: Vec<OverlayFrame>,
        options: OverlayOptions,
    ) -> Self {
        Self {
            name: name.into(),
            frames,
            outline: Vec::new(),
            options,
            is_hitbox: false,
            visible: true,
        }
    }

    fn count(&self) -> i64 {
        self.frames.len() as i64
    }

    /// `FirstFrame`.
    pub fn first_frame(&self) -> usize {
        i64::from(self.options.ani_start_index)
            .min(self.count() - 1)
            .max(0) as usize
    }

    /// `LastFrame`.
    pub fn last_frame(&self) -> usize {
        let first = self.first_frame() as i64;
        let last = if self.options.ani_end_index < 0 {
            self.count() - 1
        } else {
            i64::from(self.options.ani_end_index)
                .min(self.count() - 1)
                .max(first)
        };
        last.max(0) as usize
    }

    /// `ContentLength`: 고른 프레임 범위를 한 번 도는 길이.
    pub fn content_length(&self) -> i64 {
        match self.frames.len() {
            0 => 1,
            1 => i64::from(self.options.png_delay).max(1),
            _ => {
                let tl = timeline_of(&self.frames);
                (tl[self.last_frame() + 1] - tl[self.first_frame()]).max(1)
            }
        }
    }

    /// `PlaybackLength`.
    pub fn playback_length(&self) -> i64 {
        if self.is_hitbox && self.options.png_delay > 0 {
            i64::from(self.options.png_delay)
        } else {
            self.content_length()
        }
    }

    /// `MovementLength`.
    pub fn movement_length(&self) -> i64 {
        let o = &self.options;
        let travel = travel_length(o.speed_x, o.go_x).max(travel_length(o.speed_y, o.go_y));
        if travel == 0 {
            0
        } else {
            (i64::from(o.move_start_time.max(0)) + travel).min(i64::from(i32::MAX))
        }
    }

    /// `RotationLength`.
    pub fn rotation_length(&self) -> i64 {
        let o = &self.options;
        let travel = travel_length(o.rotation_speed, o.rotation_amount);
        if travel == 0 {
            0
        } else {
            (i64::from(o.rotation_start_time.max(0)) + travel).min(i64::from(i32::MAX))
        }
    }

    /// `ScaleLength`.
    pub fn scale_length(&self) -> i64 {
        let o = &self.options;
        if o.scale_gradation && o.scale != o.scale_dst {
            i64::from(o.scale_end_time.max(0))
        } else {
            0
        }
    }

    /// `Length`: 층 전체 길이.
    pub fn length(&self) -> i64 {
        let o = &self.options;
        self.playback_length()
            .max(if o.full_move {
                self.movement_length()
            } else {
                0
            })
            .max(if o.full_rotate {
                self.rotation_length()
            } else {
                0
            })
            .max(if o.full_scale { self.scale_length() } else { 0 })
    }

    /// `CurrentScale`(1.0 = 100%).
    pub fn scale_at(&self, local: i64) -> f32 {
        let o = &self.options;
        let mut scale = o.scale as f32;
        if o.scale_gradation {
            let progress = gradation_progress(local, o.scale_start_time, o.scale_end_time);
            scale = lerp(scale, o.scale_dst as f32, progress);
        }
        scale / 100.0
    }

    /// `CurrentAngle`(도).
    pub fn angle_at(&self, local: i64) -> f32 {
        let o = &self.options;
        o.angle as f32
            + progress_offset(
                o.rotation_speed,
                o.rotation_amount,
                (local - i64::from(o.rotation_start_time)).max(0),
            )
    }

    /// `Opacity`(0..=1).
    pub fn opacity_at(&self, local: i64) -> f32 {
        let o = &self.options;
        let mut alpha = o.alpha as f32;
        if o.alpha_gradation {
            let progress = gradation_progress(local, o.alpha_start, o.alpha_end);
            alpha = lerp(alpha, o.alpha_dst as f32, progress);
        }
        (alpha / 100.0).clamp(0.0, 1.0)
    }

    /// `Transform`: 뒤집기·크기 → 회전 → 위치+이동.
    pub fn transform_at(&self, local: i64) -> Affine {
        let o = &self.options;
        let s = self.scale_at(local);
        let fx = if o.flip_x { -1.0 } else { 1.0 };
        let fy = if o.flip_y { -1.0 } else { 1.0 };
        let moved = (local - i64::from(o.move_start_time)).max(0);
        let tx = o.pos_x as f32 + progress_offset(o.speed_x, o.go_x, moved);
        let ty = o.pos_y as f32 + progress_offset(o.speed_y, o.go_y, moved);
        Affine::scale(fx * s, fy * s)
            .then(Affine::rotation(self.angle_at(local).to_radians()))
            .then(Affine::translation(tx, ty))
    }

    /// `Seek(time)`: 층 안 시각 `local` 의 상태.
    pub fn pose_at(&self, local: i64) -> LayerPose {
        let local = local.max(0);
        let content_length = self.content_length();
        let mut content_time = local % content_length;
        match self.frames.len() {
            0 => {}
            1 => {
                let delay = i64::from(self.frames[0].delay);
                content_time = if delay <= 0 {
                    0
                } else {
                    content_time * delay / content_length
                };
            }
            _ => content_time += timeline_of(&self.frames)[self.first_frame()],
        }
        let (frame, frame_alpha) = match frame_state(&self.frames, content_time) {
            Some((index, progress)) => {
                let f = &self.frames[index];
                (Some(index), lerp(f.a0 as f32, f.a1 as f32, progress) as i32)
            }
            None => (None, 255),
        };
        let outline = frame_state(&self.outline, content_time).map(|(i, _)| i);
        LayerPose {
            local_time: local,
            frame,
            frame_alpha,
            outline,
            transform: self.transform_at(local),
            opacity: self.opacity_at(local),
        }
    }

    /// `Measure()`: 그 시각 프레임 자리를 변환한 사각형. 숨긴 층은 빈 사각형.
    pub fn measure_at(&self, local: i64) -> Rect {
        if !self.visible {
            return Rect::EMPTY;
        }
        let pose = self.pose_at(local);
        let rect = pose
            .frame
            .map(|i| self.frames[i].rect())
            .unwrap_or(Rect::EMPTY);
        pose.transform.transform_bounds(rect)
    }
}

/// 알파·크기 그라데이션 진행도.
fn gradation_progress(local: i64, start: i32, end: i32) -> f32 {
    if end <= start {
        if local >= i64::from(end) {
            1.0
        } else {
            0.0
        }
    } else {
        ((local - i64::from(start)) as f32 / (i64::from(end) - i64::from(start)) as f32)
            .clamp(0.0, 1.0)
    }
}

/// `FrameAnimator` 를 `content_time` 만큼 돌린 프레임과 진행도.
fn frame_state(frames: &[OverlayFrame], content_time: i64) -> Option<(usize, f32)> {
    if frames.is_empty() {
        return None;
    }
    let timeline = timeline_of(frames);
    let length = *timeline.last().unwrap_or(&0);
    let offset = if length <= 0 {
        0
    } else {
        content_time.rem_euclid(length)
    };
    Some(process_from_timeline(&timeline, offset))
}

/// 그리기·시간줄이 거부한 이유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayError {
    /// 내보낼 프레임 시각이 너무 많다.
    TimelineTooLong { limit: usize },
    /// 캔버스가 너무 크다.
    CanvasTooLarge { width: i64, height: i64 },
    /// 그린 프레임을 다 합친 크기가 너무 크다.
    OutputTooLarge { limit_bytes: usize },
    /// 이 층은 아래 층과 합칠 수 없다(맨 아래이거나 마스크 층).
    CannotMerge { index: usize },
}

impl std::fmt::Display for OverlayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TimelineTooLong { limit } => {
                write!(f, "overlay timeline needs more than {limit} frames")
            }
            Self::CanvasTooLarge { width, height } => {
                write!(f, "overlay canvas {width}x{height} is too large")
            }
            Self::OutputTooLarge { limit_bytes } => {
                write!(f, "overlay frames exceed {limit_bytes} bytes")
            }
            Self::CannotMerge { index } => {
                write!(f, "overlay layer {index} cannot be merged down")
            }
        }
    }
}

impl std::error::Error for OverlayError {}

/// 그리기 한도.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderLimits {
    /// 캔버스 한 변.
    pub max_side: u32,
    /// 캔버스 픽셀 수.
    pub max_pixels: u64,
    /// 시간줄 프레임 수(합치기 전).
    pub max_frames: usize,
    /// 같은 프레임을 합친 뒤 RGBA 바이트 합.
    pub max_output_bytes: usize,
}

impl Default for RenderLimits {
    fn default() -> Self {
        Self {
            max_side: 4096,
            max_pixels: 16 * 1024 * 1024,
            max_frames: 20_000,
            max_output_bytes: 512 * 1024 * 1024,
        }
    }
}

/// 그리기 설정.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderOptions {
    /// `ImageHandlerConfig.MinDelay`(원본 기본 30ms).
    pub preferred_delay: i64,
    /// 인코더의 최대 프레임 지연(없으면 자르지 않음).
    pub max_delay: Option<i64>,
    /// straight RGBA 배경(투명이면 `[0; 4]`).
    pub background: [u8; 4],
    /// 그릴 영역. 없으면 모든 시각의 층 자리를 합친 범위.
    pub viewport: Option<Rect>,
    /// 출력 크기. 없으면 영역 크기.
    pub target_size: Option<(u32, u32)>,
    pub limits: RenderLimits,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            preferred_delay: 30,
            max_delay: None,
            background: [0; 4],
            viewport: None,
            target_size: None,
            limits: RenderLimits::default(),
        }
    }
}

/// 그린 프레임 하나(straight RGBA8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedFrame {
    pub rgba: Vec<u8>,
    pub delay_ms: u32,
}

/// 그린 애니메이션. `viewport` 는 장면 좌표에서 그린 영역.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayRender {
    pub width: u32,
    pub height: u32,
    pub viewport: Rect,
    pub frames: Vec<RenderedFrame>,
}

/// 여러 층을 겹친 장면(오버레이 모드의 `AnimationRecoder`).
#[derive(Debug, Clone, Default)]
pub struct OverlayScene {
    pub layers: Vec<OverlayLayer>,
}

impl OverlayScene {
    pub fn new(layers: Vec<OverlayLayer>) -> Self {
        Self { layers }
    }

    /// `CanMergeOverlayDown`: 위 층과 바로 아래 층이 모두 마스크 없는 층이어야 합친다.
    #[must_use]
    pub fn can_merge_down(&self, index: usize) -> bool {
        // 숨긴 층은 합치지 않는다: 숨긴 그림이 합친 층에 섞여 다시 뗄 수 없게 된다.
        index > 0
            && index < self.layers.len()
            && [&self.layers[index], &self.layers[index - 1]]
                .iter()
                .all(|l| l.visible && l.options.masking_type == MaskingType::None)
    }

    /// `MergeOverlayDown`: `index` 층과 그 아래 층을 30ms 시간줄로 구워 프레임 층 하나로 바꾼다.
    ///
    /// 원본은 두 층을 따로 구워(`BakeOverlayLayer`) 시작 시각 차이만큼 빈 프레임을 앞에 붙인 뒤
    /// 합친다. 같은 시각에 같은 그림이므로 여기서는 두 층만의 장면을 한 번에 그린다. 새 층은
    /// 흰색·알파 100, 시작 시각은 둘 중 이른 쪽, 이름은 `아래+위`.
    ///
    /// # Errors
    ///
    /// 합칠 수 없는 층이거나 그리기가 한도를 넘으면 [`OverlayError`].
    pub fn merge_down(
        &mut self,
        index: usize,
        options: &RenderOptions,
    ) -> Result<(), OverlayError> {
        if !self.can_merge_down(index) {
            return Err(OverlayError::CannotMerge { index });
        }
        let mut lower = self.layers[index - 1].clone();
        let mut upper = self.layers[index].clone();
        // `item_times` 처럼 음수 시작은 0 으로 본다. 그래야 합친 뒤 시간선이 같다.
        lower.options.ani_offset = lower.options.ani_offset.max(0);
        upper.options.ani_offset = upper.options.ani_offset.max(0);
        let start = lower.options.ani_offset.min(upper.options.ani_offset);
        lower.options.ani_offset -= start;
        upper.options.ani_offset -= start;
        let name = format!("{}+{}", lower.name, upper.name);
        let sub = OverlayScene::new(vec![lower, upper]);
        let render = sub.render(&RenderOptions {
            preferred_delay: 30,
            max_delay: None,
            background: [0; 4],
            viewport: None,
            target_size: None,
            limits: options.limits,
        })?;
        let origin = (-render.viewport.x, -render.viewport.y);
        let frames: Vec<OverlayFrame> = render
            .frames
            .into_iter()
            .map(|f| {
                OverlayFrame::new(
                    render.width,
                    render.height,
                    f.rgba,
                    origin,
                    f.delay_ms.min(i32::MAX as u32) as i32,
                )
            })
            .collect();
        let length = frames
            .iter()
            .map(|f| i64::from(f.delay))
            .sum::<i64>()
            .min(i64::from(i32::MAX)) as i32;
        let merged = OverlayLayer::new(
            name,
            frames,
            OverlayOptions {
                color: [255, 255, 255, 255],
                alpha: 100,
                ani_end_index: -1,
                ani_offset: start,
                png_delay: length,
                ..OverlayOptions::default()
            },
        );
        self.layers[index - 1] = merged;
        self.layers.remove(index);
        Ok(())
    }

    /// `ItemTimes`: 층마다 (시작, 끝).
    pub fn item_times(&self) -> Vec<(i64, i64)> {
        self.layers
            .iter()
            .map(|l| {
                let start = i64::from(l.options.ani_offset.max(0));
                (start, start + l.length())
            })
            .collect()
    }

    /// `GetMaxLength`.
    pub fn max_length(&self) -> i64 {
        self.item_times().iter().map(|t| t.1).max().unwrap_or(0)
    }

    /// `GetPlayingAni`: 시각 `t` 에 그리는 층.
    fn playing(times: &[(i64, i64)], max_length: i64, t: i64) -> impl Iterator<Item = usize> + '_ {
        times
            .iter()
            .enumerate()
            .filter(move |(_, (s, e))| max_length == 0 || (t >= *s && t < *e))
            .map(|(i, _)| i)
    }

    /// `GetGifTimeLine`(오버레이 경로): 바뀌는 시각마다 끊은 프레임 지연 목록.
    pub fn gif_timeline(
        &self,
        preferred_delay: i64,
        max_delay: Option<i64>,
        max_frames: usize,
    ) -> Result<Vec<i64>, OverlayError> {
        let too_long = OverlayError::TimelineTooLong { limit: max_frames };
        // 프레임 N 개에는 경계 N+1 개가 든다. 점 검사는 마지막 경계를 세지 않는다.
        let preferred = preferred_delay.max(1);
        let max_delay = max_delay.map(|m| m.max(preferred));
        let max_length = self.max_length();
        let times = self.item_times();
        let mut boundaries: BTreeSet<i64> = [0, max_length].into_iter().collect();
        for (layer, &(start, end)) in self.layers.iter().zip(&times) {
            let mut points: BTreeSet<i64> = [start, end].into_iter().collect();
            let mut animated: Vec<(i64, i64)> = Vec::new();
            let mut add_range = |points: &mut BTreeSet<i64>, first: i64, last: i64| {
                let first = first.max(start);
                let last = last.min(end);
                if first < last {
                    points.insert(first);
                    points.insert(last);
                    animated.push((first, last));
                }
            };
            let o = &layer.options;
            if o.alpha_gradation && o.alpha != o.alpha_dst {
                if o.alpha_end > o.alpha_start {
                    add_range(
                        &mut points,
                        start + i64::from(o.alpha_start),
                        start + i64::from(o.alpha_end),
                    );
                } else {
                    points.insert(start.max(end.min(start + i64::from(o.alpha_end))));
                }
            }
            if o.scale_gradation && o.scale != o.scale_dst {
                if o.scale_end_time > o.scale_start_time {
                    add_range(
                        &mut points,
                        start + i64::from(o.scale_start_time),
                        start + i64::from(o.scale_end_time),
                    );
                } else {
                    points.insert(start.max(end.min(start + i64::from(o.scale_end_time))));
                }
            }
            let movement = layer.movement_length();
            if movement > i64::from(o.move_start_time) {
                add_range(
                    &mut points,
                    start + i64::from(o.move_start_time),
                    start + movement,
                );
            }
            let rotation = layer.rotation_length();
            if rotation > i64::from(o.rotation_start_time) {
                add_range(
                    &mut points,
                    start + i64::from(o.rotation_start_time),
                    start + rotation,
                );
            }
            if !layer.frames.is_empty() {
                let content_length = layer.content_length();
                let single = layer.frames.len() == 1;
                let mut cycle = start;
                while cycle < end {
                    let mut time = cycle;
                    for f in &layer.frames[layer.first_frame()..=layer.last_frame()] {
                        if time >= end {
                            break;
                        }
                        let step = if single {
                            content_length
                        } else {
                            i64::from(f.delay)
                        };
                        let next = end.min(time + step);
                        points.insert(next);
                        if f.a0 != f.a1 {
                            add_range(&mut points, time, next);
                        }
                        time = next;
                    }
                    if points.len() > max_frames.saturating_add(1) {
                        return Err(too_long);
                    }
                    cycle += content_length;
                }
            }
            let points: Vec<i64> = points.into_iter().collect();
            boundaries.extend(points.iter().copied());
            for pair in points.windows(2) {
                let (first, last) = (pair[0], pair[1]);
                if animated.iter().any(|r| r.0 < last && r.1 > first) {
                    let mut t = first + preferred;
                    while t <= last - preferred {
                        boundaries.insert(t);
                        t += preferred;
                        if boundaries.len() > max_frames.saturating_add(1) {
                            return Err(too_long);
                        }
                    }
                }
            }
            if boundaries.len() > max_frames.saturating_add(1) {
                return Err(too_long);
            }
        }
        let points: Vec<i64> = boundaries
            .into_iter()
            .filter(|t| *t >= 0 && *t <= max_length)
            .collect();
        let mut timeline = Vec::new();
        for pair in points.windows(2) {
            let mut remaining = pair[1] - pair[0];
            if let Some(max) = max_delay {
                while remaining > max {
                    timeline.push(max);
                    remaining -= max;
                    if timeline.len() > max_frames {
                        return Err(too_long);
                    }
                }
            }
            timeline.push(remaining);
            if timeline.len() > max_frames {
                return Err(too_long);
            }
        }
        Ok(timeline)
    }

    /// `SaveAsGif` 의 캔버스 범위: 프레임 시각마다(마지막 끝 제외) 모든 층의 자리를 합친다.
    /// 아직 재생 전이거나 끝난 층은 마지막으로 찾아간 시각의 자리로 센다(원본과 같음).
    pub fn measure_bounds(&self, timeline: &[i64]) -> Rect {
        let times = self.item_times();
        let max_length = self.max_length();
        let mut last_local = vec![0i64; self.layers.len()];
        let mut bounds = Rect::EMPTY;
        let mut t = 0i64;
        for delay in timeline {
            for (layer, local) in self.layers.iter().zip(&last_local) {
                bounds = bounds.union_visible(layer.measure_at(*local));
            }
            t += delay;
            for i in Self::playing(&times, max_length, t) {
                last_local[i] = t - times[i].0;
            }
        }
        if bounds.is_empty() {
            Rect::new(0, 0, 1, 1)
        } else {
            bounds
        }
    }

    /// 시각 `t` 한 장을 `viewport` 영역으로 `target` 크기에 그린다(straight RGBA8).
    pub fn render_at(
        &self,
        t: i64,
        viewport: Rect,
        target: (u32, u32),
        background: [u8; 4],
    ) -> Vec<u8> {
        let times = self.item_times();
        let max_length = self.max_length();
        let poses: Vec<(usize, LayerPose)> = Self::playing(&times, max_length, t)
            .map(|i| (i, self.layers[i].pose_at(t - times[i].0)))
            .collect();
        let world = world_matrix(viewport, target);
        let mut canvas = Canvas::new(target.0, target.1);
        let has_mask = poses.iter().any(|(i, _)| {
            let l = &self.layers[*i];
            l.visible && l.options.masking_type != MaskingType::None
        });
        if !has_mask {
            canvas.clear(premultiply(background));
            for (i, pose) in &poses {
                draw_layer(&mut canvas, &self.layers[*i], pose, world, false);
            }
        } else {
            let mut composition = Canvas::new(target.0, target.1);
            for (i, pose) in &poses {
                let layer = &self.layers[*i];
                if layer.options.masking_type == MaskingType::None {
                    draw_layer(&mut composition, layer, pose, world, false);
                    continue;
                }
                if !layer.visible {
                    continue;
                }
                let mut mask = Canvas::new(target.0, target.1);
                let outside = layer.options.mask_outside;
                mask.clear(if outside { [255; 4] } else { [0; 4] });
                if outside {
                    clear_mask_area(&mut mask, layer, pose, world);
                }
                draw_layer(&mut mask, layer, pose, world, true);
                composition.apply_mask(&mask, layer.options.masking_type);
            }
            canvas.clear(premultiply(background));
            canvas.over_premultiplied(&composition);
        }
        canvas.into_straight()
    }

    /// 전체 애니메이션을 그린다. 같은 그림이 이어지면 한 프레임으로 합친다(`MergeFrames`).
    pub fn render(&self, options: &RenderOptions) -> Result<OverlayRender, OverlayError> {
        let limits = options.limits;
        let mut timeline = self.gif_timeline(
            options.preferred_delay,
            options.max_delay,
            limits.max_frames,
        )?;
        if timeline.is_empty() {
            // 길이 0 장면: 원본은 그릴 시각이 없다. 한 장은 남긴다.
            timeline.push(i64::from(crate::DEFAULT_FRAME_DELAY_MS));
        }
        let viewport = options
            .viewport
            .unwrap_or_else(|| self.measure_bounds(&timeline));
        if viewport.is_empty() {
            return Err(OverlayError::CanvasTooLarge {
                width: i64::from(viewport.width),
                height: i64::from(viewport.height),
            });
        }
        let target = options
            .target_size
            .unwrap_or((viewport.width.max(1) as u32, viewport.height.max(1) as u32));
        check_canvas(target, &limits)?;
        let frame_bytes = target.0 as usize * target.1 as usize * 4;
        let mut frames: Vec<RenderedFrame> = Vec::new();
        let mut t = 0i64;
        for delay in timeline {
            let rgba = self.render_at(t, viewport, target, options.background);
            let delay_ms = delay.clamp(0, i64::from(u32::MAX)) as u32;
            // 같은 그림을 합쳐도 인코더 최대 지연은 넘기지 않는다.
            let fits = |prev: &RenderedFrame| {
                options.max_delay.is_none_or(|max| {
                    i64::from(prev.delay_ms) + i64::from(delay_ms)
                        <= max.max(options.preferred_delay.max(1))
                })
            };
            match frames.last_mut() {
                Some(prev) if prev.rgba == rgba && fits(prev) => {
                    prev.delay_ms = prev.delay_ms.saturating_add(delay_ms);
                }
                _ => {
                    if (frames.len() + 1).saturating_mul(frame_bytes) > limits.max_output_bytes {
                        return Err(OverlayError::OutputTooLarge {
                            limit_bytes: limits.max_output_bytes,
                        });
                    }
                    frames.push(RenderedFrame { rgba, delay_ms });
                }
            }
            t += delay;
        }
        Ok(OverlayRender {
            width: target.0,
            height: target.1,
            viewport,
            frames,
        })
    }
}

fn check_canvas(target: (u32, u32), limits: &RenderLimits) -> Result<(), OverlayError> {
    let (w, h) = target;
    if w == 0
        || h == 0
        || w > limits.max_side
        || h > limits.max_side
        || u64::from(w) * u64::from(h) > limits.max_pixels
    {
        return Err(OverlayError::CanvasTooLarge {
            width: i64::from(w),
            height: i64::from(h),
        });
    }
    Ok(())
}

/// `Matrix.CreateTranslation(-left, -top)`, 출력 크기가 다르면 그 비율로 늘림.
fn world_matrix(viewport: Rect, target: (u32, u32)) -> Affine {
    let mut world = Affine::translation(-(viewport.x as f32), -(viewport.y as f32));
    if (target.0 as i64, target.1 as i64) != (i64::from(viewport.width), i64::from(viewport.height))
        && viewport.width > 0
        && viewport.height > 0
    {
        world = world.then(Affine::scale(
            target.0 as f32 / viewport.width as f32,
            target.1 as f32 / viewport.height as f32,
        ));
    }
    world
}

fn premultiply(c: [u8; 4]) -> [u8; 4] {
    let a = u32::from(c[3]);
    let m = |v: u8| ((u32::from(v) * a + 127) / 255) as u8;
    [m(c[0]), m(c[1]), m(c[2]), c[3]]
}

/// 그 층의 지금 프레임(과 외곽선)을 그린다(`AnimationGraphics.Draw(OverlayAnimator)`).
fn draw_layer(
    canvas: &mut Canvas,
    layer: &OverlayLayer,
    pose: &LayerPose,
    world: Affine,
    masking: bool,
) {
    if !layer.visible {
        return;
    }
    let Some(frame) = pose.frame.map(|i| &layer.frames[i]) else {
        return;
    };
    if !frame.has_texture() {
        return;
    }
    let layer_world = pose.transform.then(world);
    let color = layer.options.color;
    let tint_alpha = (pose.frame_alpha as f32 * pose.opacity * f32::from(color[3]) / 255.0)
        .clamp(0.0, 255.0) as u8;
    canvas.draw_texture(
        frame,
        [color[0], color[1], color[2], tint_alpha],
        layer_world,
    );
    if !masking {
        if let Some(outline) = pose.outline.map(|i| &layer.outline[i]) {
            if outline.has_texture() {
                canvas.draw_texture(outline, color, layer_world);
            }
        }
    }
}

/// `ClearMaskArea`: 지금 프레임 자리를 마스크에서 투명으로 비운다.
fn clear_mask_area(mask: &mut Canvas, layer: &OverlayLayer, pose: &LayerPose, world: Affine) {
    let area = pose
        .frame
        .map(|i| layer.frames[i].rect())
        .unwrap_or(Rect::EMPTY);
    if area.is_empty() {
        return;
    }
    let m = pose.transform.then(world);
    mask.fill_quad(area, m, [0; 4]);
}

/// premultiplied RGBA8 렌더 타깃.
struct Canvas {
    width: u32,
    height: u32,
    px: Vec<u8>,
}

fn unorm(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

impl Canvas {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            px: vec![0; width as usize * height as usize * 4],
        }
    }

    fn clear(&mut self, premul: [u8; 4]) {
        for p in self.px.as_chunks_mut::<4>().0 {
            *p = premul;
        }
    }

    /// 변환된 사각형이 덮는 픽셀(중심 기준)마다 `f(x, y, u, v)` 를 부른다.
    fn for_each_covered(&mut self, rect: Rect, m: Affine, mut f: impl FnMut(&mut [u8], f64, f64)) {
        let Some(inv) = m.inverse() else {
            return;
        };
        let b = m.transform_bounds(rect);
        let x0 = b.x.max(0);
        let y0 = b.y.max(0);
        let x1 = b.right().min(self.width.min(i32::MAX as u32) as i32);
        let y1 = b.bottom().min(self.height.min(i32::MAX as u32) as i32);
        let (rl, rt) = (f64::from(rect.x), f64::from(rect.y));
        let (rr, rb) = (f64::from(rect.right()), f64::from(rect.bottom()));
        let w = self.width as usize;
        for y in y0..y1 {
            let cy = f64::from(y) + 0.5;
            for x in x0..x1 {
                let cx = f64::from(x) + 0.5;
                let u = cx * inv[0] + cy * inv[2] + inv[4];
                let v = cx * inv[1] + cy * inv[3] + inv[5];
                if u >= rl && u < rr && v >= rt && v < rb {
                    let at = (y as usize * w + x as usize) * 4;
                    f(&mut self.px[at..at + 4], u - rl, v - rt);
                }
            }
        }
    }

    /// `SpriteBatch.Draw(texture, 0, null, tint, 0, origin, 1)` 을 `NonPremultipled_Hidef` 로.
    fn draw_texture(&mut self, frame: &OverlayFrame, tint: [u8; 4], m: Affine) {
        let rect = frame.rect();
        let tint = tint.map(|c| f32::from(c) / 255.0);
        let (tw, th) = (frame.width as usize, frame.height as usize);
        let tex = &frame.rgba;
        self.for_each_covered(rect, m, |dst, u, v| {
            let s = sample_bilinear(tex, tw, th, u, v);
            let sa = s[3] * tint[3];
            if sa <= 0.0 {
                return;
            }
            let inv = 1.0 - sa;
            for c in 0..3 {
                let d = f32::from(dst[c]) / 255.0;
                dst[c] = unorm(s[c] * tint[c] * sa + d * inv);
            }
            let da = f32::from(dst[3]) / 255.0;
            dst[3] = unorm(sa + da * inv);
        });
    }

    /// `BlendState.Opaque` 로 사각형을 한 값으로 덮어쓴다.
    fn fill_quad(&mut self, rect: Rect, m: Affine, premul: [u8; 4]) {
        self.for_each_covered(rect, m, |dst, _, _| dst.copy_from_slice(&premul));
    }

    /// Erase: `dst·(1−maskA)`, Keep: `dst·maskA`(색·알파 모두).
    fn apply_mask(&mut self, mask: &Canvas, kind: MaskingType) {
        for (d, m) in self
            .px
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(mask.px.as_chunks::<4>().0)
        {
            let ma = f32::from(m[3]) / 255.0;
            let k = match kind {
                MaskingType::Keep => ma,
                _ => 1.0 - ma,
            };
            for c in d.iter_mut() {
                *c = unorm(f32::from(*c) / 255.0 * k);
            }
        }
    }

    /// `BlendState.AlphaBlend`(premultiplied 원본)로 `src` 를 위에 겹친다.
    fn over_premultiplied(&mut self, src: &Canvas) {
        for (d, s) in self
            .px
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(src.px.as_chunks::<4>().0)
        {
            let inv = 1.0 - f32::from(s[3]) / 255.0;
            for c in 0..4 {
                d[c] = unorm(f32::from(s[c]) / 255.0 + f32::from(d[c]) / 255.0 * inv);
            }
        }
    }

    /// `PngEffect`(AlphaMix 끔): 알파로 나눠 straight RGBA 로.
    fn into_straight(mut self) -> Vec<u8> {
        for p in self.px.as_chunks_mut::<4>().0 {
            let a = u32::from(p[3]);
            if a == 0 {
                *p = [0; 4];
                continue;
            }
            for c in p.iter_mut().take(3) {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
        self.px
    }
}

/// `LinearClamp` 이중선형 샘플(straight 값, 0..=1). `u`·`v` 는 텍스처 픽셀 좌표.
fn sample_bilinear(tex: &[u8], w: usize, h: usize, u: f64, v: f64) -> [f32; 4] {
    let fx = u - 0.5;
    let fy = v - 0.5;
    let x0f = fx.floor();
    let y0f = fy.floor();
    let tx = (fx - x0f) as f32;
    let ty = (fy - y0f) as f32;
    let clamp_x = |x: f64| x.clamp(0.0, (w - 1) as f64) as usize;
    let clamp_y = |y: f64| y.clamp(0.0, (h - 1) as f64) as usize;
    let (x0, x1) = (clamp_x(x0f), clamp_x(x0f + 1.0));
    let (y0, y1) = (clamp_y(y0f), clamp_y(y0f + 1.0));
    let px = |x: usize, y: usize, c: usize| f32::from(tex[(y * w + x) * 4 + c]) / 255.0;
    let mut out = [0.0f32; 4];
    for (c, o) in out.iter_mut().enumerate() {
        let top = lerp(px(x0, y0, c), px(x1, y0, c), tx);
        let bottom = lerp(px(x0, y1, c), px(x1, y1, c), tx);
        *o = lerp(top, bottom, ty);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, c: [u8; 4], origin: (i32, i32), delay: i32) -> OverlayFrame {
        let px: Vec<u8> = std::iter::repeat_n(c, (w * h) as usize).flatten().collect();
        OverlayFrame::new(w, h, px, origin, delay)
    }

    fn layer(frames: Vec<OverlayFrame>, options: OverlayOptions) -> OverlayLayer {
        OverlayLayer::new("l", frames, options)
    }

    fn opts() -> OverlayOptions {
        OverlayOptions::for_source(300, false)
    }

    #[test]
    fn merge_down_keeps_the_picture_and_takes_the_earlier_start() {
        let mut red = opts();
        red.ani_offset = 40;
        red.png_delay = 100;
        let mut blue = opts();
        blue.ani_offset = 100;
        blue.pos_x = 1;
        blue.png_delay = 90;
        let mut top = opts();
        top.ani_offset = 0;
        let scene = OverlayScene::new(vec![
            OverlayLayer::new("red", vec![solid(2, 2, [255, 0, 0, 255], (0, 0), 0)], red),
            OverlayLayer::new("blue", vec![solid(2, 2, [0, 0, 255, 128], (0, 0), 0)], blue),
            layer(vec![solid(1, 1, [0, 255, 0, 255], (5, 5), 300)], top),
        ]);
        let before = scene.render(&RenderOptions::default()).unwrap();
        let mut merged = scene.clone();
        assert!(!merged.can_merge_down(0));
        merged.merge_down(1, &RenderOptions::default()).unwrap();
        assert_eq!(merged.layers.len(), 2);
        let m = &merged.layers[0];
        assert_eq!(m.name, "red+blue");
        assert_eq!(m.options.ani_offset, 40);
        assert_eq!(m.options.alpha, 100);
        assert_eq!(merged.item_times()[0], (40, 40 + 150));
        let after = merged.render(&RenderOptions::default()).unwrap();
        assert_eq!(after.viewport, before.viewport);
        assert_eq!(after.frames, before.frames);
    }

    #[test]
    fn merge_down_treats_negative_starts_like_the_timeline_does() {
        // 리뷰 #147: 시작 -100 과 0 인 두 층은 같은 100ms 를 함께 산다.
        let mut low = opts();
        low.ani_offset = -100;
        low.png_delay = 100;
        let mut up = opts();
        up.png_delay = 100;
        let scene = OverlayScene::new(vec![
            OverlayLayer::new("low", vec![solid(2, 2, [255, 0, 0, 255], (0, 0), 0)], low),
            OverlayLayer::new("up", vec![solid(2, 2, [0, 0, 255, 255], (0, 0), 0)], up),
        ]);
        let before = scene.render(&RenderOptions::default()).unwrap();
        let mut merged = scene.clone();
        merged.merge_down(1, &RenderOptions::default()).unwrap();
        assert_eq!(merged.item_times(), vec![(0, 100)]);
        let after = merged.render(&RenderOptions::default()).unwrap();
        assert_eq!(after.frames, before.frames);
    }

    #[test]
    fn hidden_layers_do_not_merge() {
        // 리뷰 #147: 숨긴 층을 합치면 숨긴 그림이 섞인다.
        let mut scene = OverlayScene::new(vec![
            layer(vec![solid(1, 1, [255, 0, 0, 255], (0, 0), 100)], opts()),
            layer(vec![solid(1, 1, [0, 0, 255, 255], (0, 0), 100)], opts()),
        ]);
        scene.layers[1].visible = false;
        assert!(!scene.can_merge_down(1));
        assert!(scene.merge_down(1, &RenderOptions::default()).is_err());
        scene.layers[1].visible = true;
        assert!(scene.can_merge_down(1));
    }

    #[test]
    fn mask_layers_do_not_merge() {
        let mut masked = opts();
        masked.masking_type = MaskingType::Erase;
        let mut scene = OverlayScene::new(vec![
            layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], opts()),
            layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], masked),
        ]);
        assert!(!scene.can_merge_down(1));
        assert!(matches!(
            scene.merge_down(1, &RenderOptions::default()),
            Err(OverlayError::CannotMerge { index: 1 })
        ));
        assert_eq!(scene.layers.len(), 2);
    }

    #[test]
    fn defaults_match_new_overlay_options() {
        let d = OverlayOptions::default();
        assert!(d.full_move && d.full_rotate && d.full_scale);
        assert_eq!((d.scale, d.scale_dst, d.alpha), (100, 100, 0));
        let png = OverlayOptions::for_source(500, true);
        assert_eq!(
            (png.png_delay, png.alpha_end, png.ani_end_index),
            (120, 120, -1)
        );
        assert_eq!(png.color, [255; 4]);
        let ani = OverlayOptions::for_source(0, false);
        assert_eq!((ani.png_delay, ani.alpha_end), (1, 1));
    }

    #[test]
    fn frame_range_and_lengths() {
        let frames: Vec<_> = [100, 200, 300, 400]
            .iter()
            .map(|d| solid(1, 1, [255; 4], (0, 0), *d))
            .collect();
        let mut o = opts();
        o.ani_start_index = 1;
        o.ani_end_index = 2;
        let l = layer(frames.clone(), o.clone());
        assert_eq!((l.first_frame(), l.last_frame()), (1, 2));
        assert_eq!(l.content_length(), 500);
        // 범위 밖 값은 잘린다.
        o.ani_start_index = 9;
        o.ani_end_index = 1;
        let l = layer(frames.clone(), o.clone());
        assert_eq!((l.first_frame(), l.last_frame()), (3, 3));
        assert_eq!(l.content_length(), 400);
        o.ani_start_index = 0;
        o.ani_end_index = -1;
        let l = layer(frames, o);
        assert_eq!(l.content_length(), 1000);
        // 한 장은 png_delay, 없으면 1.
        let mut o = opts();
        o.png_delay = 0;
        assert_eq!(
            layer(vec![solid(1, 1, [255; 4], (0, 0), 90)], o.clone()).content_length(),
            1
        );
        assert_eq!(layer(Vec::new(), o).content_length(), 1);
    }

    #[test]
    fn motion_lengths_extend_the_layer() {
        let mut o = opts();
        o.png_delay = 100;
        o.speed_x = 30;
        o.go_x = 100; // 3.334 s → 3334 ms
        o.move_start_time = 50;
        o.rotation_speed = -90;
        o.rotation_amount = 45; // 500 ms
        o.rotation_start_time = 10;
        let l = layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], o.clone());
        assert_eq!(l.movement_length(), 50 + 3334);
        assert_eq!(l.rotation_length(), 510);
        assert_eq!(l.length(), 3384);
        o.full_move = false;
        let l = layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], o.clone());
        assert_eq!(l.length(), 510);
        o.full_rotate = false;
        o.scale_gradation = true;
        o.scale_dst = 50;
        o.scale_end_time = 800;
        let l = layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], o);
        assert_eq!(l.length(), 800);
        // 끝나면 목표 크기에 머문다.
        assert_eq!(l.scale_at(400), 0.75);
        assert_eq!(l.scale_at(5000), 0.5);
    }

    #[test]
    fn hitbox_playback_uses_png_delay() {
        let mut o = opts();
        o.png_delay = 700;
        let mut l = layer(
            vec![
                solid(1, 1, [255; 4], (0, 0), 100),
                solid(1, 1, [255; 4], (0, 0), 100),
            ],
            o,
        );
        assert_eq!(l.playback_length(), 200);
        l.is_hitbox = true;
        assert_eq!(l.playback_length(), 700);
    }

    #[test]
    fn seek_picks_frames_and_fades_alpha() {
        let mut a = solid(1, 1, [255; 4], (0, 0), 100);
        a.a0 = 0;
        a.a1 = 200;
        let b = solid(1, 1, [255; 4], (0, 0), 100);
        let mut o = opts();
        o.ani_start_index = 0;
        let l = layer(vec![a, b], o);
        let p = l.pose_at(50);
        assert_eq!((p.frame, p.frame_alpha), (Some(0), 100));
        assert_eq!(l.pose_at(100).frame, Some(1));
        // 길이(200)를 넘으면 다시 처음부터.
        assert_eq!(l.pose_at(250).frame, Some(0));
        assert_eq!(l.pose_at(-5).local_time, 0);
    }

    #[test]
    fn seek_starts_at_selected_frame() {
        let frames: Vec<_> = [100, 100, 100]
            .iter()
            .map(|d| solid(1, 1, [255; 4], (0, 0), *d))
            .collect();
        let mut o = opts();
        o.ani_start_index = 1;
        o.ani_end_index = 1;
        let l = layer(frames, o);
        assert_eq!(l.pose_at(0).frame, Some(1));
        assert_eq!(l.pose_at(99).frame, Some(1));
        assert_eq!(l.pose_at(100).frame, Some(1));
    }

    #[test]
    fn single_frame_scales_time_to_its_delay() {
        let mut f = solid(1, 1, [255; 4], (0, 0), 100);
        f.a0 = 0;
        f.a1 = 255;
        let mut o = opts();
        o.png_delay = 1000;
        let l = layer(vec![f], o);
        // 500/1000 → 50/100 진행.
        assert_eq!(l.pose_at(500).frame_alpha, 127);
    }

    #[test]
    fn transform_moves_rotates_and_flips() {
        let mut o = opts();
        o.pos_x = 10;
        o.pos_y = 20;
        o.speed_x = 100;
        o.go_x = 50;
        o.speed_y = -100;
        o.go_y = 1000;
        let l = layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], o.clone());
        let (x, y) = l.transform_at(200).apply(0.0, 0.0);
        assert_eq!((x, y), (30.0, 0.0));
        // 거리 끝에서 멈춘다(x 는 50 까지).
        let (x, _) = l.transform_at(10_000).apply(0.0, 0.0);
        assert_eq!(x, 60.0);
        o.speed_x = 0;
        o.speed_y = 0;
        o.pos_x = 0;
        o.pos_y = 0;
        o.angle = 90;
        o.flip_x = true;
        o.scale = 200;
        let l = layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], o);
        // (1,0) → 뒤집기·두 배 (-2,0) → 90° 시계 (0,-2)
        let (x, y) = l.transform_at(0).apply(1.0, 0.0);
        assert!(x.abs() < 1e-5 && (y + 2.0).abs() < 1e-5, "{x} {y}");
    }

    #[test]
    fn opacity_gradation_and_clamp() {
        let mut o = opts();
        o.alpha = 100;
        o.alpha_gradation = true;
        o.alpha_dst = 0;
        o.alpha_start = 100;
        o.alpha_end = 300;
        let l = layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], o.clone());
        assert_eq!(l.opacity_at(0), 1.0);
        assert_eq!(l.opacity_at(200), 0.5);
        assert_eq!(l.opacity_at(400), 0.0);
        o.alpha_gradation = false;
        o.alpha = 150;
        assert_eq!(layer(Vec::new(), o).opacity_at(0), 1.0);
    }

    #[test]
    fn measure_follows_transform() {
        let mut o = opts();
        o.pos_x = 5;
        o.scale = 50;
        let l = layer(vec![solid(4, 2, [255; 4], (2, 1), 100)], o);
        assert_eq!(l.measure_at(0), Rect::new(4, -1, 2, 2));
        let mut hidden = l.clone();
        hidden.visible = false;
        assert!(hidden.measure_at(0).is_empty());
    }

    #[test]
    fn timeline_cuts_at_frames_and_samples_animated_ranges() {
        let mut a = solid(1, 1, [255; 4], (0, 0), 100);
        a.a0 = 0;
        let b = solid(1, 1, [255; 4], (0, 0), 50);
        let scene = OverlayScene::new(vec![layer(vec![a, b], opts())]);
        assert_eq!(scene.max_length(), 150);
        // 0..100 은 알파가 바뀌어 30ms 로 쪼갠다(마지막 조각은 남은 길이).
        let tl = scene.gif_timeline(30, None, 1000).unwrap();
        assert_eq!(tl, vec![30, 30, 40, 50]);
        let tl = scene.gif_timeline(30, Some(20), 1000).unwrap();
        assert_eq!(tl, vec![30, 30, 30, 10, 30, 20]);
    }

    #[test]
    fn timeline_includes_offset_layers_and_motion() {
        let still = layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], {
            let mut o = OverlayOptions::for_source(100, true);
            o.png_delay = 100;
            o
        });
        let mut o = OverlayOptions::for_source(100, true);
        o.png_delay = 100;
        o.ani_offset = 150;
        o.speed_x = 1000;
        o.go_x = 100; // 100 ms
        let moving = layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], o);
        let scene = OverlayScene::new(vec![still, moving]);
        assert_eq!(scene.item_times(), vec![(0, 100), (150, 250)]);
        let tl = scene.gif_timeline(30, None, 1000).unwrap();
        assert_eq!(tl, vec![100, 50, 30, 30, 40]);
    }

    #[test]
    fn timeline_limit_counts_frames_not_boundaries() {
        let scene = OverlayScene::new(vec![layer(
            vec![solid(1, 1, [255; 4], (0, 0), 100)],
            opts(),
        )]);
        assert_eq!(scene.gif_timeline(30, None, 1).unwrap(), vec![300]);
        assert!(scene.gif_timeline(30, Some(100), 2).is_err());
        assert_eq!(scene.gif_timeline(30, Some(100), 3).unwrap(), vec![100; 3]);
    }

    #[test]
    fn merging_keeps_the_max_delay() {
        let scene = OverlayScene::new(vec![layer(
            vec![solid(1, 1, [255; 4], (0, 0), 100)],
            opts(),
        )]);
        let out = scene
            .render(&RenderOptions {
                max_delay: Some(100),
                ..RenderOptions::default()
            })
            .unwrap();
        let delays: Vec<u32> = out.frames.iter().map(|f| f.delay_ms).collect();
        assert_eq!(delays, vec![100, 100, 100]);
    }

    #[test]
    fn timeline_refuses_too_many_frames() {
        let mut o = opts();
        o.png_delay = 1;
        o.speed_x = 1;
        o.go_x = 1_000_000;
        let scene = OverlayScene::new(vec![layer(vec![solid(1, 1, [255; 4], (0, 0), 1)], o)]);
        assert_eq!(
            scene.gif_timeline(30, None, 100),
            Err(OverlayError::TimelineTooLong { limit: 100 })
        );
    }

    #[test]
    fn renders_tinted_layers_in_order() {
        let red = layer(vec![solid(2, 2, [255, 0, 0, 255], (0, 0), 100)], opts());
        let mut o = opts();
        o.alpha = 50;
        o.pos_x = 1;
        o.color = [255, 255, 255, 255];
        let blue = layer(vec![solid(2, 2, [0, 0, 255, 255], (0, 0), 100)], o);
        let scene = OverlayScene::new(vec![red, blue]);
        let out = scene.render(&RenderOptions::default()).unwrap();
        assert_eq!((out.width, out.height), (3, 2));
        assert_eq!(out.viewport, Rect::new(0, 0, 3, 2));
        assert_eq!(out.frames.len(), 1);
        let px = |x: usize| &out.frames[0].rgba[x * 4..x * 4 + 4];
        assert_eq!(px(0), [255, 0, 0, 255]);
        // 50% 파랑이 빨강 위. 원본처럼 틴트 알파 127.5 는 127 로 버린다.
        assert_eq!(px(1), [128, 0, 127, 255]);
        // 빈 곳 위의 반투명 파랑은 straight 로 되돌린다.
        assert_eq!(px(2), [0, 0, 255, 127]);
        assert_eq!(out.frames[0].delay_ms, 300);
    }

    #[test]
    fn color_tint_multiplies_texture() {
        let mut o = opts();
        o.color = [255, 128, 0, 255];
        let scene = OverlayScene::new(vec![layer(
            vec![solid(1, 1, [200, 200, 200, 255], (0, 0), 100)],
            o,
        )]);
        let out = scene.render(&RenderOptions::default()).unwrap();
        assert_eq!(out.frames[0].rgba, vec![200, 100, 0, 255]);
    }

    #[test]
    fn erase_and_keep_masks() {
        let base = layer(vec![solid(4, 1, [0, 255, 0, 255], (0, 0), 100)], opts());
        let mut o = opts();
        o.masking_type = MaskingType::Erase;
        let mask = layer(vec![solid(2, 1, [255; 4], (0, 0), 100)], o.clone());
        let scene = OverlayScene::new(vec![base.clone(), mask]);
        let out = scene.render(&RenderOptions::default()).unwrap();
        let rgba = &out.frames[0].rgba;
        assert_eq!(&rgba[0..8], &[0; 8]);
        assert_eq!(&rgba[8..16], &[0, 255, 0, 255, 0, 255, 0, 255]);

        o.masking_type = MaskingType::Keep;
        let keep = layer(vec![solid(2, 1, [255; 4], (0, 0), 100)], o.clone());
        let out = OverlayScene::new(vec![base.clone(), keep])
            .render(&RenderOptions::default())
            .unwrap();
        let rgba = &out.frames[0].rgba;
        assert_eq!(&rgba[0..8], &[0, 255, 0, 255, 0, 255, 0, 255]);
        assert_eq!(&rgba[8..16], &[0; 8]);

        // 바깥 마스크: Erase 가 층 바깥을 지운다.
        o.masking_type = MaskingType::Erase;
        o.mask_outside = true;
        o.alpha = 0;
        let outside = layer(vec![solid(2, 1, [255; 4], (-1, 0), 100)], o);
        let out = OverlayScene::new(vec![base, outside])
            .render(&RenderOptions {
                viewport: Some(Rect::new(0, 0, 4, 1)),
                ..RenderOptions::default()
            })
            .unwrap();
        let rgba = &out.frames[0].rgba;
        assert_eq!(&rgba[0..4], &[0; 4]);
        assert_eq!(&rgba[4..12], &[0, 255, 0, 255, 0, 255, 0, 255]);
        assert_eq!(&rgba[12..16], &[0; 4]);
    }

    #[test]
    fn background_and_scaled_target() {
        let scene = OverlayScene::new(vec![layer(
            vec![solid(1, 1, [255, 0, 0, 255], (0, 0), 100)],
            opts(),
        )]);
        let out = scene
            .render(&RenderOptions {
                background: [0, 0, 255, 255],
                viewport: Some(Rect::new(0, 0, 2, 1)),
                target_size: Some((4, 2)),
                ..RenderOptions::default()
            })
            .unwrap();
        assert_eq!((out.width, out.height), (4, 2));
        let row: Vec<_> = out.frames[0]
            .rgba
            .chunks(4)
            .take(4)
            .map(|p| p.to_vec())
            .collect();
        assert_eq!(row[0], vec![255, 0, 0, 255]);
        assert_eq!(row[1], vec![255, 0, 0, 255]);
        assert_eq!(row[2], vec![0, 0, 255, 255]);
    }

    #[test]
    fn identical_frames_merge_and_limits_hold() {
        let mut f = solid(1, 1, [255; 4], (0, 0), 100);
        f.a0 = 255;
        let scene = OverlayScene::new(vec![layer(vec![f.clone(), f], opts())]);
        let out = scene.render(&RenderOptions::default()).unwrap();
        assert_eq!(out.frames.len(), 1);
        assert_eq!(out.frames[0].delay_ms, 200);
        let err = scene
            .render(&RenderOptions {
                viewport: Some(Rect::new(0, 0, 5000, 1)),
                ..RenderOptions::default()
            })
            .unwrap_err();
        assert_eq!(
            err,
            OverlayError::CanvasTooLarge {
                width: 5000,
                height: 1
            }
        );
    }

    #[test]
    fn oversized_frames_without_pixels_are_not_textures() {
        let f = OverlayFrame::new(1 << 31, 1 << 31, Vec::new(), (0, 0), 100);
        assert!(!f.has_texture());
        let scene = OverlayScene::new(vec![layer(vec![f], opts())]);
        let out = scene
            .render(&RenderOptions {
                viewport: Some(Rect::new(0, 0, 1, 1)),
                ..RenderOptions::default()
            })
            .unwrap();
        assert_eq!(out.frames[0].rgba, vec![0; 4]);
    }

    #[test]
    fn extreme_origins_do_not_overflow() {
        let scene = OverlayScene::new(vec![
            layer(vec![solid(1, 1, [255; 4], (0, 0), 100)], opts()),
            layer(
                vec![solid(1, 1, [255; 4], (i32::MIN, i32::MIN), 100)],
                opts(),
            ),
        ]);
        let out = scene
            .render(&RenderOptions {
                viewport: Some(Rect::new(0, 0, 1, 1)),
                ..RenderOptions::default()
            })
            .unwrap();
        assert_eq!(out.frames[0].rgba, vec![255; 4]);
        assert_eq!(scene.layers[1].frames[0].rect().x, i32::MAX);
    }

    #[test]
    fn bounds_include_moving_layer_path() {
        let mut o = opts();
        o.png_delay = 100;
        o.speed_x = 100;
        o.go_x = 10; // 100 ms
        let scene = OverlayScene::new(vec![layer(vec![solid(2, 2, [255; 4], (0, 0), 100)], o)]);
        let tl = scene.gif_timeline(30, None, 100).unwrap();
        assert_eq!(tl, vec![30, 30, 40]);
        // 0, 30, 60 ms 시각의 자리(끝 100 ms 는 세지 않음).
        assert_eq!(scene.measure_bounds(&tl), Rect::new(0, 0, 8, 2));
    }
}
