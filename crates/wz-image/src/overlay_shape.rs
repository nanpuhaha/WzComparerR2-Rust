//! 범위(히트박스) 층의 도형 프레임: WzComparerR2 `FrameAnimationData.CreateRectData`·
//! `CreateCircleData`·`CreatePolygonData` 와 `PictureBoxEx.AddHitboxOverlay`·
//! `GetAutoAreaTimeline` 을 옮겼다.
//!
//! 원본은 GDI+ 로 그린다(원·다각형은 안티앨리어싱, 사각형 외곽선은 끔). 여기서는 픽셀마다
//! 4×4 표본으로 덮인 비율을 알파로 삼는다. 가장자리 값은 GDI+ 와 조금 다를 수 있다(ADR-0008).

use crate::overlay::{OutlineStyle, OverlayFrame, OverlayLayer, OverlayOptions, ShapeType};

/// 도형 한 변의 한도(px).
pub const MAX_SHAPE_SIDE: i64 = 4096;
const MAX_SHAPE_PIXELS: i64 = 16 * 1024 * 1024;

/// 펜 두께(원본 `thickness = 2`).
const THICKNESS: f64 = 2.0;
/// 점선 한 칸과 틈(px). 원본 `DashPattern = 5 / 펜 두께` 에 두께를 곱한 값.
const DASH: f64 = 5.0;
/// 픽셀 한 변의 표본 수.
const SAMPLES: usize = 4;

/// 도형 시간줄 한 칸(`FrameAnimationData.TimelineData`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapeStep {
    pub lt: (i32, i32),
    pub rb: (i32, i32),
    pub delay: i32,
}

/// 범위 층을 만들 수 없는 이유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HitboxError {
    /// 사각형의 오른쪽·아래가 왼쪽·위보다 크지 않다(원본 "입력한 범위가 올바르지 않습니다").
    InvalidRange,
    /// 원의 반지름이 0 이하.
    RadiusNotPositive,
    /// 다각형 꼭짓점이 3개 미만.
    TooFewVertices,
    /// 그릴 프레임이 하나도 없다.
    Empty,
    /// 도형이 너무 크다.
    TooLarge { width: i64, height: i64 },
}

impl std::fmt::Display for HitboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRange => write!(f, "the rectangle's right/bottom must exceed left/top"),
            Self::RadiusNotPositive => write!(f, "the circle radius must be positive"),
            Self::TooFewVertices => write!(f, "a polygon needs at least 3 vertices"),
            Self::Empty => write!(f, "the hitbox has no frames"),
            Self::TooLarge { width, height } => {
                write!(f, "hitbox shape {width}x{height} is too large")
            }
        }
    }
}

impl std::error::Error for HitboxError {}

fn check_size(width: i64, height: i64) -> Result<(), HitboxError> {
    if width > MAX_SHAPE_SIDE || height > MAX_SHAPE_SIDE || width * height > MAX_SHAPE_PIXELS {
        return Err(HitboxError::TooLarge { width, height });
    }
    Ok(())
}

/// 덮인 비율(0..=1)마다 `color` 의 알파를 곱해 프레임 텍스처를 만든다.
fn shape_texture(
    width: usize,
    height: usize,
    color: [u8; 4],
    mut coverage: impl FnMut(f64, f64) -> bool,
) -> Vec<u8> {
    let mut out = vec![0u8; width * height * 4];
    let step = 1.0 / SAMPLES as f64;
    for y in 0..height {
        for x in 0..width {
            let mut hit = 0u32;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = x as f64 + (sx as f64 + 0.5) * step;
                    let py = y as f64 + (sy as f64 + 0.5) * step;
                    if coverage(px, py) {
                        hit += 1;
                    }
                }
            }
            if hit == 0 {
                continue;
            }
            let total = (SAMPLES * SAMPLES) as u32;
            let a = (u32::from(color[3]) * hit + total / 2) / total;
            let at = (y * width + x) * 4;
            out[at..at + 3].copy_from_slice(&color[..3]);
            out[at + 3] = a as u8;
        }
    }
    out
}

fn dash_on(style: OutlineStyle, position: f64) -> bool {
    style == OutlineStyle::Solid || position.rem_euclid(DASH * 2.0) < DASH
}

/// `CreateRectData`: 채운 사각형, 또는 안쪽 2px 외곽선(안티앨리어싱 없음).
pub fn rect_frames(
    color: [u8; 4],
    timeline: &[ShapeStep],
    outline: bool,
    style: OutlineStyle,
) -> Result<Vec<OverlayFrame>, HitboxError> {
    let mut frames = Vec::new();
    for step in timeline {
        if step.delay <= 0 {
            continue;
        }
        let width = i64::from(step.rb.0) - i64::from(step.lt.0);
        let height = i64::from(step.rb.1) - i64::from(step.lt.1);
        let origin = (step.lt.0.saturating_neg(), step.lt.1.saturating_neg());
        if width <= 0 || height <= 0 {
            frames.push(OverlayFrame::empty(origin, step.delay));
            continue;
        }
        check_size(width, height)?;
        let (w, h) = (width as usize, height as usize);
        let rgba = if outline {
            rect_outline(w, h, color, style)
        } else {
            std::iter::repeat_n(color, w * h).flatten().collect()
        };
        frames.push(OverlayFrame::new(
            w as u32, h as u32, rgba, origin, step.delay,
        ));
    }
    Ok(frames)
}

/// GDI+ `DrawRectangle(pen 2, 1, 1, w-2, h-2)`(SmoothingMode.None): 가장자리 2px.
fn rect_outline(w: usize, h: usize, color: [u8; 4], style: OutlineStyle) -> Vec<u8> {
    let t = THICKNESS as usize;
    // 펜이 지나는 길(안쪽으로 1px)의 가로·세로 길이.
    let pw = w.saturating_sub(t) as f64;
    let ph = h.saturating_sub(t) as f64;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f64, y as f64);
            // 길의 시작(왼쪽 위)에서 시계 방향으로 잰 거리.
            let position = if y < t {
                (fx - 1.0).max(0.0)
            } else if x + t >= w {
                pw + (fy - 1.0).max(0.0)
            } else if y + t >= h {
                pw + ph + (pw - (fx - 1.0)).max(0.0)
            } else if x < t {
                2.0 * pw + ph + (ph - (fy - 1.0)).max(0.0)
            } else {
                continue;
            };
            if dash_on(style, position) {
                let at = (y * w + x) * 4;
                out[at..at + 4].copy_from_slice(&color);
            }
        }
    }
    out
}

/// `CreateCircleData`: `lt` 를 중심으로 하는 반지름 `radius` 원(채움 또는 2px 외곽선).
pub fn circle_frames(
    radius: i32,
    color: [u8; 4],
    timeline: &[ShapeStep],
    outline: bool,
    style: OutlineStyle,
) -> Result<Vec<OverlayFrame>, HitboxError> {
    let mut frames = Vec::new();
    for step in timeline {
        if step.delay <= 0 {
            continue;
        }
        let origin = (
            radius.saturating_sub(step.lt.0),
            radius.saturating_sub(step.lt.1),
        );
        if radius <= 0 {
            frames.push(OverlayFrame::empty(origin, step.delay));
            continue;
        }
        let side = i64::from(radius) * 2;
        check_size(side, side)?;
        let r = f64::from(radius);
        let size = side as usize;
        let rgba = if outline {
            // 안쪽 1px 에 지름 2r-2 원을 두께 2 로: 중심에서 r-2..r.
            let path_r = r - THICKNESS / 2.0;
            shape_texture(size, size, color, |x, y| {
                let (dx, dy) = (x - r, y - r);
                let d = (dx * dx + dy * dy).sqrt();
                if (d - path_r).abs() > THICKNESS / 2.0 {
                    return false;
                }
                // GDI+ 타원 길은 오른쪽 끝(0°)에서 시계 방향으로 간다.
                let angle = dy.atan2(dx).rem_euclid(std::f64::consts::TAU);
                dash_on(style, angle * path_r)
            })
        } else {
            shape_texture(size, size, color, |x, y| {
                let (dx, dy) = (x - r, y - r);
                dx * dx + dy * dy <= r * r
            })
        };
        frames.push(OverlayFrame::new(
            size as u32,
            size as u32,
            rgba,
            origin,
            step.delay,
        ));
    }
    Ok(frames)
}

/// `CreatePolygonData`: 꼭짓점을 감싼 사각형 크기의 다각형(채움은 even-odd, 외곽선은 두께 2).
pub fn polygon_frames(
    vertices: &[(i32, i32)],
    color: [u8; 4],
    timeline: &[ShapeStep],
    outline: bool,
    style: OutlineStyle,
) -> Result<Vec<OverlayFrame>, HitboxError> {
    if vertices.is_empty() {
        return Ok(Vec::new());
    }
    // 좌표 차이는 i32 를 넘을 수 있어 i64 로 잰다.
    let rx = vertices.iter().map(|v| i64::from(v.0)).min().unwrap_or(0);
    let ry = vertices.iter().map(|v| i64::from(v.1)).min().unwrap_or(0);
    let rw = vertices.iter().map(|v| i64::from(v.0)).max().unwrap_or(0) - rx;
    let rh = vertices.iter().map(|v| i64::from(v.1)).max().unwrap_or(0) - ry;
    if rw > 0 && rh > 0 {
        check_size(rw, rh)?;
    }
    let points: Vec<(f64, f64)> = vertices
        .iter()
        .map(|v| ((i64::from(v.0) - rx) as f64, (i64::from(v.1) - ry) as f64))
        .collect();
    let mut texture: Option<Vec<u8>> = None;
    let mut frames = Vec::new();
    for step in timeline {
        if step.delay <= 0 {
            continue;
        }
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let origin = (
            clamp(-i64::from(step.lt.0) - rx),
            clamp(-i64::from(step.lt.1) - ry),
        );
        if rw <= 0 || rh <= 0 {
            frames.push(OverlayFrame::empty(origin, step.delay));
            continue;
        }
        check_size(rw, rh)?;
        let (w, h) = (rw as usize, rh as usize);
        // 모든 칸이 같은 그림이다.
        let rgba = texture
            .get_or_insert_with(|| {
                if outline {
                    polygon_outline(&points, w, h, color, style)
                } else {
                    shape_texture(w, h, color, |x, y| inside_even_odd(&points, x, y))
                }
            })
            .clone();
        frames.push(OverlayFrame::new(
            w as u32, h as u32, rgba, origin, step.delay,
        ));
    }
    Ok(frames)
}

fn inside_even_odd(points: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut inside = false;
    let n = points.len();
    for i in 0..n {
        let (x1, y1) = points[i];
        let (x2, y2) = points[(i + 1) % n];
        if (y1 > y) != (y2 > y) {
            let cross = x1 + (y - y1) * (x2 - x1) / (y2 - y1);
            if x < cross {
                inside = !inside;
            }
        }
    }
    inside
}

/// `DrawPolygon(pen 2)`: 변에서 1px 안쪽·바깥(닫힌 길).
fn polygon_outline(
    points: &[(f64, f64)],
    w: usize,
    h: usize,
    color: [u8; 4],
    style: OutlineStyle,
) -> Vec<u8> {
    let n = points.len();
    let mut starts = Vec::with_capacity(n);
    let mut total = 0.0;
    for i in 0..n {
        starts.push(total);
        let (a, b) = (points[i], points[(i + 1) % n]);
        total += ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    }
    shape_texture(w, h, color, |x, y| {
        let mut best: Option<(f64, f64)> = None;
        for i in 0..n {
            let (a, b) = (points[i], points[(i + 1) % n]);
            let (vx, vy) = (b.0 - a.0, b.1 - a.1);
            let len2 = vx * vx + vy * vy;
            let t = if len2 > 0.0 {
                (((x - a.0) * vx + (y - a.1) * vy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (px, py) = (a.0 + vx * t, a.1 + vy * t);
            let d = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, starts[i] + t * len2.sqrt()));
            }
        }
        match best {
            Some((d, position)) if d <= THICKNESS / 2.0 => dash_on(style, position),
            _ => false,
        }
    })
}

/// `GetAutoAreaTimeline`: 프레임의 `lt`·`rb` 에 `offset` 을 더해 `duration` 까지 이어 붙인다.
pub fn auto_area_timeline(
    frames: &[OverlayFrame],
    offset: (i32, i32),
    duration: i64,
) -> Vec<ShapeStep> {
    let mut out = Vec::new();
    let mut time = 0i64;
    for f in frames {
        if time >= duration {
            break;
        }
        if f.delay <= 0 {
            continue;
        }
        let delay = i64::from(f.delay).min(duration - time);
        out.push(ShapeStep {
            lt: (
                f.lt.0.saturating_add(offset.0),
                f.lt.1.saturating_add(offset.1),
            ),
            rb: (
                f.rb.0.saturating_add(offset.0),
                f.rb.1.saturating_add(offset.1),
            ),
            delay: delay as i32,
        });
        time += delay;
    }
    out
}

/// `AddHitboxOverlay`: 범위 창의 값 `spec`(자동 범위·LT/RB·도형·반지름·꼭짓점·외곽선 모양)으로
/// 범위 층을 만든다. `auto_frames` 는 자동 범위가 읽을 애니메이션 프레임, `duration` 은
/// 원본의 `max(120, 장면 길이)`, `color`·`alpha` 는 설정의 범위 색(기본 Cyan)과 알파(기본 60).
pub fn hitbox_layer(
    spec: &OverlayOptions,
    auto_frames: Option<&[OverlayFrame]>,
    duration: i64,
    color: [u8; 4],
    alpha: i32,
) -> Result<OverlayLayer, HitboxError> {
    let duration = duration.clamp(0, i64::from(i32::MAX));
    let white = [255u8; 4];
    let timeline = match auto_frames {
        Some(frames) if spec.rect_auto_area => auto_area_timeline(frames, spec.rect_lt, duration),
        _ => vec![ShapeStep {
            lt: spec.rect_lt,
            rb: spec.rect_rb,
            delay: duration as i32,
        }],
    };
    let style = spec.outline_style;
    let (data, outline) = if spec.rect_auto_area || spec.shape_type == ShapeType::Rectangle {
        if !spec.rect_auto_area
            && (spec.rect_rb.0 <= spec.rect_lt.0 || spec.rect_rb.1 <= spec.rect_lt.1)
        {
            return Err(HitboxError::InvalidRange);
        }
        (
            rect_frames(white, &timeline, false, style)?,
            rect_frames(white, &timeline, true, style)?,
        )
    } else if spec.shape_type == ShapeType::Circle {
        if spec.rect_radius <= 0 {
            return Err(HitboxError::RadiusNotPositive);
        }
        (
            circle_frames(spec.rect_radius, white, &timeline, false, style)?,
            circle_frames(spec.rect_radius, white, &timeline, true, style)?,
        )
    } else {
        if spec.vertices.len() < 3 {
            return Err(HitboxError::TooFewVertices);
        }
        (
            polygon_frames(&spec.vertices, white, &timeline, false, style)?,
            polygon_frames(&spec.vertices, white, &timeline, true, style)?,
        )
    };
    if data.is_empty() {
        return Err(HitboxError::Empty);
    }
    let mut options = spec.clone();
    options.color = color;
    options.alpha = alpha;
    options.alpha_end = duration as i32;
    options.ani_end_time = duration as i32;
    options.ani_end_index = -1;
    options.ani_offset = 0;
    options.png_delay = data
        .iter()
        .map(|f| i64::from(f.delay))
        .sum::<i64>()
        .min(i64::from(i32::MAX)) as i32;
    Ok(OverlayLayer {
        name: "범위".to_string(),
        frames: data,
        outline,
        options,
        is_hitbox: true,
        visible: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::{OverlayScene, Rect, RenderOptions};

    const WHITE: [u8; 4] = [255; 4];

    fn step(lt: (i32, i32), rb: (i32, i32), delay: i32) -> ShapeStep {
        ShapeStep { lt, rb, delay }
    }

    fn alpha(frame: &OverlayFrame, x: usize, y: usize) -> u8 {
        frame.rgba[(y * frame.width as usize + x) * 4 + 3]
    }

    #[test]
    fn rect_fill_and_origin() {
        let frames = rect_frames(
            WHITE,
            &[step((-3, -2), (5, 4), 100), step((0, 0), (0, 5), 50)],
            false,
            OutlineStyle::Solid,
        )
        .unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(
            (frames[0].width, frames[0].height, frames[0].origin),
            (8, 6, (3, 2))
        );
        assert!(frames[0].rgba.iter().all(|&b| b == 255));
        // 크기 0 은 빈 프레임으로 시간만 차지한다.
        assert!(!frames[1].has_texture());
        assert_eq!(frames[1].delay, 50);
        // delay 0 칸은 건너뛴다.
        assert!(rect_frames(
            WHITE,
            &[step((0, 0), (2, 2), 0)],
            false,
            OutlineStyle::Solid
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn rect_outline_is_two_pixels_inside() {
        let f = &rect_frames(
            WHITE,
            &[step((0, 0), (6, 6), 10)],
            true,
            OutlineStyle::Solid,
        )
        .unwrap()[0];
        for y in 0..6 {
            for x in 0..6 {
                let border = !(2..4).contains(&x) || !(2..4).contains(&y);
                assert_eq!(alpha(f, x, y) == 255, border, "({x},{y})");
            }
        }
    }

    #[test]
    fn dashed_rect_outline_alternates_every_five_pixels() {
        let f = &rect_frames(
            WHITE,
            &[step((0, 0), (30, 6), 10)],
            true,
            OutlineStyle::Dashed,
        )
        .unwrap()[0];
        let top: Vec<bool> = (0..30).map(|x| alpha(f, x, 0) == 255).collect();
        // 길 위치 x-1: 0..5 켬, 5..10 끔, …
        assert!(top[1] && top[5] && !top[6] && !top[10] && top[11]);
    }

    #[test]
    fn circle_fill_and_ring() {
        let fill = &circle_frames(
            5,
            WHITE,
            &[step((10, 20), (0, 0), 100)],
            false,
            OutlineStyle::Solid,
        )
        .unwrap()[0];
        assert_eq!((fill.width, fill.origin), (10, (-5, -15)));
        assert_eq!(alpha(fill, 5, 5), 255);
        assert_eq!(alpha(fill, 0, 0), 0);
        assert!(alpha(fill, 1, 1) > 0 && alpha(fill, 1, 1) < 255);
        let ring = &circle_frames(
            5,
            WHITE,
            &[step((0, 0), (0, 0), 100)],
            true,
            OutlineStyle::Solid,
        )
        .unwrap()[0];
        assert_eq!(alpha(ring, 5, 5), 0);
        assert_eq!(alpha(ring, 9, 4), 255);
        assert!(circle_frames(
            0,
            WHITE,
            &[step((0, 0), (0, 0), 1)],
            false,
            OutlineStyle::Solid
        )
        .unwrap()[0]
            .rgba
            .is_empty());
    }

    #[test]
    fn polygon_fill_outline_and_origin() {
        let tri = [(0, 0), (10, 0), (0, 10)];
        let fill = &polygon_frames(
            &tri,
            WHITE,
            &[step((5, 5), (0, 0), 100)],
            false,
            OutlineStyle::Solid,
        )
        .unwrap()[0];
        assert_eq!((fill.width, fill.height, fill.origin), (10, 10, (-5, -5)));
        assert_eq!(alpha(fill, 1, 1), 255);
        assert_eq!(alpha(fill, 8, 8), 0);
        let edge = &polygon_frames(
            &tri,
            WHITE,
            &[step((0, 0), (0, 0), 100)],
            true,
            OutlineStyle::Solid,
        )
        .unwrap()[0];
        // 펜 바깥 절반은 텍스처 밖이라 잘리고, 안쪽 1px 은 다 덮인다.
        assert_eq!(alpha(edge, 5, 0), 255);
        assert_eq!(alpha(edge, 3, 3), 0);
        let shifted = &polygon_frames(
            &[(2, 3), (6, 3), (2, 7)],
            WHITE,
            &[step((1, 1), (0, 0), 1)],
            false,
            OutlineStyle::Solid,
        )
        .unwrap()[0];
        assert_eq!(shifted.origin, (-3, -4));
    }

    #[test]
    fn auto_area_clips_to_duration() {
        let mut a = OverlayFrame::empty((0, 0), 100);
        a.lt = (-5, -5);
        a.rb = (5, 5);
        let skipped = OverlayFrame::empty((0, 0), 0);
        let mut b = OverlayFrame::empty((0, 0), 100);
        b.lt = (0, 0);
        b.rb = (2, 2);
        let tl = auto_area_timeline(&[a, skipped, b], (1, 2), 150);
        assert_eq!(
            tl,
            vec![step((-4, -3), (6, 7), 100), step((1, 2), (3, 4), 50)]
        );
    }

    #[test]
    fn hitbox_layer_settings_and_errors() {
        let mut spec = OverlayOptions {
            rect_lt: (-2, -2),
            rect_rb: (2, 2),
            ..OverlayOptions::default()
        };
        let layer = hitbox_layer(&spec, None, 300, [0, 255, 255, 255], 60).unwrap();
        assert!(layer.is_hitbox);
        assert_eq!(layer.options.png_delay, 300);
        assert_eq!(
            (
                layer.options.alpha,
                layer.options.alpha_end,
                layer.options.ani_end_index
            ),
            (60, 300, -1)
        );
        assert_eq!(layer.outline.len(), 1);
        assert_eq!(layer.length(), 300);
        spec.rect_rb = (-2, 5);
        assert_eq!(
            hitbox_layer(&spec, None, 300, WHITE, 60).unwrap_err(),
            HitboxError::InvalidRange
        );
        spec.shape_type = ShapeType::Circle;
        assert_eq!(
            hitbox_layer(&spec, None, 300, WHITE, 60).unwrap_err(),
            HitboxError::RadiusNotPositive
        );
        spec.shape_type = ShapeType::Polygon;
        spec.vertices = vec![(0, 0), (1, 1)];
        assert_eq!(
            hitbox_layer(&spec, None, 300, WHITE, 60).unwrap_err(),
            HitboxError::TooFewVertices
        );
        spec.vertices = vec![(i32::MIN, 0), (i32::MAX, 0), (0, 1)];
        assert!(matches!(
            hitbox_layer(&spec, None, 300, WHITE, 60),
            Err(HitboxError::TooLarge { .. })
        ));
        spec.shape_type = ShapeType::Rectangle;
        spec.rect_lt = (0, 0);
        spec.rect_rb = (5000, 2);
        assert!(matches!(
            hitbox_layer(&spec, None, 300, WHITE, 60),
            Err(HitboxError::TooLarge { .. })
        ));
    }

    #[test]
    fn hitbox_renders_tinted_fill_with_outline() {
        let spec = OverlayOptions {
            rect_lt: (0, 0),
            rect_rb: (6, 6),
            ..OverlayOptions::default()
        };
        let layer = hitbox_layer(&spec, None, 200, [0, 255, 255, 255], 60).unwrap();
        let out = OverlayScene::new(vec![layer])
            .render(&RenderOptions::default())
            .unwrap();
        assert_eq!(out.viewport, Rect::new(0, 0, 6, 6));
        assert_eq!(out.frames.len(), 1);
        let px =
            |x: usize, y: usize| out.frames[0].rgba[(y * 6 + x) * 4..(y * 6 + x) * 4 + 4].to_vec();
        // 외곽선은 층 색(불투명), 안쪽은 60% 채움.
        assert_eq!(px(0, 0), vec![0, 255, 255, 255]);
        assert_eq!(px(3, 3), vec![0, 255, 255, 153]);
    }
}
