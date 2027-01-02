//! `canvas.export_png` — 캔버스 노드를 PNG 로.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node, PngRef};
use wz_core::WzArchive;
use wz_image::ExportFrame;

use crate::workspace::{self, ImageRef, Located, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, ErrorCode, Needs, OpContext, OpMeta, Operation,
    Surfaces,
};

/// `canvas.export_png` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportPngInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 캔버스 노드의 가상 경로(`Item/Consume/0200.img/02000000/info/icon`). 캔버스가 아닌 노드면
    /// 그 아래 처음 나오는 캔버스를 쓴다(`wz export-png` 와 같다).
    pub path: String,
}

/// `canvas.export_png` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ExportPngOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 너비(픽셀).
    pub width: u32,
    /// 높이(픽셀).
    pub height: u32,
    /// PNG. 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    pub png: Artifact,
}

/// `canvas.export_png`: 캔버스를 RGBA PNG 로 풀어 산출물로 돌려준다.
#[derive(Debug)]
pub struct CanvasExportPng;

impl Operation for CanvasExportPng {
    const NAME: &'static str = "canvas.export_png";
    type Input = ExportPngInput;
    type Output = ExportPngOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "가상 경로의 캔버스를 PNG 로(작으면 Base64, 크면 산출물 파일)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ExportPngInput,
        cx: &OpContext,
    ) -> Result<ExportPngOutput, AppError> {
        let image = export_png(engine, input.root.as_ref(), &input.path, cx)?;
        let png = cx.artifacts().store(&image.bytes, "image/png", "png")?;
        Ok(ExportPngOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            width: image.width,
            height: image.height,
            png,
        })
    }
}

/// [`export_png`] 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PngImage {
    /// 너비(픽셀).
    pub width: u32,
    /// 높이(픽셀).
    pub height: u32,
    /// PNG 파일 바이트.
    pub bytes: Vec<u8>,
}

/// `canvas.export_png` 와 `wz export-png` 가 함께 쓰는 변환. `root`(데이터 루트나 WZ 파일)의
/// 가상 경로 `path` 에 있는 캔버스(캔버스가 아니면 그 아래 첫 캔버스)를 RGBA PNG 로 만든다.
///
/// 캔버스가 `source`·`_inlink`·`_outlink` 로 다른 캔버스를 가리키면 그 픽셀을 쓴다
/// ([`CanvasPixels`]). KMST 이후 데이터의 1x1 자리표시 대신 실제 그림이 나온다.
///
/// # Errors
///
/// 경로가 없거나 캔버스가 없으면, 디코딩에 실패하면, 또는 취소되면 [`AppError`].
pub fn export_png(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
) -> Result<PngImage, AppError> {
    let ws = Workspace::open(root)?;
    let at = ws.resolve(engine, path, cx)?;
    let no_canvas = || AppError::invalid_input(format!("캔버스가 없는 노드다: {path}"));
    let (width, height, rgba) = match &at {
        Located::Dir(_) => {
            return Err(AppError::invalid_input(format!(
                "디렉터리에는 캔버스가 없다: {path}"
            )))
        }
        Located::Image(image) => {
            let image_root = workspace::parse(image)?;
            let (canvas, png) = first_canvas(&image_root).ok_or_else(no_canvas)?;
            let pixels = CanvasPixels::with_root(
                engine,
                Arc::clone(&image.archive),
                &image_root,
                Some(ws.root()),
                cx,
            );
            pixels.decode(canvas, png)?
        }
        Located::Node { image, node } => {
            let (canvas, png) = first_canvas(node).ok_or_else(no_canvas)?;
            CanvasPixels::for_image(engine, image, Some(ws.root()), cx).decode(canvas, png)?
        }
        // 원본 `UnityCanvas`: 지역판 우선순위대로(열쇠 밖 그림은 첫 페이지). WZJS 이미지나 묶음
        // 마디는 WZ 와 같이 깊이 우선 첫 캔버스.
        Located::Unity(at) => {
            let target = super::unity_ws::canvas_path(at)?.ok_or_else(no_canvas)?;
            let image = super::unity_rgba(&at.source, &target, None)?.ok_or_else(no_canvas)?;
            // 캐시가 든 `Arc` 의 버퍼를 그대로 빌려 인코딩한다(복사하지 않는다).
            cx.check_cancelled()?;
            return Ok(PngImage {
                width: image.width,
                height: image.height,
                bytes: wz_image::encode_png_rgba8(image.width, image.height, &image.rgba),
            });
        }
    };
    cx.check_cancelled()?;
    Ok(PngImage {
        width,
        height,
        bytes: wz_image::encode_png_rgba8(width, height, &rgba),
    })
}

/// [`export_png`] 를 이미 파싱한 노드에 쓴다(GUI 처럼 아카이브와 이미지를 들고 있을 때).
/// `target`(`image_root` 또는 그 안의 노드)의 첫 캔버스를 링크를 따라 풀어 PNG 로 만든다.
///
/// # Errors
///
/// 캔버스가 없거나 디코딩에 실패하면, 또는 취소되면 [`AppError`].
pub fn export_png_in(
    engine: &Engine,
    archive: Arc<WzArchive>,
    image_root: &Node,
    target: &Node,
    start: Option<&Path>,
    cx: &OpContext,
) -> Result<PngImage, AppError> {
    let (canvas, png) = first_canvas(target)
        .ok_or_else(|| AppError::invalid_input(format!("캔버스가 없는 노드다: {}", target.name)))?;
    let (width, height, rgba) =
        CanvasPixels::with_root(engine, archive, image_root, start, cx).decode(canvas, png)?;
    Ok(PngImage {
        width,
        height,
        bytes: wz_image::encode_png_rgba8(width, height, &rgba),
    })
}

/// `wz export-anim` 이 쓰는 프레임 모음. `root` 의 가상 경로 `path` 아래 번호 프레임(없으면 그
/// 노드의 첫 캔버스)을 [`wz_image::collect_anim_frames_with`] 로 푼다. 픽셀은 캔버스 링크를
/// 따라가고([`CanvasPixels`]), origin·delay 는 원래 프레임에서 읽는다.
///
/// # Errors
///
/// 경로가 없거나 디렉터리면, 또는 취소되면 [`AppError`]. 디코딩하지 못한 프레임은 건너뛴다.
pub fn anim_frames(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
) -> Result<Vec<ExportFrame>, AppError> {
    frames_within(engine, root, path, None, cx).map(|(frames, _)| frames)
}

/// [`anim_frames`] 이되 픽셀 합이 `max_pixels` 에 닿으면 뒤 프레임은 풀지 않는다. 뺀 것이 있는지도
/// 돌려준다.
fn frames_within(
    engine: &Engine,
    root: &Path,
    path: &str,
    max_pixels: Option<u64>,
    cx: &OpContext,
) -> Result<(Vec<ExportFrame>, bool), AppError> {
    let ws = Workspace::open(root)?;
    ws.require_wz("애니메이션 내보내기")?;
    match ws.resolve(engine, path, cx)? {
        Located::Dir(_) => Err(AppError::invalid_input(format!(
            "디렉터리에는 애니메이션이 없다: {path}"
        ))),
        Located::Image(image) => {
            let image_root = workspace::parse(&image)?;
            let pixels = CanvasPixels::with_root(
                engine,
                Arc::clone(&image.archive),
                &image_root,
                Some(ws.root()),
                cx,
            );
            collect_frames(&image_root, &pixels, max_pixels)
        }
        Located::Node { image, node } => collect_frames(
            &node,
            &CanvasPixels::for_image(engine, &image, Some(ws.root()), cx),
            max_pixels,
        ),
        Located::Unity(_) => Err(super::unity_ws::unsupported("애니메이션 내보내기", path)),
    }
}

/// `canvas.export_anim` 의 잘라내기(원본 `FrmGifClipOptions`). 비운 값은 애니메이션 전체다.
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnimClipInput {
    /// 시작 시각(ms).
    #[serde(default)]
    pub start_ms: Option<u32>,
    /// 끝 시각(ms, 포함하지 않는다).
    #[serde(default)]
    pub stop_ms: Option<u32>,
    /// 잘라낼 사각형 `[왼쪽, 위, 오른쪽, 아래]`(원점 기준). 없으면 모든 프레임을 덮는 사각형.
    #[serde(default)]
    pub rect: Option<[i32; 4]>,
    /// 출력 크기 `[너비, 높이]`. 사각형과 다르면 늘리거나 줄인다.
    #[serde(default)]
    pub size: Option<[u32; 2]>,
    /// 배경: `transparent`(기본) | `#RRGGBB` | `mosaic[:#RRGGBB,#RRGGBB,칸크기]`.
    #[serde(default)]
    pub background: Option<String>,
}

impl AnimClipInput {
    fn parse(&self) -> Result<wz_image::AnimClip, AppError> {
        Ok(wz_image::AnimClip {
            start_ms: self.start_ms,
            stop_ms: self.stop_ms,
            rect: self
                .rect
                .map(|[left, top, right, bottom]| wz_image::AnimRect {
                    left,
                    top,
                    right,
                    bottom,
                }),
            output: self.size.map(|[w, h]| (w, h)),
            background: self
                .background
                .as_deref()
                .map(parse_anim_background)
                .transpose()?
                .unwrap_or_default(),
        })
    }
}

/// 배경 `transparent` | `#RRGGBB` | `mosaic[:#RRGGBB,#RRGGBB,칸크기]`(원본 `ImageBackgroundType`).
///
/// # Errors
///
/// 형식이 다르면 `invalid_input`.
pub fn parse_anim_background(text: &str) -> Result<wz_image::AnimBackground, AppError> {
    let color = |text: &str| {
        let hex = text.trim().trim_start_matches('#');
        let value = (hex.len() == 6)
            .then(|| u32::from_str_radix(hex, 16).ok())
            .flatten()
            .ok_or_else(|| AppError::invalid_input(format!("색은 `#RRGGBB` 다: {text}")))?;
        Ok::<_, AppError>([(value >> 16) as u8, (value >> 8) as u8, value as u8])
    };
    let lower = text.trim().to_ascii_lowercase();
    if lower == "transparent" {
        return Ok(wz_image::AnimBackground::Transparent);
    }
    let Some(rest) = lower.strip_prefix("mosaic") else {
        return Ok(wz_image::AnimBackground::Color(color(text)?));
    };
    // 원본 `MosaicInfo` 의 기본(빈 색·0)일 때 GUI 가 쓰는 밝은 회색·흰색 8칸과 비슷하게.
    let (mut c0, mut c1, mut block) = ([204, 204, 204], [255, 255, 255], 8u32);
    if let Some(args) = rest.strip_prefix(':') {
        let parts: Vec<&str> = args.split(',').collect();
        let [a, b, n] = parts[..] else {
            return Err(AppError::invalid_input(format!(
                "배경은 mosaic:#RRGGBB,#RRGGBB,칸크기 이다: {text}"
            )));
        };
        c0 = color(a)?;
        c1 = color(b)?;
        block = n
            .trim()
            .parse()
            .map_err(|_| AppError::invalid_input(format!("모자이크 칸 크기는 정수다: {n}")))?;
    } else if !rest.is_empty() {
        return Err(AppError::invalid_input(format!("알 수 없는 배경: {text}")));
    }
    Ok(wz_image::AnimBackground::Mosaic {
        color0: [c0[0], c0[1], c0[2], 255],
        color1: [c1[0], c1[1], c1[2], 255],
        block: block.max(1),
    })
}

/// `canvas.export_anim` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportAnimInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 번호 프레임(`0`, `1`, …)을 가진 노드나 이미지의 가상 경로(`Mob/0100100.img/stand`).
    /// 번호 프레임이 없으면 그 노드의 첫 캔버스 한 장이다(`wz export-anim` 과 같다).
    pub path: String,
    /// `apng`(기본), `gif`, `index_gif`(이 애니메이션 색으로 고른 팔레트), `frames`(프레임마다 PNG).
    #[serde(default)]
    pub format: Option<String>,
    /// 구간·사각형·크기·배경. 주면(빈 객체 포함) `wz export-anim` 처럼 지연이 0 인 프레임을 빼고
    /// 한 캔버스에 배경과 함께 그린다. `frames` 는 이 값이 없으면 각 프레임을 제 크기로 준다.
    #[serde(default)]
    pub clip: Option<AnimClipInput>,
    /// 이 시각(ms)에 보이는 한 장만 PNG 로(`clip` 의 사각형·크기·배경을 쓴다). `format` 은 보지 않는다.
    #[serde(default)]
    pub capture_ms: Option<u32>,
    /// 모든 프레임의 픽셀 합을 이만큼으로 묶는다(미리 보기용). 넘으면 앞 프레임만 내보내고
    /// `truncated` 를 켠다. 한 프레임은 늘 내보낸다.
    #[serde(default)]
    pub max_pixels: Option<u64>,
}

/// `canvas.export_anim` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ExportAnimOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 내보낸 프레임 수.
    pub frames: usize,
    /// 캔버스 크기(origin 을 맞춰 모든 프레임을 덮는다. `clip` 을 주면 그 출력 크기).
    pub width: u32,
    pub height: u32,
    /// 프레임별 delay(ms). 한 장 캡처면 비어 있다.
    pub delays_ms: Vec<u32>,
    /// 애니메이션(APNG 또는 GIF). 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<Artifact>,
    /// `frames` 의 프레임 PNG(순서대로)나 캡처한 한 장.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Artifact>,
    /// 캡처한 프레임 번호.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub captured_frame: Option<usize>,
    /// `max_pixels` 를 넘어 뒤 프레임을 뺐다.
    pub truncated: bool,
}

/// `canvas.export_anim`: 번호 프레임을 origin 에 맞춰 한 애니메이션(APNG·GIF)으로. GUI 인스펙터의
/// "GIF 저장"·"APNG 저장"과 같은 변환이다(#195).
#[derive(Debug)]
pub struct CanvasExportAnim;

impl Operation for CanvasExportAnim {
    const NAME: &'static str = "canvas.export_anim";
    type Input = ExportAnimInput;
    type Output = ExportAnimOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "가상 경로의 번호 프레임을 origin 에 맞춘 애니메이션(APNG·GIF)이나 프레임 PNG 로. 구간·사각형·크기·배경으로 자르거나 한 시점만 캡처",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ExportAnimInput,
        cx: &OpContext,
    ) -> Result<ExportAnimOutput, AppError> {
        let format = AnimFormat::parse(input.format.as_deref())?;
        let clip = input.clip.as_ref().map(AnimClipInput::parse).transpose()?;
        // 캡처는 그 시각의 한 장이라 묶을 것이 없다.
        let max_pixels = input.max_pixels.filter(|_| input.capture_ms.is_none());
        let (mut frames, mut truncated) =
            frames_within(engine, input.root.as_ref(), &input.path, max_pixels, cx)?;
        cx.check_cancelled()?;
        if let Some(max) = max_pixels {
            let whole = wz_image::anim_bounds(&frames);
            let clip = clip.unwrap_or_default();
            let rect = clip.rect.unwrap_or(whole);
            let rect = (rect.width(), rect.height());
            let area =
                [rect, clip.output.unwrap_or(rect)].map(|(w, h)| u64::from(w) * u64::from(h));
            let room = max / area[0].max(area[1]).max(1);
            let room = usize::try_from(room).unwrap_or(usize::MAX).max(1);
            truncated |= frames.len() > room;
            frames.truncate(room);
        }
        let anim = match (format, clip, input.capture_ms) {
            // GUI 의 저장과 같은 바이트.
            (AnimFormat::Apng | AnimFormat::Gif, None, None) => {
                let gif = format == AnimFormat::Gif;
                let image = encode_anim(&frames, gif, &input.path)?;
                AnimExport {
                    width: image.width,
                    height: image.height,
                    delays_ms: frames.iter().map(|f| f.delay_ms).collect(),
                    animation: Some(image.bytes),
                    ..AnimExport::default()
                }
            }
            (_, clip, capture) => {
                // `clip` 없는 `frames` 만 합친 캔버스를 만들지 않는다.
                if format != AnimFormat::Frames || clip.is_some() || capture.is_some() {
                    check_clip_limit(&frames, &clip.unwrap_or_default())?;
                }
                export_anim(&frames, format, clip.as_ref(), capture, &input.path)?
            }
        };
        cx.check_cancelled()?;
        let store = |bytes: &[u8]| match format {
            _ if anim.animation.is_none() => cx.artifacts().store(bytes, "image/png", "png"),
            AnimFormat::Gif | AnimFormat::IndexGif => {
                cx.artifacts().store(bytes, "image/gif", "gif")
            }
            _ => cx.artifacts().store(bytes, "image/apng", "png"),
        };
        Ok(ExportAnimOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            frames: anim.delays_ms.len().max(anim.images.len()),
            width: anim.width,
            height: anim.height,
            animation: anim.animation.as_deref().map(store).transpose()?,
            images: anim
                .images
                .iter()
                .map(|png| store(png))
                .collect::<Result<_, _>>()?,
            captured_frame: anim.captured_frame,
            truncated,
            delays_ms: anim.delays_ms,
        })
    }
}

/// 애니메이션 내보내기 형식.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimFormat {
    /// APNG.
    Apng,
    /// 고정 팔레트 GIF.
    Gif,
    /// 이 애니메이션의 색으로 고른 팔레트 GIF.
    IndexGif,
    /// 프레임마다 PNG.
    Frames,
}

impl AnimFormat {
    fn parse(format: Option<&str>) -> Result<Self, AppError> {
        match format {
            None | Some("apng") => Ok(Self::Apng),
            Some("gif") => Ok(Self::Gif),
            Some("index_gif") => Ok(Self::IndexGif),
            Some("frames") => Ok(Self::Frames),
            Some(other) => Err(AppError::invalid_input(format!(
                "알 수 없는 형식이다: {other} (apng|gif|index_gif|frames)"
            ))),
        }
    }
}

/// [`export_anim`] 결과.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnimExport {
    /// 캔버스 크기.
    pub width: u32,
    pub height: u32,
    /// 내보낸 프레임의 지연(ms). 캡처면 비어 있다.
    pub delays_ms: Vec<u32>,
    /// APNG 또는 GIF 파일.
    pub animation: Option<Vec<u8>>,
    /// 프레임 PNG 나 캡처한 한 장.
    pub images: Vec<Vec<u8>>,
    /// 캡처한 프레임 번호.
    pub captured_frame: Option<usize>,
}

/// 프레임을 잘라 배경과 함께 그리고 `format` 으로 만든다(`canvas.export_anim` 과 `wz export-anim`).
/// `clip` 없는 [`AnimFormat::Frames`] 는 합친 캔버스를 만들지 않고 각 프레임을 제 크기로 준다.
/// `capture_ms` 를 주면 그 시각의 한 장만 PNG 로 만든다. `what` 은 오류 문장에 넣을 경로다.
///
/// # Errors
///
/// 프레임이 없거나 사각형·크기·구간이 맞지 않으면 `invalid_input`, 인코더가 실패하면 `internal`.
pub fn export_anim(
    frames: &[ExportFrame],
    format: AnimFormat,
    clip: Option<&wz_image::AnimClip>,
    capture_ms: Option<u32>,
    what: &str,
) -> Result<AnimExport, AppError> {
    if frames.is_empty() {
        return Err(no_frames(what));
    }
    let bounds = wz_image::anim_bounds(frames);
    let full = wz_image::AnimClip::default();
    let clip_or_full = clip.unwrap_or(&full);
    if let Some(at) = capture_ms {
        // 그 시각에 보이는 프레임만 같은 사각형·배경·크기로 그린다.
        let index = wz_image::frame_at(frames, u64::from(at)).ok_or_else(|| no_frames(what))?;
        let mut one = frames[index].clone();
        one.delay_ms = 1;
        let still = wz_image::clip_anim(
            &[one],
            &wz_image::AnimClip {
                start_ms: None,
                stop_ms: None,
                rect: Some(clip_or_full.rect.unwrap_or(bounds)),
                ..*clip_or_full
            },
        )
        .map_err(AppError::invalid_input)?;
        return Ok(AnimExport {
            width: still.width,
            height: still.height,
            images: still
                .frames
                .iter()
                .map(|(rgba, _)| wz_image::encode_png_rgba8(still.width, still.height, rgba))
                .collect(),
            captured_frame: Some(index),
            ..AnimExport::default()
        });
    }
    if clip.is_none() && format == AnimFormat::Frames {
        return Ok(AnimExport {
            width: bounds.width(),
            height: bounds.height(),
            delays_ms: frames.iter().map(|f| f.delay_ms).collect(),
            images: frames
                .iter()
                .map(|f| wz_image::encode_png_rgba8(f.width, f.height, &f.rgba))
                .collect(),
            ..AnimExport::default()
        });
    }
    let clipped = clip_frames(frames, clip_or_full, what)?;
    let (width, height) = (clipped.width, clipped.height);
    let anim = clipped.anim_frames();
    let mut out = AnimExport {
        width,
        height,
        delays_ms: anim.iter().map(|f| f.delay_ms).collect(),
        ..AnimExport::default()
    };
    let bytes = match format {
        AnimFormat::Frames => {
            out.images = anim
                .iter()
                .map(|f| wz_image::encode_png_rgba8(width, height, f.rgba))
                .collect();
            return Ok(out);
        }
        AnimFormat::Gif => wz_image::encode_gif_rgba8(width, height, &anim, 0),
        AnimFormat::IndexGif => wz_image::encode_index_gif_rgba8(width, height, &anim, 0),
        AnimFormat::Apng => wz_image::encode_apng_rgba8(width, height, &anim, 0),
    };
    out.animation = Some(bytes.map_err(AppError::internal)?);
    Ok(out)
}

/// 프레임을 잘라 배경과 함께 그린 픽셀. 파일로 만들기 전 단계라 `wz export-anim --format ffmpeg` 가
/// 바로 쓴다.
///
/// # Errors
///
/// 프레임이 없거나 사각형·크기·구간이 맞지 않으면 `invalid_input`.
pub fn clip_frames(
    frames: &[ExportFrame],
    clip: &wz_image::AnimClip,
    what: &str,
) -> Result<wz_image::ClippedAnim, AppError> {
    if frames.is_empty() {
        return Err(no_frames(what));
    }
    wz_image::clip_anim(frames, clip).map_err(AppError::invalid_input)
}

fn no_frames(what: &str) -> AppError {
    AppError::invalid_input(format!("애니메이션 프레임을 찾지 못했다: {what}"))
}

/// 연산이 그릴 캔버스(잘라낼 사각형과 출력)의 한도. 데몬은 여러 호출이 메모리를 나눠 쓰므로 CLI 의
/// 한도(한 변 8192)보다 작다.
fn check_clip_limit(frames: &[ExportFrame], clip: &wz_image::AnimClip) -> Result<(), AppError> {
    let rect = clip.rect.unwrap_or_else(|| wz_image::anim_bounds(frames));
    let rect = (rect.width(), rect.height());
    let sizes = [rect, clip.output.unwrap_or(rect)];
    // CLI 의 한도까지 넘으면 어디서 돌려도 잘못된 입력이다. `clip_anim` 이 그리기 전에 거절한다.
    if sizes
        .iter()
        .any(|&(w, h)| w.max(h) > wz_image::MAX_ANIM_SIDE)
    {
        return Ok(());
    }
    for (width, height) in sizes {
        if width > super::balloon::MAX_SIDE
            || height > super::balloon::MAX_SIDE
            || u64::from(width) * u64::from(height) > super::balloon::MAX_PIXELS
        {
            return Err(AppError::over_limit(format!(
                "캔버스 {width}x{height} 가 {}px·{}픽셀 한도를 넘는다",
                super::balloon::MAX_SIDE,
                super::balloon::MAX_PIXELS
            )));
        }
    }
    Ok(())
}

/// [`encode_anim`] 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimImage {
    /// 캔버스 너비(픽셀).
    pub width: u32,
    /// 캔버스 높이(픽셀).
    pub height: u32,
    /// APNG 또는 GIF 파일 바이트.
    pub bytes: Vec<u8>,
}

/// 프레임을 origin 에 맞춰 한 캔버스에 놓고 APNG(`gif` 가 거짓) 또는 GIF 로(무한 반복).
/// `canvas.export_anim` 과 GUI 의 파싱된 노드 저장이 함께 쓴다. `what` 은 오류 문장에 넣을 경로다.
///
/// # Errors
///
/// 프레임이 없거나 합친 캔버스가 한도를 넘으면 `invalid_input`, 인코더가 실패하면 `internal`.
pub fn encode_anim(frames: &[ExportFrame], gif: bool, what: &str) -> Result<AnimImage, AppError> {
    if frames.is_empty() {
        return Err(no_frames(what));
    }
    super::balloon::check_canvas(frames).map_err(|_| {
        AppError::invalid_input(format!(
            "합친 캔버스가 {}px·{}픽셀 한도를 넘는다: {what}",
            super::balloon::MAX_SIDE,
            super::balloon::MAX_PIXELS
        ))
    })?;
    let (width, height, bytes) =
        super::balloon::encode_frames(frames, gif).map_err(AppError::internal)?;
    Ok(AnimImage {
        width,
        height,
        bytes,
    })
}

/// [`anim_frames`] 를 이미 파싱한 노드에 쓴다(GUI 처럼 아카이브와 이미지를 들고 있을 때).
/// `target` 은 `image_root` 또는 그 안의 노드다. `start` 는 링크의 데이터 루트를 찾기 시작할
/// 경로(보통 연 WZ 파일)다.
///
/// # Errors
///
/// 취소되면 [`AppError`]. 디코딩하지 못한 프레임은 건너뛴다.
pub fn anim_frames_in(
    engine: &Engine,
    archive: Arc<WzArchive>,
    image_root: &Node,
    target: &Node,
    start: Option<&Path>,
    cx: &OpContext,
) -> Result<Vec<ExportFrame>, AppError> {
    collect_frames(
        target,
        &CanvasPixels::with_root(engine, archive, image_root, start, cx),
        None,
    )
    .map(|(frames, _)| frames)
}

fn collect_frames(
    target: &Node,
    pixels: &CanvasPixels<'_>,
    max_pixels: Option<u64>,
) -> Result<(Vec<ExportFrame>, bool), AppError> {
    let (mut cancelled, mut truncated) = (None, false);
    let mut room = max_pixels;
    let frames = wz_image::collect_anim_frames_with(target, &mut |canvas, png| {
        if room == Some(0) {
            truncated = true;
            return None;
        }
        match pixels.decode(canvas, png) {
            Ok(decoded) => {
                let used = u64::from(decoded.0) * u64::from(decoded.1);
                room = room.map(|room| room.saturating_sub(used));
                Some(decoded)
            }
            Err(err) if err.code == ErrorCode::Cancelled => {
                cancelled.get_or_insert(err);
                None
            }
            // 예전 `collect_anim_frames` 처럼 풀지 못한 프레임은 건너뛴다.
            Err(_) => None,
        }
    });
    match cancelled {
        Some(err) => Err(err),
        None => Ok((frames, truncated)),
    }
}

fn first_canvas(node: &Node) -> Option<(&Node, &PngRef)> {
    let canvas = wz_image::first_canvas_node(node)?;
    match &canvas.value {
        Some(ImageValue::Png(png)) => Some((canvas, png)),
        _ => None,
    }
}

/// 링크를 따라갈 때 한 번에 따라가는 최대 단계. 원본 `GetLinkedSourceNode` 는 한 단계만
/// 따라가지만, 링크된 캔버스가 다시 링크를 가진 데이터가 있어 순환만 막고 몇 단계 더 본다.
const MAX_LINK_DEPTH: usize = 8;

/// 캔버스 링크(`source`·`_inlink`·`_outlink`)를 따라 픽셀을 찾는다.
///
/// KMST 이후 데이터는 픽셀을 `Mob/_Canvas/…` 같은 별도 아카이브에 두고, 본 이미지의 캔버스는
/// 1x1 자리표시에 `_outlink` 를 단다. 원본 `GetLinkedSourceNode` 처럼 `source` → `_inlink` →
/// `_outlink` 순서로 따라가고(앞의 것이 비어 있을 때만 다음 것을 본다), 찾지 못하면 캔버스 자신의
/// 픽셀을 쓴다(원본 `BitmapOrigin.CreateFromNode` 와 같다).
///
/// `source`·`_outlink` 는 데이터 루트 기준 경로(`Mob/_Canvas/0100100.img/move/0`)다. 그 첫
/// 조각(`Mob`)을 폴더나 `<조각>.wz` 로 가진 폴더를 `start` 와 그 상위 폴더에서 찾아 데이터 루트로
/// 쓴다. origin·delay 는 다루지 않는다 — 부르는 쪽이 원래 프레임에서 읽는다.
pub struct CanvasPixels<'a> {
    engine: &'a Engine,
    cx: &'a OpContext,
    archive: Arc<WzArchive>,
    image_root: ImageRoot<'a>,
    /// `image_root` 를 `_inlink` 용으로 한 번 만든 것.
    own: OnceCell<Option<LinkedImage>>,
    start: Option<PathBuf>,
    /// 링크 첫 조각 → 데이터 루트.
    roots: RefCell<HashMap<String, Option<Workspace>>>,
    /// (데이터 루트, 이미지 경로) → 파싱한 이미지.
    images: RefCell<HashMap<(PathBuf, String), Option<LinkedImage>>>,
}

#[derive(Clone)]
struct LinkedImage {
    archive: Arc<WzArchive>,
    root: Arc<Node>,
}

enum ImageRoot<'a> {
    Given(&'a Node),
    Lazy(ImageRef),
}

impl std::fmt::Debug for CanvasPixels<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasPixels")
            .field("start", &self.start)
            .finish_non_exhaustive()
    }
}

impl<'a> CanvasPixels<'a> {
    /// `archive` 의 이미지 `image_root` 안 캔버스를 푼다. `_inlink` 는 `image_root` 에서 찾는다.
    #[must_use]
    pub fn with_root(
        engine: &'a Engine,
        archive: Arc<WzArchive>,
        image_root: &'a Node,
        start: Option<&Path>,
        cx: &'a OpContext,
    ) -> Self {
        Self::new(engine, archive, ImageRoot::Given(image_root), start, cx)
    }

    pub(crate) fn for_image(
        engine: &'a Engine,
        image: &ImageRef,
        start: Option<&Path>,
        cx: &'a OpContext,
    ) -> Self {
        Self::new(
            engine,
            Arc::clone(&image.archive),
            ImageRoot::Lazy(image.clone()),
            start,
            cx,
        )
    }

    fn new(
        engine: &'a Engine,
        archive: Arc<WzArchive>,
        image_root: ImageRoot<'a>,
        start: Option<&Path>,
        cx: &'a OpContext,
    ) -> Self {
        Self {
            engine,
            cx,
            archive,
            image_root,
            own: OnceCell::new(),
            // 상위 폴더를 따라가려면 절대 경로여야 한다.
            start: start.and_then(|p| std::fs::canonicalize(p).ok()),
            roots: RefCell::default(),
            images: RefCell::default(),
        }
    }

    /// 캔버스 값을 가진 노드 `canvas` 의 픽셀. 링크를 찾으면 그 캔버스, 아니면 `png` 자신.
    ///
    /// # Errors
    ///
    /// 디코딩에 실패하거나 취소되면 [`AppError`]. 링크를 찾지 못한 것은 오류가 아니다.
    pub fn decode(&self, canvas: &Node, png: &PngRef) -> Result<wz_image::Pixels, AppError> {
        self.cx.check_cancelled()?;
        let (archive, png) = match self.linked(canvas, None, 0)? {
            Some((archive, png)) => (archive, png),
            None => (Arc::clone(&self.archive), png.clone()),
        };
        let pixels =
            wz_image::decode_png_ref_to_rgba(&png, archive.source()).map_err(AppError::from)?;
        self.cx.check_cancelled()?;
        Ok(pixels)
    }

    /// `canvas` 의 링크가 가리키는 캔버스. `within` 은 `_inlink` 를 찾을 이미지(없으면 처음
    /// 이미지)다. 링크가 없거나 따라가지 못하면 `None`.
    fn linked(
        &self,
        canvas: &Node,
        within: Option<&LinkedImage>,
        depth: usize,
    ) -> Result<Option<(Arc<WzArchive>, PngRef)>, AppError> {
        if depth >= MAX_LINK_DEPTH {
            return Ok(None);
        }
        let text = |name: &str| match wz_image::node_property(canvas, name) {
            Some(ImageValue::Str(path)) if !path.is_empty() => Some(path.to_string()),
            _ => None,
        };
        let found = if let Some(path) = text("source") {
            self.outlink(&path)?
        } else if let Some(path) = text("_inlink") {
            let image = match within {
                Some(image) => Some(image.clone()),
                None => self.own_image()?,
            };
            image.and_then(|image| {
                let node = walk(&image.root, path.split('/'))?.clone();
                Some((image, node))
            })
        } else if let Some(path) = text("_outlink") {
            self.outlink(&path)?
        } else {
            return Ok(None);
        };
        let Some((image, node)) = found else {
            return Ok(None);
        };
        let Some(ImageValue::Png(png)) = &node.value else {
            return Ok(None);
        };
        // 링크된 캔버스가 다시 링크를 가지면 더 따라간다.
        if let Some(deeper) = self.linked(&node, Some(&image), depth + 1)? {
            return Ok(Some(deeper));
        }
        Ok(Some((image.archive, png.clone())))
    }

    /// 처음 이미지(`_inlink` 용). 처음 쓸 때 한 번만 만든다.
    fn own_image(&self) -> Result<Option<LinkedImage>, AppError> {
        if let Some(cached) = self.own.get() {
            return Ok(cached.clone());
        }
        let root = match &self.image_root {
            ImageRoot::Given(root) => Some(Arc::new((*root).clone())),
            ImageRoot::Lazy(image) => soft(workspace::parse(image))?.map(Arc::new),
        };
        let image = root.map(|root| LinkedImage {
            archive: Arc::clone(&self.archive),
            root,
        });
        let _ = self.own.set(image.clone());
        Ok(image)
    }

    /// 데이터 루트 기준 경로의 노드.
    fn outlink(&self, path: &str) -> Result<Option<(LinkedImage, Node)>, AppError> {
        let Ok(segments) = workspace::split_path(path) else {
            return Ok(None);
        };
        let Some(img) = segments.iter().position(|s| s.ends_with(".img")) else {
            return Ok(None);
        };
        let Some(ws) = self.root_for(segments[0]) else {
            return Ok(None);
        };
        let image_path = segments[..=img].join("/");
        let Some(image) = self.image(&ws, &image_path)? else {
            return Ok(None);
        };
        let node = walk(&image.root, segments[img + 1..].iter().copied()).cloned();
        Ok(node.map(|node| (image, node)))
    }

    fn image(&self, ws: &Workspace, image_path: &str) -> Result<Option<LinkedImage>, AppError> {
        let key = (ws.root().to_path_buf(), image_path.to_owned());
        if let Some(cached) = self.images.borrow().get(&key) {
            return Ok(cached.clone());
        }
        let image = match soft(ws.resolve(self.engine, image_path, self.cx))? {
            Some(Located::Image(image)) => {
                soft(workspace::parse(&image))?.map(|root| LinkedImage {
                    archive: image.archive,
                    root: Arc::new(root),
                })
            }
            _ => None,
        };
        self.images.borrow_mut().insert(key, image.clone());
        Ok(image)
    }

    /// 첫 조각(`Mob`)을 폴더나 `<조각>.wz`, `Packs` 의 팩으로 가진 가장 가까운 폴더.
    fn root_for(&self, first: &str) -> Option<Workspace> {
        if !workspace::is_plain_component(first) {
            return None;
        }
        if let Some(cached) = self.roots.borrow().get(first) {
            return cached.clone();
        }
        let found = self.start.as_deref().and_then(|start| {
            start
                .ancestors()
                .find(|dir| {
                    dir.join(first).is_dir()
                        || dir.join(format!("{first}.wz")).is_file()
                        || self
                            .engine
                            .packs(dir, self.cx)
                            .is_ok_and(|packs| packs.has_dir(first))
                })
                .and_then(|dir| Workspace::open(dir).ok())
        });
        self.roots
            .borrow_mut()
            .insert(first.to_owned(), found.clone());
        found
    }
}

/// 이미지 노드에서 이름 조각을 따라 내려간다(같은 이름이면 마지막 것, 가상 경로와 같다).
pub(super) fn walk<'n, 's>(
    mut node: &'n Node,
    path: impl IntoIterator<Item = &'s str>,
) -> Option<&'n Node> {
    for segment in path.into_iter().filter(|s| !s.is_empty()) {
        node = workspace::named_child(node, segment)?;
    }
    Some(node)
}

/// 취소만 오류로 넘기고, 나머지 실패는 "찾지 못함"으로 바꾼다(링크는 없는 것처럼 다룬다).
pub(super) fn soft<T>(result: Result<T, AppError>) -> Result<Option<T>, AppError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.code == ErrorCode::Cancelled => Err(err),
        Err(_) => Ok(None),
    }
}
