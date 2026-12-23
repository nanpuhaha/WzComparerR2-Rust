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
            collect_frames(&image_root, &pixels)
        }
        Located::Node { image, node } => collect_frames(
            &node,
            &CanvasPixels::for_image(engine, &image, Some(ws.root()), cx),
        ),
        Located::Unity(_) => Err(super::unity_ws::unsupported("애니메이션 내보내기", path)),
    }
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
    /// `apng`(기본) 또는 `gif`.
    #[serde(default)]
    pub format: Option<String>,
}

/// `canvas.export_anim` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ExportAnimOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 프레임 수.
    pub frames: usize,
    /// 캔버스 크기(origin 을 맞춰 모든 프레임을 덮는다).
    pub width: u32,
    pub height: u32,
    /// 프레임별 delay(ms).
    pub delays_ms: Vec<u32>,
    /// 애니메이션(APNG 또는 GIF). 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    pub animation: Artifact,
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
            summary: "가상 경로의 번호 프레임을 origin 에 맞춘 애니메이션(APNG·GIF)으로",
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
        let gif = anim_format_is_gif(input.format.as_deref())?;
        let frames = anim_frames(engine, input.root.as_ref(), &input.path, cx)?;
        let anim = encode_anim(&frames, gif, &input.path)?;
        cx.check_cancelled()?;
        let animation = if gif {
            cx.artifacts().store(&anim.bytes, "image/gif", "gif")?
        } else {
            cx.artifacts().store(&anim.bytes, "image/apng", "png")?
        };
        Ok(ExportAnimOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            frames: frames.len(),
            width: anim.width,
            height: anim.height,
            delays_ms: frames.iter().map(|f| f.delay_ms).collect(),
            animation,
        })
    }
}

/// `apng`(기본)·`gif` 를 GIF 인지로.
fn anim_format_is_gif(format: Option<&str>) -> Result<bool, AppError> {
    match format {
        None | Some("apng") => Ok(false),
        Some("gif") => Ok(true),
        Some(other) => Err(AppError::invalid_input(format!(
            "알 수 없는 형식이다: {other} (apng|gif)"
        ))),
    }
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
        return Err(AppError::invalid_input(format!(
            "애니메이션 프레임을 찾지 못했다: {what}"
        )));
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
    )
}

fn collect_frames(target: &Node, pixels: &CanvasPixels<'_>) -> Result<Vec<ExportFrame>, AppError> {
    let mut cancelled = None;
    let frames = wz_image::collect_anim_frames_with(target, &mut |canvas, png| {
        match pixels.decode(canvas, png) {
            Ok(decoded) => Some(decoded),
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
        None => Ok(frames),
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

    /// 첫 조각(`Mob`)을 폴더나 `<조각>.wz` 로 가진 가장 가까운 폴더.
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
                .find(|dir| dir.join(first).is_dir() || dir.join(format!("{first}.wz")).is_file())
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
