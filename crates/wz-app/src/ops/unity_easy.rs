//! `unity.easy_compare` — 원본 `EasyComparer` 의 Classic World(Unity) 경로(#174).
//!
//! 원본은 `Wzjs_File` 을 WZ 파일처럼 비교기에 넣고(`EasyComparer.Unity.cs`·`UnityFileComparer`)
//! 같은 HTML 보고서를 만든다. 여기서도 두 Classic World 폴더의 논리 트리를 분류(`Character`·
//! `Map` …·`_Prefab`)마다 [`EasyFile`] 로 옮겨 WZ 와 같은 [`easy_compare_files`] 로 페이지를 쓴다.
//!
//! 값은 원본 `UnityFileComparer` 를 따른다.
//! - WZJS 마디는 WZ 값으로(벡터는 [`super::unity_ws::round_vector`]).
//! - 캔버스는 기본으로 지역판 목록을 비교하고(`Canvas [KR]`, 원본 `CompareCanvasReferences`),
//!   `pixels` 면 그림 픽셀까지 본다(`Canvas 1x2 #해시`, 원본 `WzPngComparison.Pixel`).
//! - 소리 조각은 채널·주파수·길이·자원 위치·크기, 프리팹 마디는 설명 줄(`GetDetails`),
//!   TextAsset 은 본문.
//!
//! 바뀐 캔버스의 PNG(원본 `-OutputPng`)와 툴팁 그림(`CollectUnityTooltipIDs` 뒤 `SaveTooltip`)은
//! 아직 내지 않는다. WZ 쪽 `archive.easy_compare` 도 툴팁 그림은 내지 않는다.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_db::NodeValue;
use wz_diff::{easy_compare_files, Clock, EasyFile, EasyNode, EasyOptions, EasyReport, EasyValue};
use wz_unity::classic::ClassicSource;
use wz_unity::{WzjsNode, WzjsValue};

use super::easy::{EasyCompareFile, EasyComparePage};
use super::unity::list_items;
use super::UnityListItem;
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

/// 보고서에 넣지 않는 열쇠 밖 그림 마디(시트·셋·텍스처 페이지). 같은 그림이 이미지 쪽 캔버스로
/// 이미 비교된다.
const TEXTURE_DIRS: [&str; 3] = [
    wz_unity::classic::assets::SPRITE_SHEET_NODE,
    wz_unity::classic::assets::SPRITE_SET_NODE,
    wz_unity::classic::assets::TEXTURE_NODE,
];

/// `unity.easy_compare` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnityEasyCompareInput {
    /// 옛 Classic World 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa` 이나 번들 폴더도 된다).
    pub old: String,
    /// 새 Classic World 클라이언트 폴더.
    pub new: String,
    /// 캔버스를 그림 픽셀로 비교한다(느리다, 원본 `-PngComparison Pixel`). 끄면 지역판 목록만 본다.
    #[serde(default)]
    pub pixels: bool,
    /// 더해진 이미지도 펼쳐 낸다(원본 `-OutputAddedImg`).
    #[serde(default)]
    pub output_added_img: bool,
    /// 빠진 이미지도 펼쳐 낸다(원본 `-OutputRemovedImg`).
    #[serde(default)]
    pub output_removed_img: bool,
}

/// `unity.easy_compare` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnityEasyCompareOutput {
    /// 분류 페이지 집계(`Character.html` …).
    pub pages: Vec<EasyComparePage>,
    /// `index.html`·`style.css`, 그다음 분류 페이지. 같은 폴더에 두면 서로 링크된다.
    pub files: Vec<EasyCompareFile>,
}

/// [`unity_easy_compare`] 옵션.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnityEasyOptions {
    pub pixels: bool,
    pub output_added_img: bool,
    pub output_removed_img: bool,
}

/// `unity.easy_compare` 와 `wz unity-easy-compare` 가 함께 쓰는 보고서 쓰기. `out` 에
/// `index.html`·`style.css`·분류 페이지를 쓰고 페이지 집계를 돌려준다.
///
/// # Errors
///
/// 폴더를 열지 못하면, 보고서를 쓰지 못하면, 취소되면 [`AppError`].
pub fn unity_easy_compare(
    engine: &Engine,
    old: &Path,
    new: &Path,
    out: &Path,
    clock: &dyn Clock,
    opts: &UnityEasyOptions,
    cx: &OpContext,
) -> Result<Vec<EasyComparePage>, AppError> {
    let old_source = engine.unity_source_with(old, cx)?;
    let new_source = engine.unity_source_with(new, cx)?;
    let categories = categories(&new_source, &old_source)?;
    let easy = EasyOptions {
        output_added_img: opts.output_added_img,
        output_removed_img: opts.output_removed_img,
        png_comparison: if opts.pixels {
            wz_diff::PngComparison::Pixel
        } else {
            wz_diff::PngComparison::SizeAndDataLength
        },
        // 원본 `UnityFileComparer { ResolvePngLink = false }`.
        resolve_png_link: false,
        ..EasyOptions::default()
    };
    std::fs::create_dir_all(out)
        .map_err(|err| AppError::internal(format!("{}: {err}", out.display())))?;
    let mut report = EasyReport::default();
    for category in &categories {
        cx.check_cancelled()?;
        let build = |source: &ClassicSource| -> Result<EasyFile, AppError> {
            let mut node = EasyNode::new(category.clone());
            if top_level(source)?.iter().any(|c| c == category) {
                node.children = Builder {
                    source,
                    pixels: opts.pixels,
                    cx,
                }
                .dir(category)?;
            }
            Ok(EasyFile::new(category.clone(), category.clone(), node))
        };
        let new_file = build(&new_source)?;
        let old_file = build(&old_source)?;
        easy_compare_files(&new_file, &old_file, out, &mut report, &easy, clock, None)
            .map_err(|err| AppError::internal(err.to_string()))?;
    }
    cx.check_cancelled()?;
    std::fs::write(
        out.join("index.html"),
        report.index_document(0, 0).as_bytes(),
    )
    .map_err(|err| AppError::internal(format!("index.html: {err}")))?;
    if categories.is_empty() {
        // 페이지가 없어도 index 가 가리키는 스타일 시트는 둔다.
        std::fs::write(
            out.join("style.css"),
            wz_diff::easy_compare::style_sheet(&easy),
        )
        .map_err(|err| AppError::internal(format!("style.css: {err}")))?;
    }
    Ok(report
        .pages
        .iter()
        .map(|page| EasyComparePage {
            kind: page.kind.clone(),
            file: page
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            changed: page.changed,
            added: page.added,
            removed: page.removed,
        })
        .collect())
}

/// 맨 위 분류(폴더) 이름.
fn top_level(source: &ClassicSource) -> Result<Vec<String>, AppError> {
    Ok(list_items(source, "")?
        .into_iter()
        .filter(|item| item.kind == "dir")
        .map(|item| item.name)
        .collect())
}

/// 새 쪽 순서에 옛 쪽에만 있는 분류를 뒤에 붙인다.
fn categories(new: &ClassicSource, old: &ClassicSource) -> Result<Vec<String>, AppError> {
    let mut out = top_level(new)?;
    for name in top_level(old)? {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    Ok(out)
}

struct Builder<'a> {
    source: &'a ClassicSource,
    pixels: bool,
    cx: &'a OpContext,
}

impl Builder<'_> {
    /// 폴더(또는 프리팹·열쇠 밖 마디) 아래 항목들.
    fn dir(&self, path: &str) -> Result<Vec<EasyNode>, AppError> {
        self.cx.check_cancelled()?;
        let mut out = Vec::new();
        for item in list_items(self.source, path)? {
            if TEXTURE_DIRS.contains(&item.name.as_str()) {
                continue;
            }
            let child_path = if path.is_empty() {
                item.name.clone()
            } else {
                format!("{path}/{}", item.name)
            };
            out.push(self.item(&child_path, item)?);
        }
        Ok(out)
    }

    fn item(&self, path: &str, item: UnityListItem) -> Result<EasyNode, AppError> {
        Ok(match item.kind.as_str() {
            "dir" => EasyNode {
                children: self.dir(path)?,
                ..EasyNode::new(item.name)
            },
            "image" | "prefab" => {
                let root = match (item.kind.as_str(), item.class_id) {
                    ("prefab", _) => self.asset_root(path, &item.name)?,
                    (_, Some(wz_unity::objects::class_id::MONO_BEHAVIOUR)) => {
                        self.wzjs_root(path, &item.name)?
                    }
                    (_, Some(wz_unity::objects::class_id::TEXT_ASSET)) => {
                        self.text_root(path, &item.name)?
                    }
                    _ => self.sound_root(path, &item.name)?,
                };
                image_entry(item.name, root)
            }
            // 프리팹 안 마디(설명 줄·캔버스).
            "info" => EasyNode {
                value: Some(EasyValue::Value(text(item.fields.join("\n")))),
                children: self.dir(path)?,
                ..EasyNode::new(item.name)
            },
            "canvas" => EasyNode {
                value: Some(EasyValue::Value(text(self.canvas(path)?))),
                ..EasyNode::new(item.name)
            },
            _ => EasyNode::new(item.name),
        })
    }

    /// 프리팹 트리(원본 `UnityPrefabNodeInfo`).
    fn asset_root(&self, path: &str, name: &str) -> Result<Option<EasyNode>, AppError> {
        Ok(Some(EasyNode {
            children: self.dir(path)?,
            ..EasyNode::new(name)
        }))
    }

    /// WZJS 이미지. 읽지 못하면 원본처럼 안 트리 없이 다름으로 센다.
    fn wzjs_root(&self, path: &str, name: &str) -> Result<Option<EasyNode>, AppError> {
        self.cx.check_cancelled()?;
        let Ok(tree) = self.source.tree(path) else {
            return Ok(None);
        };
        let mut root = self.wzjs(&tree, path)?;
        root.name = name.to_owned();
        Ok(Some(root))
    }

    fn wzjs(&self, node: &WzjsNode, path: &str) -> Result<EasyNode, AppError> {
        let value = match &node.value {
            WzjsValue::SubTree => None,
            WzjsValue::Canvas => Some(text(self.canvas(path)?)),
            WzjsValue::U8(v) => Some(NodeValue::Int(i32::from(*v))),
            WzjsValue::U16(v) => Some(NodeValue::Int(i32::from(*v))),
            WzjsValue::Int(v) => Some(NodeValue::Int(*v)),
            WzjsValue::Long(v) => Some(NodeValue::Long(*v)),
            WzjsValue::Float(v) => Some(NodeValue::Float(*v)),
            WzjsValue::Double(v) => Some(NodeValue::Double(*v)),
            WzjsValue::String(v) => Some(NodeValue::Str(v.as_str().into())),
            WzjsValue::Uol(v) => Some(NodeValue::Uol(v.as_str().into())),
            WzjsValue::Vector(x, y) => {
                Some(NodeValue::Vector(super::unity_ws::round_vector(*x, *y)))
            }
        };
        let mut children = Vec::with_capacity(node.children.len());
        for child in &node.children {
            children.push(self.wzjs(child, &format!("{path}/{}", child.name))?);
        }
        Ok(EasyNode {
            value: value.map(EasyValue::Value),
            children,
            ..EasyNode::new(node.name.clone())
        })
    }

    /// TextAsset 은 본문 한 마디.
    fn text_root(&self, path: &str, name: &str) -> Result<Option<EasyNode>, AppError> {
        let Ok(asset) = self.source.read_text_asset(path) else {
            return Ok(None);
        };
        let body = String::from_utf8_lossy(&asset.script).into_owned();
        Ok(Some(EasyNode {
            children: vec![EasyNode::with_value("text", EasyValue::Value(text(body)))],
            ..EasyNode::new(name)
        }))
    }

    /// 소리 묶음은 조각마다 한 마디(원본 `UnityAudioClipInfo` 비교 필드).
    fn sound_root(&self, path: &str, name: &str) -> Result<Option<EasyNode>, AppError> {
        let Ok(Some(clips)) = self.source.sound_clips(path) else {
            return Ok(None);
        };
        Ok(Some(EasyNode {
            children: clips
                .into_iter()
                .map(|clip| {
                    let value = format!(
                        "Sound {}ch {}Hz {}ms (자원 {} +{}B)",
                        clip.channels,
                        clip.frequency,
                        clip.duration_ms,
                        clip.resource_offset,
                        clip.resource_size
                    );
                    EasyNode::with_value(clip.name, EasyValue::Value(text(value)))
                })
                .collect(),
            ..EasyNode::new(name)
        }))
    }

    /// 캔버스의 비교 값. 기본은 지역판 목록, `pixels` 면 크기와 픽셀 해시.
    fn canvas(&self, path: &str) -> Result<String, AppError> {
        if !self.pixels {
            let regions = super::unity_regions(self.source, path);
            return Ok(format!("Canvas [{}]", regions.join(",")));
        }
        self.cx.check_cancelled()?;
        Ok(match super::unity_rgba(self.source, path, None) {
            Ok(Some(image)) => format!(
                "Canvas {}x{} #{:016x}",
                image.width,
                image.height,
                fnv1a(&image.rgba)
            ),
            Ok(None) => "Canvas (그림 없음)".to_owned(),
            Err(_) => "Canvas (읽지 못함)".to_owned(),
        })
    }
}

fn text(value: impl Into<Arc<str>>) -> NodeValue {
    NodeValue::Str(value.into())
}

/// 이미지 항목. 같은지는 옮긴 트리의 지문으로 먼저 본다(원본 `UnityEntryPayloadEquals`·
/// `HasSameSpriteReferences` 와 같은 자리). 트리를 읽지 못하면 다름으로 센다.
fn image_entry(name: String, root: Option<EasyNode>) -> EasyNode {
    let (size, checksum) = match &root {
        Some(root) => {
            let mut hash = Fnv::default();
            fingerprint(root, &mut hash);
            (hash.len as i64, hash.finish() as i32)
        }
        // 읽지 못한 쪽은 다른 쪽과 같아지지 않게 한다.
        None => (-1, 0),
    };
    EasyNode {
        value: Some(EasyValue::Image { size, checksum }),
        image_root: root.map(Box::new),
        ..EasyNode::new(name)
    }
}

fn fingerprint(node: &EasyNode, hash: &mut Fnv) {
    hash.write(node.name.as_bytes());
    hash.write(&[0]);
    if let Some(value) = &node.value {
        hash.write(format!("{value:?}").as_bytes());
    }
    hash.write(&[1]);
    for child in &node.children {
        fingerprint(child, hash);
    }
    hash.write(&[2]);
}

#[derive(Default)]
struct Fnv {
    state: u64,
    len: u64,
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        if self.len == 0 && self.state == 0 {
            self.state = 0xcbf2_9ce4_8422_2325;
        }
        for &b in bytes {
            self.state ^= u64::from(b);
            self.state = self.state.wrapping_mul(0x0100_0000_01b3);
        }
        self.len += bytes.len() as u64;
    }

    fn finish(&self) -> u64 {
        self.state ^ (self.state >> 32)
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = Fnv::default();
    hash.write(bytes);
    hash.state
}

/// `unity.easy_compare`: 두 Classic World 폴더의 EasyComparer HTML 보고서.
#[derive(Debug)]
pub struct UnityEasyCompare;

impl Operation for UnityEasyCompare {
    const NAME: &'static str = "unity.easy_compare";
    type Input = UnityEasyCompareInput;
    type Output = UnityEasyCompareOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "두 Classic World(Unity) 폴더의 EasyComparer HTML 보고서(index·style·분류 페이지). 구조화 차이는 unity.compare",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: UnityEasyCompareInput,
        cx: &OpContext,
    ) -> Result<UnityEasyCompareOutput, AppError> {
        let scratch = super::easy::Scratch::new()?;
        // `archive.easy_compare` 처럼 보고서 시각은 두 폴더 중 늦은 수정 시각(UTC)이다.
        let modified = [&input.old, &input.new]
            .iter()
            .filter_map(|path| std::fs::metadata(path).and_then(|m| m.modified()).ok())
            .max()
            .unwrap_or(std::time::UNIX_EPOCH);
        let pages = unity_easy_compare(
            engine,
            Path::new(&input.old),
            Path::new(&input.new),
            scratch.path(),
            &wz_diff::FixedClock::at(modified),
            &UnityEasyOptions {
                pixels: input.pixels,
                output_added_img: input.output_added_img,
                output_removed_img: input.output_removed_img,
            },
            cx,
        )?;
        let mut names = vec!["index.html".to_owned(), "style.css".to_owned()];
        names.extend(pages.iter().map(|page| page.file.clone()));
        let files = names
            .into_iter()
            .map(|name| {
                cx.check_cancelled()?;
                let bytes = std::fs::read(scratch.path().join(&name))
                    .map_err(|err| AppError::internal(format!("{name}: {err}")))?;
                let (mime, ext) = if name.ends_with(".css") {
                    ("text/css", "css")
                } else {
                    ("text/html", "html")
                };
                Ok(EasyCompareFile {
                    content: cx.artifacts().store(&bytes, mime, ext)?,
                    name,
                })
            })
            .collect::<Result<Vec<_>, AppError>>()?;
        Ok(UnityEasyCompareOutput { pages, files })
    }
}
