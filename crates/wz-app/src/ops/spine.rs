//! `spine.info`·`spine.render`: WZ 안 Spine 애니메이션(#111).
//!
//! 짝짓기와 버전 읽기는 원본 `SpineLoader.Detect` 를 따른다. 아틀라스(`*.atlas`)나 스켈레톤
//! (`*.json`·`*.skel`·이름만 있는 바이너리) 노드를 고르면 형제 노드에서 짝을 찾고, KMST 1172
//! 이후의 공용 이름 `atlas` 도 본다. 경로가 둘을 담은 노드를 가리키면 그 안 첫 `*.atlas` 를 쓴다.
//!
//! 그리기는 `wz-spine` 의 `runtime` 기능(공식 런타임 `rusty_spine` 0.7, Spine 4.1)이 켜진 빌드만 한다. 이 기능은
//! Spine Runtimes License 를 따르므로 기본으로 꺼져 있다(`docs/spine.md`). 2.x 데이터는 아직
//! 그리지 못한다.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node};
use wz_spine::SkelFormat;

use super::canvas::CanvasPixels;
use crate::workspace::{self, Located, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, ErrorCode, Needs, OpContext, OpMeta, Operation,
    Surfaces,
};

/// UOL 을 따라가는 최대 단계.
const MAX_UOL_HOPS: usize = 16;
/// 기본 초당 프레임.
#[cfg_attr(not(feature = "spine"), allow(dead_code))]
const DEFAULT_FPS: u32 = 30;
/// 기본 최대 프레임 수.
#[cfg_attr(not(feature = "spine"), allow(dead_code))]
const DEFAULT_MAX_FRAMES: usize = 120;
/// 최대 프레임 수의 상한.
#[cfg_attr(not(feature = "spine"), allow(dead_code))]
const MAX_FRAMES_LIMIT: usize = 600;
/// 그림 한 변의 최대 픽셀.
#[cfg_attr(not(feature = "spine"), allow(dead_code))]
const MAX_SIDE: u32 = 4096;

/// `spine.info` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpineInfoInput {
    /// 데이터 루트 폴더나 WZ 파일.
    pub root: String,
    /// 아틀라스나 스켈레톤 노드, 또는 둘을 담은 노드의 가상 경로(`Effect/x.img/spine/a.atlas`).
    pub path: String,
}

/// 아틀라스 페이지.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SpinePage {
    /// 페이지 이름(아틀라스 노드의 형제 캔버스 경로).
    pub name: String,
    /// 캔버스를 찾았는지.
    pub found: bool,
}

/// 애니메이션.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SpineAnimation {
    pub name: String,
    /// 길이(초).
    pub duration: f32,
}

/// `spine.info` 출력.
// CLI 가 데몬 응답을 다시 읽으므로 역직렬화도 한다(#234).
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SpineInfoOutput {
    /// 데이터의 Spine 버전(`4.1.19`).
    pub version: String,
    /// 주 버전.
    pub major: u32,
    /// `json` 또는 `binary`.
    pub format: String,
    /// 아틀라스 노드 경로(UOL 을 푼 뒤, 이미지 안).
    pub atlas: String,
    /// 스켈레톤 노드 경로(UOL 을 푼 뒤, 이미지 안).
    pub skeleton: String,
    pub pages: Vec<SpinePage>,
    /// 이 빌드에 Spine 런타임이 있는지(`spine` 기능).
    pub runtime: bool,
    /// 런타임이 읽는 버전(`4.1`).
    pub runtime_version: Option<String>,
    /// 이 빌드가 그릴 수 있는지.
    pub renderable: bool,
    /// 런타임으로 읽은 애니메이션(런타임이 없거나 읽지 못하면 비어 있다).
    pub animations: Vec<SpineAnimation>,
    pub skins: Vec<String>,
    /// 런타임이 읽지 못한 이유.
    pub load_error: Option<String>,
}

/// `spine.render` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpineRenderInput {
    /// 데이터 루트 폴더나 WZ 파일.
    pub root: String,
    /// 아틀라스나 스켈레톤 노드, 또는 둘을 담은 노드의 가상 경로.
    pub path: String,
    /// 애니메이션 이름. 생략하면 첫 애니메이션(없으면 기본 자세 한 장).
    #[serde(default)]
    pub animation: Option<String>,
    /// 스킨 이름. 생략하면 기본 스킨.
    #[serde(default)]
    pub skin: Option<String>,
    /// 초당 프레임(1~240, 기본 30).
    #[serde(default)]
    pub fps: Option<u32>,
    /// 최대 프레임 수(1~600, 기본 120).
    #[serde(default)]
    pub max_frames: Option<usize>,
}

/// `spine.render` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SpineRenderOutput {
    pub version: String,
    /// 그린 애니메이션.
    pub animation: Option<String>,
    /// 애니메이션 길이(초).
    pub duration: f32,
    /// 프레임 너비(모든 프레임이 같다).
    pub width: u32,
    pub height: u32,
    /// 스켈레톤 원점이 그림에서 놓이는 픽셀 `[x, y]`(WZ 캔버스 `origin` 과 같은 뜻).
    pub origin: [i32; 2],
    /// 프레임 사이 시간(ms).
    pub delay_ms: u32,
    /// 텍스처 캔버스를 찾지 못한 페이지.
    pub missing_pages: Vec<String>,
    /// 프레임 PNG(순서대로).
    pub frames: Vec<Artifact>,
}

/// 짝지은 아틀라스·스켈레톤.
#[derive(Debug)]
pub struct SpineSource {
    pub version: String,
    pub major: u32,
    pub format: SkelFormat,
    pub atlas_path: Vec<String>,
    pub skel_path: Vec<String>,
    /// 텍스처를 찾는 기준 노드(원본 `TopNode` = 고른 노드의 부모) 경로.
    pub top_path: Vec<String>,
    pub atlas_text: String,
    pub skel_bytes: Vec<u8>,
}

/// 그린 결과(CLI 가 파일로 쓴다).
#[derive(Debug)]
pub struct RenderedSpine {
    pub version: String,
    pub animation: Option<String>,
    pub duration: f32,
    pub width: u32,
    pub height: u32,
    pub origin: [i32; 2],
    pub delay_ms: u32,
    pub missing_pages: Vec<String>,
    /// straight alpha RGBA8 프레임들(`width`x`height`).
    pub frames: Vec<Vec<u8>>,
}

impl RenderedSpine {
    /// 프레임 PNG 바이트들.
    #[must_use]
    pub fn pngs(&self) -> Vec<Vec<u8>> {
        self.frames
            .iter()
            .map(|rgba| wz_image::encode_png_rgba8(self.width, self.height, rgba))
            .collect()
    }
}

/// 이미지 하나와 그 안 경로.
pub(super) struct Located2 {
    pub(super) image: workspace::ImageRef,
    pub(super) root: Node,
    pub(super) inner: Vec<String>,
}

pub(super) fn locate(
    engine: &Engine,
    ws: &Workspace,
    path: &str,
    cx: &OpContext,
) -> Result<Located2, AppError> {
    let segs = workspace::split_path(path)?;
    let Some(idx) = segs
        .iter()
        .position(|s| s.to_ascii_lowercase().ends_with(".img"))
    else {
        return Err(AppError::invalid_input(format!(
            "노드는 이미지(*.img) 안에 있어야 한다: {path}"
        )));
    };
    let image_path = segs[..=idx].join("/");
    let image = match ws.resolve(engine, &image_path, cx)? {
        Located::Image(image) => image,
        Located::Node { image, .. } => image,
        Located::Unity(_) => return Err(super::unity_ws::unsupported("Spine", &image_path)),
        Located::Dir(_) => {
            return Err(AppError::invalid_input(format!(
                "이미지가 아니라 디렉터리다: {image_path}"
            )))
        }
    };
    let root = workspace::parse(&image)?;
    Ok(Located2 {
        image,
        root,
        inner: segs[idx + 1..].iter().map(|s| (*s).to_owned()).collect(),
    })
}

/// `inner` 를 따라간다. 도중과 끝의 UOL 은 그 부모 기준으로 푼다. 찾은 노드와 실제 경로.
pub(super) fn walk<'n>(root: &'n Node, inner: &[String]) -> Option<(&'n Node, Vec<String>)> {
    let mut node = root;
    let mut path: Vec<String> = Vec::new();
    for seg in inner {
        node = workspace::named_child(node, seg)?;
        path.push(seg.clone());
        let mut hops = 0;
        while let Some(ImageValue::Uol(target)) = &node.value {
            hops += 1;
            if hops > MAX_UOL_HOPS {
                return None;
            }
            path.pop();
            let (resolved, resolved_path) =
                wz_avatar::chara_node::resolve_uol_path(root, &path, target)?;
            node = resolved;
            path = resolved_path;
        }
    }
    Some((node, path))
}

fn child_name(node: &Node) -> &str {
    &node.name
}

fn join(path: &[String]) -> String {
    path.join("/")
}

/// 원본 `SpineLoader.Detect`.
fn detect(
    image: &workspace::ImageRef,
    root: &Node,
    inner: &[String],
) -> Result<SpineSource, AppError> {
    let not_spine =
        |why: &str| AppError::new(ErrorCode::NotFound, format!("Spine 데이터가 아니다: {why}"));
    let (target, _) = walk(root, inner)
        .ok_or_else(|| AppError::not_found(format!("노드가 없다: {}", join(inner))))?;
    // 둘을 담은 노드를 골랐으면 그 안 첫 아틀라스로 바꾼다.
    let own = inner.last().map_or("", String::as_str);
    if !own.ends_with(".atlas") && !own.ends_with(".json") && !own.ends_with(".skel") {
        if let Some(atlas) =
            workspace::node_children(target).find(|c| child_name(c).ends_with(".atlas"))
        {
            let mut inner = inner.to_vec();
            inner.push(child_name(atlas).to_owned());
            return detect(image, root, &inner);
        }
    }
    let Some((name, parent_inner)) = inner.split_last() else {
        return Err(not_spine("이미지 루트"));
    };
    let (parent, _) = walk(root, parent_inner).ok_or_else(|| not_spine("부모 노드"))?;
    let sibling = |n: &str| workspace::named_child(parent, n).map(|_| n.to_owned());

    let (atlas_name, skel_name, format) = if let Some(stem) = name.strip_suffix(".atlas") {
        if let Some(json) = sibling(&format!("{stem}.json")) {
            (name.clone(), json, SkelFormat::Json)
        } else if let Some(bin) = sibling(stem).or_else(|| sibling(&format!("{stem}.skel"))) {
            (name.clone(), bin, SkelFormat::Binary)
        } else {
            return Err(not_spine("아틀라스의 짝 스켈레톤이 없다"));
        }
    } else {
        let (stem, format) = if let Some(stem) = name.strip_suffix(".json") {
            (stem, SkelFormat::Json)
        } else if let Some(stem) = name.strip_suffix(".skel") {
            (stem, SkelFormat::Binary)
        } else {
            let (node, _) = walk(root, inner).ok_or_else(|| not_spine("노드"))?;
            match &node.value {
                Some(ImageValue::Sound(_) | ImageValue::RawData(_)) => {
                    (name.as_str(), SkelFormat::Binary)
                }
                _ => return Err(not_spine("아틀라스나 스켈레톤 노드가 아니다")),
            }
        };
        // KMST 1172: 아틀라스 이름이 `atlas` 로 고정일 수 있다.
        let atlas = sibling(&format!("{stem}.atlas"))
            .or_else(|| sibling("atlas"))
            .ok_or_else(|| not_spine("스켈레톤의 짝 아틀라스가 없다"))?;
        (atlas, name.clone(), format)
    };

    let with = |n: &str| {
        let mut p = parent_inner.to_vec();
        p.push(n.to_owned());
        p
    };
    let (atlas_node, atlas_path) =
        walk(root, &with(&atlas_name)).ok_or_else(|| not_spine("아틀라스 UOL"))?;
    let (skel_node, skel_path) =
        walk(root, &with(&skel_name)).ok_or_else(|| not_spine("스켈레톤 UOL"))?;
    let Some(ImageValue::Str(atlas_text)) = &atlas_node.value else {
        return Err(not_spine("아틀라스 노드가 문자열이 아니다"));
    };
    let skel_bytes = match (&skel_node.value, format) {
        (Some(ImageValue::Str(text)), SkelFormat::Json) => text.as_bytes().to_vec(),
        (Some(ImageValue::Sound(sound)), SkelFormat::Binary) => {
            read_blob(image, sound.offset, u64::from(sound.data_len))?
        }
        (Some(ImageValue::RawData(raw)), SkelFormat::Binary) => {
            read_blob(image, raw.offset, u64::from(raw.len))?
        }
        _ => return Err(not_spine("스켈레톤 노드 값의 종류가 맞지 않는다")),
    };
    let version = match format {
        SkelFormat::Json => std::str::from_utf8(&skel_bytes)
            .ok()
            .and_then(wz_spine::read_version_json),
        SkelFormat::Binary => wz_spine::read_version_binary(&skel_bytes),
    }
    .ok_or_else(|| {
        AppError::new(
            ErrorCode::UnsupportedFormat,
            format!("스켈레톤({})에서 Spine 버전을 읽지 못했다", format.as_str()),
        )
    })?;
    let major = wz_spine::major_version(&version).unwrap_or(0);
    Ok(SpineSource {
        version,
        major,
        format,
        atlas_path,
        skel_path,
        top_path: parent_inner.to_vec(),
        atlas_text: atlas_text.to_string(),
        skel_bytes,
    })
}

fn read_blob(image: &workspace::ImageRef, offset: u64, len: u64) -> Result<Vec<u8>, AppError> {
    let len = usize::try_from(len).map_err(|_| AppError::internal("스켈레톤이 너무 크다"))?;
    let mut bytes = vec![0u8; len];
    image
        .archive
        .source()
        .read_at(offset, &mut bytes)
        .map_err(|e| {
            AppError::new(
                ErrorCode::CorruptData,
                format!("스켈레톤 데이터를 읽지 못했다: {e}"),
            )
        })?;
    Ok(bytes)
}

/// 아틀라스 텍스트의 페이지 이름(처음 줄과 빈 줄 다음 줄). 2.x·4.x 형식이 같다.
#[must_use]
pub fn atlas_pages(text: &str) -> Vec<String> {
    let mut pages = Vec::new();
    let mut expect_page = true;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            expect_page = true;
            continue;
        }
        if expect_page {
            pages.push(line.to_owned());
            expect_page = false;
        }
    }
    pages
}

/// 페이지 캔버스(아틀라스 노드의 부모 기준 경로).
fn page_canvas<'n>(root: &'n Node, top: &[String], page: &str) -> Option<&'n Node> {
    let mut inner = top.to_vec();
    inner.extend(page.split('/').filter(|s| !s.is_empty()).map(str::to_owned));
    let (node, _) = walk(root, &inner)?;
    matches!(node.value, Some(ImageValue::Png(_))).then_some(node)
}

/// `root` 의 `path` 에서 Spine 데이터를 찾는다(`spine.info`·`spine.render`·CLI 가 함께 쓴다).
///
/// # Errors
///
/// 경로가 없거나 Spine 데이터가 아니면, 버전을 읽지 못하면 [`AppError`].
pub fn spine_info(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
) -> Result<SpineInfoOutput, AppError> {
    let ws = Workspace::open(root)?;
    ws.require_wz("Spine")?;
    let located = locate(engine, &ws, path, cx)?;
    let source = detect(&located.image, &located.root, &located.inner)?;
    let pages = atlas_pages(&source.atlas_text)
        .into_iter()
        .map(|name| SpinePage {
            found: page_canvas(&located.root, &source.top_path, &name).is_some(),
            name,
        })
        .collect();
    let (animations, skins, load_error, loaded) = runtime_listing(&source);
    // 런타임이 실제로 읽어야 그릴 수 있다(런타임과 다른 버전의 바이너리 등은 못 그린다).
    let renderable = wz_spine::runtime_available() && source.major == 4 && loaded;
    Ok(SpineInfoOutput {
        version: source.version.clone(),
        major: source.major,
        format: source.format.as_str().to_owned(),
        atlas: join(&source.atlas_path),
        skeleton: join(&source.skel_path),
        pages,
        runtime: wz_spine::runtime_available(),
        runtime_version: wz_spine::runtime_version().map(str::to_owned),
        renderable,
        animations,
        skins,
        load_error,
    })
}

/// 런타임으로 읽은 애니메이션·스킨·오류, 그리고 읽었는지.
type Listing = (Vec<SpineAnimation>, Vec<String>, Option<String>, bool);

#[cfg(feature = "spine")]
fn runtime_listing(source: &SpineSource) -> Listing {
    if source.major != 4 {
        return (Vec::new(), Vec::new(), None, false);
    }
    match wz_spine::runtime::load(
        &source.atlas_text,
        &source.skel_bytes,
        source.format,
        &source.version,
    ) {
        Ok(skeleton) => (
            skeleton
                .animations()
                .into_iter()
                .map(|a| SpineAnimation {
                    name: a.name,
                    duration: a.duration,
                })
                .collect(),
            skeleton.skins(),
            None,
            true,
        ),
        Err(err) => (Vec::new(), Vec::new(), Some(err), false),
    }
}

#[cfg(not(feature = "spine"))]
fn runtime_listing(_source: &SpineSource) -> Listing {
    (Vec::new(), Vec::new(), None, false)
}

/// `spine.render` 와 `wz spine-render` 가 함께 쓰는 렌더.
///
/// # Errors
///
/// Spine 데이터가 아니거나, 이 빌드에 런타임이 없거나(`unsupported_format`), 2.x 데이터거나,
/// 런타임이 읽지 못하면 [`AppError`].
pub fn render_spine(
    engine: &Engine,
    root: &Path,
    input: &SpineRenderInput,
    cx: &OpContext,
) -> Result<RenderedSpine, AppError> {
    let ws = Workspace::open(root)?;
    ws.require_wz("Spine")?;
    let located = locate(engine, &ws, &input.path, cx)?;
    let source = detect(&located.image, &located.root, &located.inner)?;
    if !wz_spine::runtime_available() {
        return Err(AppError::new(
            ErrorCode::UnsupportedFormat,
            "이 빌드에는 Spine 런타임이 없다(`spine` 기능으로 빌드해야 한다, docs/spine.md)",
        ));
    }
    if source.major != 4 {
        return Err(AppError::new(
            ErrorCode::UnsupportedFormat,
            format!(
                "Spine {} 데이터는 아직 그리지 못한다(4.x 만, #111)",
                source.version
            ),
        ));
    }
    let pixels = CanvasPixels::with_root(
        engine,
        Arc::clone(&located.image.archive),
        &located.root,
        Some(ws.root()),
        cx,
    );
    render_with_runtime(&located.root, &source, input, &pixels, cx)
}

#[cfg(feature = "spine")]
fn render_with_runtime(
    root: &Node,
    source: &SpineSource,
    input: &SpineRenderInput,
    pixels: &CanvasPixels<'_>,
    cx: &OpContext,
) -> Result<RenderedSpine, AppError> {
    use std::collections::HashMap;
    use wz_spine::raster::Texture;

    let unsupported = |e: String| AppError::new(ErrorCode::UnsupportedFormat, e);
    let skeleton = wz_spine::runtime::load(
        &source.atlas_text,
        &source.skel_bytes,
        source.format,
        &source.version,
    )
    .map_err(|e| unsupported(format!("Spine 런타임이 읽지 못했다: {e}")))?;
    let mut textures = HashMap::new();
    for page in skeleton.pages() {
        let Some(canvas) = page_canvas(root, &source.top_path, page) else {
            continue;
        };
        let Some(ImageValue::Png(png)) = &canvas.value else {
            continue;
        };
        match pixels.decode(canvas, png) {
            Ok((width, height, rgba)) => {
                textures.insert(
                    page.clone(),
                    Texture {
                        width,
                        height,
                        rgba,
                    },
                );
            }
            Err(err) if err.code == ErrorCode::Cancelled => return Err(err),
            Err(_) => {}
        }
    }
    cx.check_cancelled()?;
    let options = wz_spine::runtime::RenderOptions {
        animation: input.animation.clone(),
        skin: input.skin.clone(),
        fps: input.fps.unwrap_or(DEFAULT_FPS).clamp(1, 240),
        max_frames: input
            .max_frames
            .unwrap_or(DEFAULT_MAX_FRAMES)
            .clamp(1, MAX_FRAMES_LIMIT),
        max_side: MAX_SIDE,
    };
    let rendered = skeleton
        .render(&options, &textures)
        .map_err(AppError::invalid_input)?;
    cx.check_cancelled()?;
    Ok(RenderedSpine {
        version: source.version.clone(),
        animation: rendered.animation,
        duration: rendered.duration,
        width: rendered.width,
        height: rendered.height,
        origin: rendered.origin,
        delay_ms: rendered.delay_ms,
        missing_pages: rendered.missing_pages,
        frames: rendered.frames,
    })
}

#[cfg(not(feature = "spine"))]
fn render_with_runtime(
    _root: &Node,
    _source: &SpineSource,
    _input: &SpineRenderInput,
    _pixels: &CanvasPixels<'_>,
    _cx: &OpContext,
) -> Result<RenderedSpine, AppError> {
    Err(AppError::internal("Spine 런타임이 없다"))
}

/// `spine.info`: Spine 아틀라스·스켈레톤 짝, 버전, 페이지, 이 빌드가 그릴 수 있는지.
#[derive(Debug)]
pub struct SpineInfo;

impl Operation for SpineInfo {
    const NAME: &'static str = "spine.info";
    type Input = SpineInfoInput;
    type Output = SpineInfoOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "Spine 애니메이션 노드 정보. 아틀라스·스켈레톤 짝, Spine 버전, 텍스처 페이지, 이 빌드가 그릴 수 있는지(런타임 기능이 있으면 애니메이션·스킨 목록)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: SpineInfoInput,
        cx: &OpContext,
    ) -> Result<SpineInfoOutput, AppError> {
        spine_info(engine, Path::new(&input.root), &input.path, cx)
    }
}

/// `spine.render`: Spine 애니메이션 프레임 PNG 들(공식 런타임 기능이 있는 빌드만).
#[derive(Debug)]
pub struct SpineRender;

impl Operation for SpineRender {
    const NAME: &'static str = "spine.render";
    type Input = SpineRenderInput;
    type Output = SpineRenderOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "Spine 4.x 애니메이션을 CPU 로 그린 프레임 PNG 들. `spine` 기능(공식 Spine 런타임, Spine Runtimes License)으로 빌드한 경우에만 그리고, 아니면 unsupported_format",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: SpineRenderInput,
        cx: &OpContext,
    ) -> Result<SpineRenderOutput, AppError> {
        let rendered = render_spine(engine, Path::new(&input.root), &input, cx)?;
        let frames = rendered
            .pngs()
            .iter()
            .map(|png| cx.artifacts().store(png, "image/png", "png"))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(SpineRenderOutput {
            version: rendered.version,
            animation: rendered.animation,
            duration: rendered.duration,
            width: rendered.width,
            height: rendered.height,
            origin: rendered.origin,
            delay_ms: rendered.delay_ms,
            missing_pages: rendered.missing_pages,
            frames,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::atlas_pages;

    #[test]
    fn atlas_page_names_in_both_formats() {
        let v4 = "a.png\nsize: 4,4\nfilter: Nearest,Nearest\nbox\nbounds: 0,0,4,4\n\nb.png\nsize:2,2\nx\nbounds:0,0,1,1\n";
        assert_eq!(atlas_pages(v4), vec!["a.png", "b.png"]);
        let v2 = "\na.png\nformat: RGBA8888\nfilter: Linear,Linear\nrepeat: none\nbox\n  rotate: false\n  xy: 0, 0\n";
        assert_eq!(atlas_pages(v2), vec!["a.png"]);
    }
}
