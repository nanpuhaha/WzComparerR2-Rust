//! `anim.overlay`: 여러 애니메이션·그림·범위 도형을 층으로 겹쳐 한 애니메이션으로(#134).
//!
//! 원본 `MainForm.buttonItemGif2_Click`(오버레이 층 추가)·`AddHitboxOverlay`(범위 층)·
//! `PictureBoxEx.SaveAsGif`(오버레이 내보내기)를 따른다. 층마다 가상 경로의 번호 프레임
//! (`0`, `1`, …, UOL 은 따라감) 또는 캔버스 한 장을 읽고, 층 설정(시작 시각·프레임 범위·위치·
//! 이동·회전·크기·알파·색·마스크)을 얹어 [`wz_image::overlay`] 로 그린다.
//!
//! 멀티프레임 층(`multi_frame`, 원본 `MultiFrameAnimator` 의 고른 애니메이션 하나)과 Spine 층
//! (`spine`, `spine` 기능 빌드에서만 그린다)도 받는다(#139).

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node};
use wz_image::overlay::{
    hitbox_layer, HitboxError, MaskingType, OutlineStyle, OverlayError, OverlayFrame, OverlayLayer,
    OverlayOptions, OverlayRender, OverlayScene, RenderOptions, ShapeType,
};

use super::balloon::follow_uol;
use super::canvas::CanvasPixels;
use super::spine::{locate, walk};
use crate::workspace::{self, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, ErrorCode, Needs, OpContext, OpMeta, Operation,
    Surfaces,
};

/// 원본 설정 `ImageHandlerConfig.OverlayRectColor` 기본값(Cyan).
pub const DEFAULT_HITBOX_COLOR: [u8; 4] = [0, 255, 255, 255];
/// 원본 설정 `OverlayRectAlpha` 기본값.
pub const DEFAULT_HITBOX_ALPHA: i32 = 60;
/// 원본 설정 `MinDelay` 기본값(ms).
pub const DEFAULT_FRAME_DELAY: u32 = 30;
/// APNG 프레임 지연 한도(ms, 16비트).
pub const APNG_MAX_DELAY_MS: i64 = u16::MAX as i64;
/// GIF 프레임 지연 한도(ms, 16비트 1/100초).
pub const GIF_MAX_DELAY_MS: i64 = u16::MAX as i64 * 10;
/// 한 장면의 층 수 한도.
pub const MAX_LAYERS: usize = 64;

/// 범위(히트박스) 층 설정(원본 "범위 설정" 창).
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HitboxInput {
    /// 층 `path` 애니메이션의 프레임별 `lt`·`rb` 를 따라간다(`lt` 는 더할 위치).
    #[serde(default)]
    pub auto_area: bool,
    /// 왼쪽 위(원은 중심, 다각형은 옮길 위치).
    #[serde(default)]
    pub lt: Option<[i32; 2]>,
    /// 오른쪽 아래(사각형).
    #[serde(default)]
    pub rb: Option<[i32; 2]>,
    /// `rect`(기본) | `circle` | `polygon`.
    #[serde(default)]
    pub shape: Option<String>,
    /// 원 반지름.
    #[serde(default)]
    pub radius: Option<i32>,
    /// 다각형 꼭짓점(3개 이상).
    #[serde(default)]
    pub vertices: Option<Vec<[i32; 2]>>,
    /// 범위 길이(ms). 없으면 원본처럼 `max(120, 앞 층들의 장면 길이)`.
    #[serde(default)]
    pub duration: Option<i64>,
}

/// Spine 층 설정.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpineLayerInput {
    /// 애니메이션 이름. 생략하면 첫 애니메이션.
    #[serde(default)]
    pub animation: Option<String>,
    /// 스킨 이름. 생략하면 원본처럼 첫 스킨.
    #[serde(default)]
    pub skin: Option<String>,
}

/// Spine 층을 굽는 프레임 수 한도(30ms 간격으로 약 18초).
pub(crate) const SPINE_LAYER_MAX_FRAMES: usize = 600;
/// Spine 층을 굽는 초당 프레임(원본 `MinDelay` 30ms 에 가깝게).
pub(crate) const SPINE_LAYER_FPS: u32 = 33;

/// 층 하나. `path` 나 `hitbox` 중 적어도 하나가 있어야 한다. 빈 값은 원본 기본값.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OverlayLayerInput {
    /// 애니메이션(번호 프레임)이나 캔버스의 가상 경로. 범위 층에서는 자동 범위의 출처.
    #[serde(default)]
    pub path: Option<String>,
    /// 있으면 범위 층.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hitbox: Option<HitboxInput>,
    /// 층 이름(없으면 노드 이름, 범위는 "범위").
    #[serde(default)]
    pub name: Option<String>,
    /// 거짓이면 그리지 않는다.
    #[serde(default)]
    pub visible: Option<bool>,
    /// 번호 대신 모든 자식을 프레임으로(원본 "모든 자식 프레임").
    #[serde(default)]
    pub scan_all: bool,
    /// `path` 의 `nw`…`se` 멀티프레임을 말풍선 반지로 합쳐 층으로(원본 "말풍선 반지 합치기",
    /// `chat_balloon.ring` 과 같다).
    #[serde(default)]
    pub chat_balloon: bool,
    /// `path` 가 멀티프레임 노드(번호 프레임마다 같은 이름의 캔버스들)면 고를 애니메이션 이름
    /// (원본 `MultiFrameAnimator.SelectedAnimationName`). 없는 이름이면 오류에 이름 목록이 나온다.
    #[serde(default)]
    pub multi_frame: Option<String>,
    /// `path` 의 Spine 스켈레톤을 층으로(원본 `SpineLoader.Detect`). `spine` 기능 빌드에서만 그린다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spine: Option<SpineLayerInput>,
    /// 장면에서 층이 시작하는 시각(ms).
    #[serde(default)]
    pub offset: Option<i32>,
    #[serde(default)]
    pub start_index: Option<i32>,
    /// 음수면 마지막 프레임까지.
    #[serde(default)]
    pub end_index: Option<i32>,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    /// 한 장짜리 층의 길이(ms).
    #[serde(default)]
    pub png_delay: Option<i32>,
    #[serde(default)]
    pub move_start: Option<i32>,
    /// 거짓이면 이동이 층 길이를 늘리지 않는다.
    #[serde(default)]
    pub full_move: Option<bool>,
    /// 초당 px(부호가 방향).
    #[serde(default)]
    pub speed_x: Option<i32>,
    #[serde(default)]
    pub speed_y: Option<i32>,
    /// 움직일 거리(px).
    #[serde(default)]
    pub go_x: Option<i32>,
    #[serde(default)]
    pub go_y: Option<i32>,
    #[serde(default)]
    pub flip_x: Option<bool>,
    #[serde(default)]
    pub flip_y: Option<bool>,
    /// 도, 시계 방향.
    #[serde(default)]
    pub angle: Option<i32>,
    #[serde(default)]
    pub rotation_start: Option<i32>,
    /// 초당 도.
    #[serde(default)]
    pub rotation_speed: Option<i32>,
    #[serde(default)]
    pub rotation_amount: Option<i32>,
    #[serde(default)]
    pub full_rotate: Option<bool>,
    /// 백분율.
    #[serde(default)]
    pub scale: Option<i32>,
    /// 있으면 `scale_start`..`scale_end` 동안 이 크기로 바뀐다.
    #[serde(default)]
    pub scale_to: Option<i32>,
    #[serde(default)]
    pub scale_start: Option<i32>,
    #[serde(default)]
    pub scale_end: Option<i32>,
    #[serde(default)]
    pub full_scale: Option<bool>,
    /// `none`(기본) | `erase` | `keep`.
    #[serde(default)]
    pub mask: Option<String>,
    /// 층 바깥을 마스크로.
    #[serde(default)]
    pub mask_outside: Option<bool>,
    /// 곱할 색 `#RRGGBB` 또는 `#RRGGBBAA`.
    #[serde(default)]
    pub color: Option<String>,
    /// 백분율.
    #[serde(default)]
    pub alpha: Option<i32>,
    /// 있으면 `alpha_start`..`alpha_end` 동안 이 알파로 바뀐다.
    #[serde(default)]
    pub alpha_to: Option<i32>,
    #[serde(default)]
    pub alpha_start: Option<i32>,
    #[serde(default)]
    pub alpha_end: Option<i32>,
    /// 범위 외곽선 `solid`(기본) | `dashed`.
    #[serde(default)]
    pub outline: Option<String>,
}

/// 장면 설정(CLI 의 JSON 파일과 같은 모양).
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OverlaySpec {
    /// 아래에서 위 순서의 층.
    pub layers: Vec<OverlayLayerInput>,
    /// 바뀌는 구간을 쪼갤 프레임 간격(ms, 기본 30).
    #[serde(default)]
    pub frame_delay: Option<u32>,
    /// 배경 `#RRGGBB`/`#RRGGBBAA`(없으면 투명).
    #[serde(default)]
    pub background: Option<String>,
}

/// 층 요약.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct OverlayLayerSummary {
    pub name: String,
    /// 정규화된 경로(범위 층은 없을 수 있다).
    pub path: Option<String>,
    pub hitbox: bool,
    /// 층 프레임 수.
    pub frames: usize,
    /// 장면에서 층이 그려지는 구간(ms).
    pub start_ms: i64,
    pub end_ms: i64,
}

/// 그린 장면.
#[derive(Debug, Clone)]
pub struct OverlayResult {
    pub layers: Vec<OverlayLayerSummary>,
    pub render: OverlayRender,
}

fn parse_color(text: &str) -> Result<[u8; 4], AppError> {
    let bad = || AppError::invalid_input(format!("색은 #RRGGBB 나 #RRGGBBAA 여야 한다: {text}"));
    let hex = text.strip_prefix('#').unwrap_or(text);
    if !(hex.len() == 6 || hex.len() == 8) || !hex.is_ascii() {
        return Err(bad());
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
    Ok([
        byte(0)?,
        byte(2)?,
        byte(4)?,
        if hex.len() == 8 { byte(6)? } else { 255 },
    ])
}

fn parse_mask(text: &str) -> Result<MaskingType, AppError> {
    match text {
        "none" => Ok(MaskingType::None),
        "erase" => Ok(MaskingType::Erase),
        "keep" => Ok(MaskingType::Keep),
        other => Err(AppError::invalid_input(format!(
            "알 수 없는 마스크다: {other} (none|erase|keep)"
        ))),
    }
}

fn parse_outline(text: &str) -> Result<OutlineStyle, AppError> {
    match text {
        "solid" => Ok(OutlineStyle::Solid),
        "dashed" => Ok(OutlineStyle::Dashed),
        other => Err(AppError::invalid_input(format!(
            "알 수 없는 외곽선이다: {other} (solid|dashed)"
        ))),
    }
}

fn parse_shape(text: &str) -> Result<ShapeType, AppError> {
    match text {
        "rect" | "rectangle" => Ok(ShapeType::Rectangle),
        "circle" => Ok(ShapeType::Circle),
        "polygon" => Ok(ShapeType::Polygon),
        other => Err(AppError::invalid_input(format!(
            "알 수 없는 도형이다: {other} (rect|circle|polygon)"
        ))),
    }
}

/// 입력에 적힌 값만 `o` 에 덮어쓴다(원본 층 설정 창에서 바꾼 값).
fn apply_overrides(o: &mut OverlayOptions, l: &OverlayLayerInput) -> Result<(), AppError> {
    macro_rules! set {
        ($($field:ident = $input:ident),* $(,)?) => {
            $(if let Some(v) = l.$input { o.$field = v; })*
        };
    }
    set!(
        ani_offset = offset,
        ani_start_index = start_index,
        ani_end_index = end_index,
        pos_x = x,
        pos_y = y,
        png_delay = png_delay,
        move_start_time = move_start,
        full_move = full_move,
        speed_x = speed_x,
        speed_y = speed_y,
        go_x = go_x,
        go_y = go_y,
        flip_x = flip_x,
        flip_y = flip_y,
        angle = angle,
        rotation_start_time = rotation_start,
        rotation_speed = rotation_speed,
        rotation_amount = rotation_amount,
        full_rotate = full_rotate,
        scale = scale,
        scale_start_time = scale_start,
        scale_end_time = scale_end,
        full_scale = full_scale,
        mask_outside = mask_outside,
        alpha = alpha,
        alpha_start = alpha_start,
        alpha_end = alpha_end,
    );
    if let Some(dst) = l.scale_to {
        o.scale_gradation = true;
        o.scale_dst = dst;
    }
    if let Some(dst) = l.alpha_to {
        o.alpha_gradation = true;
        o.alpha_dst = dst;
    }
    if let Some(mask) = &l.mask {
        o.masking_type = parse_mask(mask)?;
    }
    if let Some(color) = &l.color {
        o.color = parse_color(color)?;
    }
    if let Some(outline) = &l.outline {
        o.outline_style = parse_outline(outline)?;
    }
    Ok(())
}

fn value_i32(value: Option<&ImageValue>) -> Option<i32> {
    match value? {
        ImageValue::Short(v) => Some(i32::from(*v)),
        ImageValue::Int(v) => Some(*v),
        ImageValue::Uint(v) => i32::try_from(*v).ok(),
        ImageValue::Long(v) => i32::try_from(*v).ok(),
        ImageValue::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn value_vec(value: Option<&ImageValue>) -> (i32, i32) {
    match value {
        Some(ImageValue::Vector(v)) => (v.x, v.y),
        _ => (0, 0),
    }
}

/// 노드에서 읽은 층 원본.
struct Source {
    name: String,
    path: String,
    frames: Vec<OverlayFrame>,
    is_png: bool,
}

/// 원본 `FrameAnimationData.CreateFromNode`/`CreateFromPngNode`: 캔버스면 한 장, 아니면 `0`,
/// `1`, … 를 이어 읽다가(UOL 은 따라감) 없거나 캔버스가 아니면 멈춘다. `scan_all` 은 모든 자식.
fn load_source(
    engine: &Engine,
    ws: &Workspace,
    path: &str,
    scan_all: bool,
    multi_frame: Option<&str>,
    cx: &OpContext,
) -> Result<Source, AppError> {
    let located = locate(engine, ws, path, cx)?;
    let (target, target_path) = walk(&located.root, &located.inner)
        .ok_or_else(|| AppError::not_found(format!("노드를 찾지 못했다: {path}")))?;
    let pixels = CanvasPixels::with_root(
        engine,
        Arc::clone(&located.image.archive),
        &located.root,
        Some(ws.root()),
        cx,
    );
    let mut cancelled: Option<AppError> = None;
    let mut decode = |frame: &Node| -> Option<OverlayFrame> {
        let decoded = wz_image::collect_anim_frames_with(frame, &mut |node, png| match pixels
            .decode(node, png)
        {
            Ok(p) => Some(p),
            Err(err) => {
                if err.code == ErrorCode::Cancelled {
                    cancelled.get_or_insert(err);
                }
                None
            }
        })
        .into_iter()
        .next()?;
        let prop = |name: &str| wz_image::node_property(frame, name);
        let mut f = OverlayFrame::new(
            decoded.width,
            decoded.height,
            decoded.rgba,
            (decoded.origin.x, decoded.origin.y),
            decoded.delay_ms.min(i32::MAX as u32) as i32,
        );
        f.a0 = value_i32(prop("a0")).unwrap_or(255);
        f.a1 = value_i32(prop("a1")).unwrap_or(255);
        f.lt = value_vec(prop("lt"));
        f.rb = value_vec(prop("rb"));
        Some(f)
    };
    let is_png = matches!(target.value, Some(ImageValue::Png(_)));
    let mut frames = Vec::new();
    if let Some(wanted) = multi_frame {
        // 원본 `MultiFrameAnimationData.CreateFromNode`: 번호 프레임마다 같은 이름들의 캔버스,
        // 지연은 프레임 노드의 `delay`(절댓값, 없으면 120).
        let mut names: Option<Vec<String>> = None;
        for index in 0.. {
            let Some(child) = workspace::named_child(target, &index.to_string()) else {
                break;
            };
            let mut child_path = target_path.clone();
            child_path.push(index.to_string());
            let Some((frame_node, frame_path)) = follow_uol(&located.root, child, child_path)
            else {
                break;
            };
            let delay = value_i32(wz_image::node_property(frame_node, "delay"))
                .map_or(120, i32::saturating_abs);
            // 조각이 UOL 이어도 따라간다(원본 `Frame.CreateFromNode`). 이름은 원래 자식의 것.
            let canvases: Vec<(String, &Node)> = frame_node
                .object_children()
                .iter()
                .filter_map(|c| {
                    let mut part_path = frame_path.clone();
                    part_path.push(c.name.to_string());
                    let (canvas, _) = follow_uol(&located.root, c, part_path)?;
                    matches!(canvas.value, Some(ImageValue::Png(_)))
                        .then(|| (c.name.to_string(), canvas))
                })
                .collect();
            let mut here: Vec<String> = canvases.iter().map(|(n, _)| n.clone()).collect();
            here.sort();
            match &names {
                None => names = Some(here),
                Some(first) if *first != here => {
                    return Err(AppError::invalid_input(format!(
                        "멀티프레임이 아니다: 프레임 {index} 의 캔버스 이름이 0 번과 다르다 ({path})"
                    )));
                }
                Some(_) => {}
            }
            if let Some((_, canvas)) = canvases.iter().find(|(n, _)| n == wanted) {
                if let Some(mut f) = decode(canvas) {
                    f.delay = delay;
                    frames.push(f);
                }
            }
        }
        let names = names.unwrap_or_default();
        if names.is_empty() {
            return Err(AppError::invalid_input(format!(
                "멀티프레임 노드가 아니다(번호 프레임 안에 캔버스가 없다): {path}"
            )));
        }
        if !names.iter().any(|n| n == wanted) {
            return Err(AppError::invalid_input(format!(
                "멀티프레임 애니메이션 `{wanted}` 이 없다. 고를 수 있는 이름: {}",
                names.join(", ")
            )));
        }
    } else if is_png {
        frames.extend(decode(target));
    } else if scan_all {
        for child in target.object_children() {
            let mut child_path = target_path.clone();
            child_path.push(child.name.to_string());
            if let Some((node, _)) = follow_uol(&located.root, child, child_path) {
                if matches!(node.value, Some(ImageValue::Png(_))) {
                    frames.extend(decode(node));
                }
            }
        }
    } else {
        for index in 0.. {
            let Some(child) = workspace::named_child(target, &index.to_string()) else {
                break;
            };
            let mut child_path = target_path.clone();
            child_path.push(index.to_string());
            let Some((node, _)) = follow_uol(&located.root, child, child_path) else {
                break;
            };
            if !matches!(node.value, Some(ImageValue::Png(_))) {
                break;
            }
            match decode(node) {
                Some(f) => frames.push(f),
                None => break,
            }
        }
    }
    if let Some(err) = cancelled {
        return Err(err);
    }
    if frames.is_empty() {
        return Err(AppError::invalid_input(format!(
            "층으로 쓸 캔버스나 번호 프레임이 없다: {path}"
        )));
    }
    Ok(Source {
        name: target_path
            .last()
            .cloned()
            .unwrap_or_else(|| path.to_string()),
        path: located_path(path)?,
        frames,
        is_png,
    })
}

/// 원본 `ShowChatBalloonRingOverlay`: 합친 말풍선 반지를 "말풍선 반지" 층으로.
fn balloon_source(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
) -> Result<Source, AppError> {
    let frames = super::balloon::chat_balloon_ring(engine, root, path, cx)?
        .into_iter()
        .map(|f| {
            OverlayFrame::new(
                f.width,
                f.height,
                f.rgba,
                (f.origin.x, f.origin.y),
                f.delay_ms.min(i32::MAX as u32) as i32,
            )
        })
        .collect();
    Ok(Source {
        name: "말풍선 반지".to_string(),
        path: located_path(path)?,
        frames,
        is_png: false,
    })
}

/// 원본 `PictureBoxEx.AddOverlayLayer` 의 Spine 층. 런타임으로 30ms 쯤 간격의 프레임을 구워
/// 보통 층처럼 쓴다(원본은 Spine 을 매 시각 다시 그리지만 같은 시각에 같은 그림이다).
fn spine_source(
    engine: &Engine,
    root: &Path,
    path: &str,
    spine: &SpineLayerInput,
    cx: &OpContext,
) -> Result<Source, AppError> {
    let skin = match &spine.skin {
        Some(skin) => Some(skin.clone()),
        None => super::spine::spine_info(engine, root, path, cx)?
            .skins
            .into_iter()
            .next(),
    };
    let input = super::spine::SpineRenderInput {
        root: root.display().to_string(),
        path: path.to_string(),
        animation: spine.animation.clone(),
        skin,
        fps: Some(SPINE_LAYER_FPS),
        max_frames: Some(SPINE_LAYER_MAX_FRAMES),
    };
    let rendered = super::spine::render_spine(engine, root, &input, cx)?;
    let delay = rendered.delay_ms.min(i32::MAX as u32) as i32;
    let origin = (rendered.origin[0], rendered.origin[1]);
    let frames = rendered
        .frames
        .into_iter()
        .map(|rgba| OverlayFrame::new(rendered.width, rendered.height, rgba, origin, delay))
        .collect::<Vec<_>>();
    if frames.is_empty() {
        return Err(AppError::invalid_input(format!(
            "Spine 층에 그릴 프레임이 없다: {path}"
        )));
    }
    Ok(Source {
        name: rendered.animation.unwrap_or_else(|| "spine".to_string()),
        path: located_path(path)?,
        frames,
        is_png: false,
    })
}

fn located_path(path: &str) -> Result<String, AppError> {
    Ok(workspace::split_path(path)?.join("/"))
}

fn hitbox_error(index: usize, err: HitboxError) -> AppError {
    AppError::invalid_input(format!(
        "층 {index}: {}",
        match err {
            HitboxError::InvalidRange =>
                "입력한 범위가 올바르지 않습니다(rb 가 lt 보다 커야 한다)".to_string(),
            HitboxError::RadiusNotPositive => "반지름은 0보다 커야 합니다".to_string(),
            HitboxError::TooFewVertices => "정점이 최소 3개 필요합니다".to_string(),
            HitboxError::Empty => "범위 프레임이 없다".to_string(),
            other @ HitboxError::TooLarge { .. } => other.to_string(),
        }
    ))
}

/// 층들을 읽어 장면을 만든다.
///
/// # Errors
///
/// 경로·설정이 잘못됐거나, 노드를 읽지 못하거나, 취소되면 [`AppError`].
pub fn build_scene(
    engine: &Engine,
    root: &Path,
    spec: &OverlaySpec,
    cx: &OpContext,
) -> Result<(OverlayScene, Vec<OverlayLayerSummary>), AppError> {
    let layers: Vec<(&Path, &OverlayLayerInput)> = spec.layers.iter().map(|l| (root, l)).collect();
    build_scene_rooted(engine, &layers, cx)
}

/// [`build_scene`] 에서 층마다 데이터 루트(폴더나 WZ 파일)가 다를 때. GUI 는 열린 파일마다
/// 그 파일을 루트로 쓴다.
///
/// # Errors
///
/// [`build_scene`] 와 같다.
pub fn build_scene_rooted(
    engine: &Engine,
    layers: &[(&Path, &OverlayLayerInput)],
    cx: &OpContext,
) -> Result<(OverlayScene, Vec<OverlayLayerSummary>), AppError> {
    let items: Vec<SceneItem<'_>> = layers
        .iter()
        .map(|&(root, input)| SceneItem::Input(root, input))
        .collect();
    build_scene_items(engine, &items, cx)
}

/// 장면의 층 하나: 노드에서 읽을 설정, 또는 이미 구운 층(GUI 의 "아래 층과 합치기" 결과)과
/// 그 위에 덮을 설정.
#[derive(Debug, Clone, Copy)]
pub enum SceneItem<'a> {
    Input(&'a Path, &'a OverlayLayerInput),
    Baked(&'a OverlayLayer, &'a OverlayLayerInput),
}

/// [`build_scene_rooted`] 에 구운 층도 받는다.
///
/// # Errors
///
/// [`build_scene`] 와 같다.
pub fn build_scene_items(
    engine: &Engine,
    layers: &[SceneItem<'_>],
    cx: &OpContext,
) -> Result<(OverlayScene, Vec<OverlayLayerSummary>), AppError> {
    if layers.is_empty() {
        return Err(AppError::invalid_input("층이 하나도 없다"));
    }
    if layers.len() > MAX_LAYERS {
        return Err(AppError::invalid_input(format!(
            "층은 {MAX_LAYERS}개까지다: {}",
            layers.len()
        )));
    }
    let mut workspaces: Vec<(&Path, Workspace)> = Vec::new();
    let mut scene = OverlayScene::default();
    let mut paths = Vec::new();
    for (index, item) in layers.iter().enumerate() {
        cx.check_cancelled()?;
        let (root, input) = match *item {
            SceneItem::Input(root, input) => (root, input),
            SceneItem::Baked(baked, input) => {
                let mut layer = baked.clone();
                apply_overrides(&mut layer.options, input)?;
                if let Some(name) = &input.name {
                    layer.name.clone_from(name);
                }
                if let Some(visible) = input.visible {
                    layer.visible = visible;
                }
                paths.push(None);
                scene.layers.push(layer);
                continue;
            }
        };
        let kinds = [
            input.chat_balloon,
            input.scan_all,
            input.multi_frame.is_some(),
            input.spine.is_some(),
        ];
        if kinds.iter().filter(|k| **k).count() > 1 {
            return Err(AppError::invalid_input(format!(
                "층 {index}: chat_balloon·scan_all·multi_frame·spine 은 하나만 쓸 수 있다"
            )));
        }
        if input.hitbox.is_some() && input.spine.is_some() {
            return Err(AppError::invalid_input(format!(
                "층 {index}: Spine 층은 범위 층이 될 수 없다"
            )));
        }
        let source = match &input.path {
            Some(path) if input.chat_balloon => {
                if input.hitbox.is_some() {
                    return Err(AppError::invalid_input(format!(
                        "층 {index}: 말풍선 반지 층은 범위 층이 될 수 없다"
                    )));
                }
                Some(balloon_source(engine, root, path, cx)?)
            }
            Some(path) => {
                let at = match workspaces.iter().position(|(r, _)| *r == root) {
                    Some(at) => at,
                    None => {
                        workspaces.push((root, Workspace::open(root)?));
                        workspaces.len() - 1
                    }
                };
                if let Some(spine) = &input.spine {
                    Some(spine_source(engine, root, path, spine, cx)?)
                } else {
                    Some(load_source(
                        engine,
                        &workspaces[at].1,
                        path,
                        input.scan_all,
                        input.multi_frame.as_deref(),
                        cx,
                    )?)
                }
            }
            None => None,
        };
        let mut layer = match (&input.hitbox, source) {
            (Some(hitbox), source) => {
                let mut spec_options = OverlayOptions {
                    rect_auto_area: hitbox.auto_area,
                    rect_lt: hitbox.lt.map_or((0, 0), |p| (p[0], p[1])),
                    rect_rb: hitbox.rb.map_or((0, 0), |p| (p[0], p[1])),
                    rect_radius: hitbox.radius.unwrap_or(0),
                    vertices: hitbox
                        .vertices
                        .iter()
                        .flatten()
                        .map(|p| (p[0], p[1]))
                        .collect(),
                    ..OverlayOptions::default()
                };
                if let Some(shape) = &hitbox.shape {
                    spec_options.shape_type = parse_shape(shape)?;
                }
                if let Some(outline) = &input.outline {
                    spec_options.outline_style = parse_outline(outline)?;
                }
                if hitbox.auto_area && source.is_none() {
                    return Err(AppError::invalid_input(format!(
                        "층 {index}: 자동 범위에는 path 가 필요하다"
                    )));
                }
                let duration = hitbox
                    .duration
                    .unwrap_or_else(|| scene.max_length().max(120));
                let mut layer = hitbox_layer(
                    &spec_options,
                    source.as_ref().map(|s| s.frames.as_slice()),
                    duration,
                    DEFAULT_HITBOX_COLOR,
                    DEFAULT_HITBOX_ALPHA,
                )
                .map_err(|err| hitbox_error(index, err))?;
                paths.push(source.map(|s| s.path));
                apply_overrides(&mut layer.options, input)?;
                layer
            }
            (None, Some(source)) => {
                let length = source
                    .frames
                    .iter()
                    .map(|f| i64::from(f.delay))
                    .sum::<i64>()
                    .min(i64::from(i32::MAX)) as i32;
                let mut options = OverlayOptions::for_source(length, source.is_png);
                apply_overrides(&mut options, input)?;
                paths.push(Some(source.path));
                OverlayLayer::new(source.name, source.frames, options)
            }
            (None, None) => {
                return Err(AppError::invalid_input(format!(
                    "층 {index}: path 나 hitbox 가 있어야 한다"
                )))
            }
        };
        if let Some(name) = &input.name {
            layer.name.clone_from(name);
        }
        if let Some(visible) = input.visible {
            layer.visible = visible;
        }
        scene.layers.push(layer);
    }
    let summaries = scene
        .layers
        .iter()
        .zip(scene.item_times())
        .zip(paths)
        .map(|((layer, (start, end)), path)| OverlayLayerSummary {
            name: layer.name.clone(),
            path,
            hitbox: layer.is_hitbox,
            frames: layer.frames.len(),
            start_ms: start,
            end_ms: end,
        })
        .collect();
    Ok((scene, summaries))
}

/// 장면을 읽어 그린다(`anim.overlay`·`wz overlay` 가 함께 쓴다). `max_delay` 는 인코더가 담을
/// 수 있는 프레임 지연(ms)이다([`APNG_MAX_DELAY_MS`]·[`GIF_MAX_DELAY_MS`]): 더 긴 구간은 같은 그림을
/// 여러 프레임으로 나눈다.
///
/// # Errors
///
/// [`build_scene`] 의 오류, 그리고 시간줄·캔버스가 한도를 넘으면 [`AppError`].
pub fn render_overlay(
    engine: &Engine,
    root: &Path,
    spec: &OverlaySpec,
    max_delay: Option<i64>,
    cx: &OpContext,
) -> Result<OverlayResult, AppError> {
    let layers: Vec<(&Path, &OverlayLayerInput)> = spec.layers.iter().map(|l| (root, l)).collect();
    render_overlay_rooted(
        engine,
        &layers,
        spec.frame_delay,
        spec.background.as_deref(),
        max_delay,
        cx,
    )
}

/// [`render_overlay`] 에서 층마다 데이터 루트가 다를 때([`build_scene_rooted`]).
///
/// # Errors
///
/// [`render_overlay`] 와 같다.
pub fn render_overlay_rooted(
    engine: &Engine,
    layers: &[(&Path, &OverlayLayerInput)],
    frame_delay: Option<u32>,
    background: Option<&str>,
    max_delay: Option<i64>,
    cx: &OpContext,
) -> Result<OverlayResult, AppError> {
    let items: Vec<SceneItem<'_>> = layers
        .iter()
        .map(|&(root, input)| SceneItem::Input(root, input))
        .collect();
    render_overlay_items(engine, &items, frame_delay, background, max_delay, cx)
}

/// 원본 `MergeOverlayDown`: `index` 층과 바로 아래 층을 30ms 시간줄로 구워 층 하나로.
/// 두 층 모두 마스크가 없어야 한다. 돌려준 층은 [`SceneItem::Baked`] 로 다시 쓴다.
///
/// # Errors
///
/// 층을 읽지 못하거나, 합칠 수 없는 층이거나, 그리기가 한도를 넘으면 [`AppError`].
pub fn merge_overlay_down(
    engine: &Engine,
    layers: &[SceneItem<'_>],
    index: usize,
    cx: &OpContext,
) -> Result<OverlayLayer, AppError> {
    if index == 0 || index >= layers.len() {
        return Err(AppError::invalid_input(format!(
            "층 {index} 아래에 합칠 층이 없다"
        )));
    }
    // 위 층까지 전부 만든다: 길이를 안 준 범위 층은 그 앞 장면의 길이를 쓰기 때문이다.
    let (mut scene, _) = build_scene_items(engine, &layers[..=index], cx)?;
    cx.check_cancelled()?;
    scene
        .merge_down(index, &RenderOptions::default())
        .map_err(|err| match err {
            OverlayError::CannotMerge { .. } => {
                AppError::invalid_input("마스크 층은 합칠 수 없다(원본도 막는다)")
            }
            other => AppError::invalid_input(other.to_string()),
        })?;
    Ok(scene.layers.remove(index - 1))
}

/// [`render_overlay_rooted`] 에 구운 층도 받는다.
///
/// # Errors
///
/// [`render_overlay`] 와 같다.
pub fn render_overlay_items(
    engine: &Engine,
    layers: &[SceneItem<'_>],
    frame_delay: Option<u32>,
    background: Option<&str>,
    max_delay: Option<i64>,
    cx: &OpContext,
) -> Result<OverlayResult, AppError> {
    let background = background.map(parse_color).transpose()?.unwrap_or([0; 4]);
    let (scene, layers) = build_scene_items(engine, layers, cx)?;
    let options = RenderOptions {
        preferred_delay: i64::from(frame_delay.unwrap_or(DEFAULT_FRAME_DELAY).max(1)),
        max_delay,
        background,
        ..RenderOptions::default()
    };
    cx.check_cancelled()?;
    let render = scene.render(&options).map_err(|err| {
        AppError::invalid_input(match err {
            OverlayError::TimelineTooLong { limit } => format!(
                "장면이 {limit}프레임을 넘는다: 이동·회전 거리를 줄이거나 frame_delay 를 늘려라"
            ),
            other => other.to_string(),
        })
    })?;
    Ok(OverlayResult { layers, render })
}

/// 그린 프레임을 APNG(`gif` 가 거짓) 또는 GIF 로. 무한 반복.
///
/// # Errors
///
/// 인코더가 실패하면 그 문장.
pub fn encode_overlay(render: &OverlayRender, gif: bool) -> Result<Vec<u8>, String> {
    let frames: Vec<wz_image::AnimFrame<'_>> = render
        .frames
        .iter()
        .map(|f| wz_image::AnimFrame {
            width: render.width,
            height: render.height,
            rgba: &f.rgba,
            delay_ms: f.delay_ms,
        })
        .collect();
    if gif {
        wz_image::encode_gif_rgba8(render.width, render.height, &frames, 0)
    } else {
        wz_image::encode_apng_rgba8(render.width, render.height, &frames, 0)
    }
}

/// `anim.overlay` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnimOverlayInput {
    /// 데이터 루트 폴더나 WZ 파일.
    pub root: String,
    /// 아래에서 위 순서의 층.
    pub layers: Vec<OverlayLayerInput>,
    /// 바뀌는 구간을 쪼갤 프레임 간격(ms, 기본 30).
    #[serde(default)]
    pub frame_delay: Option<u32>,
    /// 배경 `#RRGGBB`/`#RRGGBBAA`(없으면 투명).
    #[serde(default)]
    pub background: Option<String>,
    /// `apng`(기본) 또는 `gif`.
    #[serde(default)]
    pub format: Option<String>,
}

/// `anim.overlay` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct AnimOverlayOutput {
    pub layers: Vec<OverlayLayerSummary>,
    /// 캔버스 크기.
    pub width: u32,
    pub height: u32,
    /// 장면 좌표에서 캔버스 왼쪽 위.
    pub left: i32,
    pub top: i32,
    /// 장면 길이(ms).
    pub length_ms: u64,
    /// 같은 그림을 합친 뒤 프레임 수.
    pub frames: usize,
    pub delays_ms: Vec<u32>,
    /// 겹친 애니메이션(APNG 또는 GIF).
    pub animation: Artifact,
}

/// `anim.overlay`: 층을 겹친 애니메이션.
#[derive(Debug)]
pub struct AnimOverlay;

impl Operation for AnimOverlay {
    const NAME: &'static str = "anim.overlay";
    type Input = AnimOverlayInput;
    type Output = AnimOverlayOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "애니메이션·그림·범위 도형을 층으로 겹친 애니메이션(시작 시각·이동·회전·크기·알파·마스크, APNG·GIF)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: AnimOverlayInput,
        cx: &OpContext,
    ) -> Result<AnimOverlayOutput, AppError> {
        let gif = match input.format.as_deref() {
            None | Some("apng") => false,
            Some("gif") => true,
            Some(other) => {
                return Err(AppError::invalid_input(format!(
                    "알 수 없는 형식이다: {other} (apng|gif)"
                )))
            }
        };
        let spec = OverlaySpec {
            layers: input.layers,
            frame_delay: input.frame_delay,
            background: input.background,
        };
        let max_delay = if gif {
            GIF_MAX_DELAY_MS
        } else {
            APNG_MAX_DELAY_MS
        };
        let result = render_overlay(engine, Path::new(&input.root), &spec, Some(max_delay), cx)?;
        let bytes = encode_overlay(&result.render, gif).map_err(AppError::internal)?;
        let animation = if gif {
            cx.artifacts().store(&bytes, "image/gif", "gif")?
        } else {
            cx.artifacts().store(&bytes, "image/apng", "png")?
        };
        let render = &result.render;
        Ok(AnimOverlayOutput {
            width: render.width,
            height: render.height,
            left: render.viewport.x,
            top: render.viewport.y,
            length_ms: render.frames.iter().map(|f| u64::from(f.delay_ms)).sum(),
            frames: render.frames.len(),
            delays_ms: render.frames.iter().map(|f| f.delay_ms).collect(),
            layers: result.layers,
            animation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_parse() {
        assert_eq!(parse_color("#ff8000").unwrap(), [255, 128, 0, 255]);
        assert_eq!(parse_color("00FF0080").unwrap(), [0, 255, 0, 128]);
        assert!(parse_color("#12345").is_err());
        assert!(parse_color("#zz0000").is_err());
        assert!(parse_color("#ééé").is_err());
    }

    #[test]
    fn overrides_only_touch_given_fields() {
        let mut o = OverlayOptions::for_source(300, false);
        let input = OverlayLayerInput {
            x: Some(5),
            scale_to: Some(50),
            alpha_to: Some(0),
            mask: Some("keep".into()),
            color: Some("#ff0000".into()),
            ..OverlayLayerInput::default()
        };
        apply_overrides(&mut o, &input).unwrap();
        assert_eq!(o.pos_x, 5);
        assert!(o.scale_gradation && o.alpha_gradation);
        assert_eq!((o.scale_dst, o.alpha_dst, o.alpha), (50, 0, 100));
        assert_eq!(o.masking_type, MaskingType::Keep);
        assert_eq!(o.color, [255, 0, 0, 255]);
        assert_eq!(o.png_delay, 300);
        let bad = OverlayLayerInput {
            mask: Some("blur".into()),
            ..OverlayLayerInput::default()
        };
        assert!(apply_overrides(&mut o, &bad).is_err());
    }
}
