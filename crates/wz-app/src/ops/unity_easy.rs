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
    /// 바뀐 행에서 툴팁 ID 를 모을 종류(원본 "툴팁 출력", 예: `["all"]`). 모은 ID 는 출력의
    /// `tooltip_ids`. 툴팁 그림은 아직 그리지 않는다.
    #[serde(default)]
    pub tooltips: Vec<super::TooltipKindName>,
    /// `String` 아래 언어 폴더(원본 `UnityTooltipLanguage`, 예: `KR`). 없거나 그 폴더가 없으면 쪽마다
    /// 첫 언어 폴더를 쓴다.
    #[serde(default)]
    pub tooltip_language: Option<String>,
}

/// `unity.easy_compare` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnityEasyCompareOutput {
    /// 분류 페이지 집계(`Character.html` …).
    pub pages: Vec<EasyComparePage>,
    /// 모은 툴팁 ID(`tooltips` 를 주었을 때).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip_ids: Option<super::EasyTooltipIds>,
    /// `index.html`·`style.css`, 그다음 분류 페이지. 같은 폴더에 두면 서로 링크된다.
    pub files: Vec<EasyCompareFile>,
}

/// [`unity_easy_compare`] 옵션.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnityEasyOptions {
    pub pixels: bool,
    pub output_added_img: bool,
    pub output_removed_img: bool,
    /// 툴팁 ID 를 모을 종류.
    pub tooltips: wz_diff::TooltipKinds,
    /// `String` 아래 언어 폴더(원본 `UnityTooltipLanguage`).
    pub tooltip_language: Option<String>,
}

/// [`unity_easy_compare`] 결과.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnityEasySummary {
    /// 분류 페이지 집계.
    pub pages: Vec<EasyComparePage>,
    /// 모은 툴팁 ID(`tooltips` 를 켰을 때).
    pub tooltip_ids: Option<super::EasyTooltipIds>,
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
) -> Result<UnityEasySummary, AppError> {
    let old_source = engine.unity_source_with(old, cx)?;
    let new_source = engine.unity_source_with(new, cx)?;
    let categories = categories(&new_source, &old_source)?;
    let tooltips = if opts.tooltips.any() {
        let language =
            |source: &ClassicSource| tooltip_language(source, opts.tooltip_language.as_deref());
        Some(wz_diff::TooltipOptions {
            kinds: opts.tooltips,
            unity_languages: Some(wz_diff::NewOld {
                new: language(&new_source)?,
                old: language(&old_source)?,
            }),
            wz_parents: Default::default(),
        })
    } else {
        None
    };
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
        tooltips,
        ..EasyOptions::default()
    };
    std::fs::create_dir_all(out)
        .map_err(|err| AppError::internal(format!("{}: {err}", out.display())))?;
    let mut report = EasyReport::default();
    for category in &categories {
        cx.check_cancelled()?;
        let build = |source: &ClassicSource, side: i32| -> Result<EasyFile, AppError> {
            let mut node = EasyNode::new(category.clone());
            if top_level(source)?.iter().any(|c| c == category) {
                node.children = Builder {
                    source,
                    pixels: opts.pixels,
                    side,
                    cx,
                }
                .dir(category)?;
            }
            Ok(EasyFile::new(category.clone(), category.clone(), node))
        };
        let new_file = build(&new_source, 1)?;
        let old_file = build(&old_source, 0)?;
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
    let pages = report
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
        .collect();
    Ok(UnityEasySummary {
        pages,
        tooltip_ids: easy
            .tooltips
            .is_some()
            .then(|| super::EasyTooltipIds::from(report.tooltip_ids)),
    })
}

/// 원본 `GetUnityTooltipLanguage`: `String` 아래 이미지를 담은 폴더 중 `preferred`(대소문자 무시),
/// 없으면 첫 폴더. 그런 폴더가 없으면 `None`(정규식은 `String\` 바로 아래를 본다).
fn tooltip_language(
    source: &ClassicSource,
    preferred: Option<&str>,
) -> Result<Option<String>, AppError> {
    if !top_level(source)?.iter().any(|c| c == "String") {
        return Ok(None);
    }
    let mut languages = Vec::new();
    for item in list_items(source, "String")? {
        if item.kind != "dir" {
            continue;
        }
        let path = format!("String/{}", item.name);
        if list_items(source, &path)?.iter().any(|c| c.kind == "image") {
            languages.push(item.name);
        }
    }
    Ok(preferred
        .and_then(|p| languages.iter().find(|l| l.eq_ignore_ascii_case(p)))
        .or_else(|| languages.first())
        .cloned())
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
    /// 옛 쪽 0, 새 쪽 1. 읽지 못한 이미지의 지문에 넣어 두 쪽이 같아지지 않게 한다.
    side: i32,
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
        // 짝짓기 열쇠는 여기 한곳에서 단다. 폴더가 아닌 카탈로그 항목(프리팹, 이미지와 그 안의 raw·소리
        // 가지 모두)은 원래 카탈로그 열쇠로 짝짓는다. 표시 이름(`.img` 를 붙임)으로 짝지으면 옛 쪽의
        // `Mob`·`Mob.img` 중 `Mob` 만 빠졌을 때 새 `Mob.img` 를 옛 `Mob` 과 잘못 짝짓는다. 열쇠는 같은
        // 이름의 폴더(`Mob/Other` 의 `Mob`)와도 겹치지 않는다([`catalog_key`]).
        let key = item_match_key(&item.kind, &item.name);
        let mut node = self.item_node(path, item)?;
        node.match_key = key;
        Ok(node)
    }

    fn item_node(&self, path: &str, item: UnityListItem) -> Result<EasyNode, AppError> {
        Ok(match item.kind.as_str() {
            "dir" => EasyNode {
                children: self.dir(path)?,
                ..EasyNode::new(item.name)
            },
            "prefab" => {
                let root = self.asset_root(path, &item.name)?;
                image_entry(item.name, Ok(root), self.side)
            }
            "image" => {
                // 원본 `WzjsNodeBuilder` 는 WZJS·TextAsset 이미지 이름에 `.img` 를 붙인다(툴팁 정규식도
                // `Mob.img` 를 기대한다). 읽기는 카탈로그 열쇠(`path`)로 한다.
                let wz_image = matches!(
                    item.class_id,
                    Some(
                        wz_unity::objects::class_id::MONO_BEHAVIOUR
                            | wz_unity::objects::class_id::TEXT_ASSET
                    )
                );
                let has_img = item
                    .name
                    .get(item.name.len().saturating_sub(4)..)
                    .is_some_and(|tail| tail.eq_ignore_ascii_case(".img"));
                let name = if wz_image && !has_img {
                    format!("{}.img", item.name)
                } else {
                    item.name.clone()
                };
                // 지문에 섞는 내용 종류. JSON TextAsset 과 본문 TextAsset 은 트리 모양이 같을 수
                // 있어(`{"(본문)": "x"}` 와 `x`) 종류로도 가른다.
                let mut kind = ContentKind::Tree;
                let content = match item.class_id {
                    Some(wz_unity::objects::class_id::MONO_BEHAVIOUR) => {
                        self.wzjs_root(path, &name)?.map(Some)
                    }
                    Some(wz_unity::objects::class_id::TEXT_ASSET) => {
                        self.text_root(path, &name)?.map(|(root, text_kind)| {
                            kind = text_kind;
                            Some(root)
                        })
                    }
                    _ => Ok(None),
                };
                // 같은 열쇠의 소리 묶음은 항목 종류와 따로 본다(`unity.compare` 의 `compare_key`).
                let has_group = self.source.catalog().sound.group(path).is_some();
                let root = match (content, has_group) {
                    (Err(err), _) => Err(err),
                    (Ok(Some(mut root)), true) => self.sound_clips(path).map(|clips| {
                        root.children.push(EasyNode {
                            children: clips,
                            ..EasyNode::new(SOUND_CHILD)
                        });
                        root
                    }),
                    (Ok(Some(root)), false) => Ok(root),
                    (Ok(None), true) => self.sound_clips(path).map(|clips| EasyNode {
                        children: clips,
                        ..EasyNode::new(item.name.clone())
                    }),
                    (Ok(None), false) => {
                        return Ok(self.raw_entry(path, item.name));
                    }
                };
                image_entry_of(name, root, self.side, kind)
            }
            // 프리팹 안 마디(설명 줄·캔버스).
            "info" => EasyNode {
                value: Some(EasyValue::Value(text(item.fields.join("\n")))),
                children: self.dir(path)?,
                ..EasyNode::new(item.name)
            },
            // 프리팹의 Sprite 는 아래에 원본 Texture2D 를 단다. 잘린 지역 밖 픽셀이 바뀐 것도
            // 보이게 그 아래까지 내려간다.
            "canvas" => EasyNode {
                value: Some(EasyValue::Value(text(self.canvas(path)?))),
                children: if item.children.unwrap_or(0) > 0 {
                    self.dir(path)?
                } else {
                    Vec::new()
                },
                ..EasyNode::new(item.name)
            },
            _ => EasyNode::new(item.name),
        })
    }

    /// 프리팹 트리(원본 `UnityPrefabNodeInfo`).
    fn asset_root(&self, path: &str, name: &str) -> Result<EasyNode, AppError> {
        Ok(EasyNode {
            children: self.dir(path)?,
            ..EasyNode::new(name)
        })
    }

    /// WZJS 이미지. 읽지 못하면 안쪽 `Err` 로 그 까닭을 돌려준다(다름으로 센다).
    fn wzjs_root(&self, path: &str, name: &str) -> Result<Result<EasyNode, String>, AppError> {
        self.cx.check_cancelled()?;
        let tree = match self.source.tree(path) {
            Ok(tree) => tree,
            Err(err) => return Ok(Err(err.to_string())),
        };
        let mut root = self.wzjs(&tree, path)?;
        root.name = name.to_owned();
        Ok(Ok(root))
    }

    /// 묶음에도 WZJS 에도 들지 않은 항목(따로 둔 AudioClip 등)은 본문 바이트로 비교한다
    /// (`unity.compare` 의 `compare_bytes`).
    fn raw_entry(&self, path: &str, name: String) -> EasyNode {
        let bytes = self
            .source
            .catalog()
            .entries
            .get(path)
            .ok_or_else(|| format!("항목이 없다: {path}"))
            .and_then(|loc| self.source.read_entry(loc).map_err(|err| err.to_string()));
        match bytes {
            Ok(bytes) => {
                let mut hash = Fnv::default();
                hash.write(&bytes);
                EasyNode {
                    value: Some(EasyValue::Image {
                        size: hash.len as i64,
                        checksum: hash.finish() as i32,
                    }),
                    ..EasyNode::new(name)
                }
            }
            Err(err) => image_entry(name, Err(err), self.side),
        }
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
        // 같은 이름의 형제는 첫 것만(가상 경로·`EasyNode::child` 가 닿는 마디와 같게).
        let mut seen = std::collections::HashSet::new();
        let mut children = Vec::with_capacity(node.children.len());
        for child in &node.children {
            if !seen.insert(child.name.as_str()) {
                continue;
            }
            children.push(self.wzjs(child, &format!("{path}/{}", child.name))?);
        }
        Ok(EasyNode {
            value: value.map(EasyValue::Value),
            children,
            ..EasyNode::new(node.name.clone())
        })
    }

    /// TextAsset 은 JSON 이면 원본 `UnityJson.Populate` 처럼 속성 트리, 아니면 본문 한 마디.
    fn text_root(
        &self,
        path: &str,
        name: &str,
    ) -> Result<Result<(EasyNode, ContentKind), String>, AppError> {
        let asset = match self.source.read_text_asset(path) {
            Ok(asset) => asset,
            Err(err) => return Ok(Err(err.to_string())),
        };
        if let Ok(tree) = wz_unity::classic::json::parse(name, &asset.script) {
            return Ok(Ok((json_node(&tree), ContentKind::Json)));
        }
        // UTF-8 이 아닌 본문은 잃는 글자가 생기므로 바이트 지문을 붙여 비교한다.
        let body = match std::str::from_utf8(&asset.script) {
            Ok(body) => body.to_owned(),
            Err(_) => format!(
                "{}\n[바이트 {} #{:016x}]",
                String::from_utf8_lossy(&asset.script),
                asset.script.len(),
                fnv1a(&asset.script)
            ),
        };
        Ok(Ok((
            EasyNode {
                children: vec![EasyNode::with_value(
                    TEXT_BODY,
                    EasyValue::Value(text(body)),
                )],
                ..EasyNode::new(name)
            },
            ContentKind::Text,
        )))
    }

    /// 소리 묶음은 조각마다 한 마디(원본 `UnityAudioClipInfo` 비교 필드). 길이는 원본처럼
    /// 반올림 전 `Length` 를 비교 값에 넣는다(밀리초는 보기용).
    fn sound_clips(&self, path: &str) -> Result<Vec<EasyNode>, String> {
        let clips = self
            .source
            .sound_clips(path)
            .map_err(|err| err.to_string())?
            .unwrap_or_default();
        Ok(clips
            .into_iter()
            .map(|clip| {
                let value = format!(
                    "Sound {}ch {}Hz {}s ({}ms) (자원 {} +{}B)",
                    clip.channels,
                    clip.frequency,
                    clip.length,
                    clip.duration_ms,
                    clip.resource_offset,
                    clip.resource_size
                );
                EasyNode::with_value(clip.name, EasyValue::Value(text(value)))
            })
            .collect())
    }

    /// 캔버스의 비교 값. 기본은 지역판 목록, `pixels` 면 지역판마다 크기와 픽셀 해시까지
    /// (`unity.compare` 의 `diff_canvas` 처럼 모든 지역판).
    fn canvas(&self, path: &str) -> Result<String, AppError> {
        let regions = super::unity_regions(self.source, path);
        let mut value = format!("Canvas [{}]", regions.join(","));
        if !self.pixels {
            return Ok(value);
        }
        let targets: Vec<Option<&str>> = if regions.is_empty() {
            vec![None]
        } else {
            regions.iter().map(|r| Some(r.as_str())).collect()
        };
        for region in targets {
            self.cx.check_cancelled()?;
            let label = region.unwrap_or("-");
            let shown = match super::unity_rgba(self.source, path, region) {
                Ok(Some(image)) => format!(
                    "{}x{}#{:016x}",
                    image.width,
                    image.height,
                    fnv1a(&image.rgba)
                ),
                Ok(None) => "(그림 없음)".to_owned(),
                Err(err) => format!("(읽지 못함: {err})"),
            };
            value.push_str(&format!(" {label}:{shown}"));
        }
        Ok(value)
    }
}

/// JSON 마디. 같은 이름의 형제는 첫 것만(WZJS 마디와 같게).
fn json_node(node: &wz_unity::classic::json::JsonNode) -> EasyNode {
    use wz_unity::classic::json::JsonValue;
    let value = node.value.as_ref().map(|value| {
        EasyValue::Value(match value {
            JsonValue::Str(v) => text(v.as_str()),
            JsonValue::Int(v) => NodeValue::Int(*v),
            JsonValue::Long(v) => NodeValue::Long(*v),
            JsonValue::Double(v) => NodeValue::Double(*v),
        })
    });
    let mut seen = std::collections::HashSet::new();
    EasyNode {
        value,
        children: node
            .children
            .iter()
            .filter(|child| seen.insert(child.name.as_str()))
            .map(json_node)
            .collect(),
        ..EasyNode::new(node.name.clone())
    }
}

fn text(value: impl Into<Arc<str>>) -> NodeValue {
    NodeValue::Str(value.into())
}

/// 뿌리에 있던 값을 담는 마디 이름.
const ROOT_VALUE: &str = "(뿌리 값)";

/// 카탈로그 항목의 짝짓기 열쇠. 폴더 안 항목(프리팹·이미지)만 열쇠를 받고, 폴더와 프리팹 안
/// 마디(`info`·`canvas`)는 이름으로 짝짓는다.
fn item_match_key(kind: &str, name: &str) -> Option<String> {
    matches!(kind, "prefab" | "image").then(|| catalog_key(name))
}

/// 폴더가 아닌 카탈로그 항목(이미지·프리팹)의 짝짓기 열쇠: 카탈로그 이름 + 이름에 들 수 없는 글자.
/// 같은 카탈로그 이름의 폴더(`Mob/Other` 의 `Mob`, 열쇠는 이름 그대로)와 겹치지 않는다.
fn catalog_key(catalog_name: &str) -> String {
    format!("{catalog_name}\u{0}")
}

/// 같은 열쇠에 WZJS 와 소리 묶음이 함께 있을 때 조각들을 담는 마디.
const SOUND_CHILD: &str = "_AudioClip";

/// JSON 이 아닌 TextAsset 본문을 담는 마디.
const TEXT_BODY: &str = "(본문)";

/// 이미지 내용의 종류(지문에 섞는다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContentKind {
    /// WZJS·프리팹 등 트리.
    Tree,
    /// JSON TextAsset.
    Json,
    /// JSON 이 아닌 TextAsset 본문.
    Text,
}

/// 이미지 항목. 같은지는 옮긴 트리의 지문으로 먼저 본다(원본 `UnityEntryPayloadEquals`·
/// `HasSameSpriteReferences` 와 같은 자리). 읽지 못한 이미지는 쪽마다 다른 지문을 줘서
/// 두 쪽 다 못 읽어도 같음으로 세지 않고(`unity.compare` 가 오류를 바뀜으로 내듯),
/// 까닭은 안 트리에 한 마디로 보인다. 트리 내용(WZJS·프리팹)이다.
fn image_entry(name: String, root: Result<EasyNode, String>, side: i32) -> EasyNode {
    image_entry_of(name, root, side, ContentKind::Tree)
}

/// [`image_entry`] 와 같되 내용 종류(TextAsset JSON·본문)를 지문에 섞는다.
fn image_entry_of(
    name: String,
    root: Result<EasyNode, String>,
    side: i32,
    kind: ContentKind,
) -> EasyNode {
    let (value, root) = match root {
        Ok(mut root) => {
            // 상세 표(`easy_compare_files`)는 뿌리의 자식부터 비교하므로, 뿌리에 값이 있으면
            // 자식 마디로 내려 지문과 상세 표가 같은 것을 보게 한다.
            let had_root_value = root.value.is_some();
            if let Some(value) = root.value.take() {
                root.children.insert(
                    0,
                    EasyNode {
                        value: Some(value),
                        ..EasyNode::new(ROOT_VALUE)
                    },
                );
            }
            let mut hash = Fnv::default();
            match kind {
                ContentKind::Tree => {}
                ContentKind::Json => hash.write(b"json\0"),
                ContentKind::Text => hash.write(b"text\0"),
            }
            // 뿌리 값을 내린 `(뿌리 값)` 마디와 그 이름의 진짜 속성(`1` 과 `{"(뿌리 값)": 1}`)을 가른다.
            if had_root_value {
                hash.write(b"root-value\0");
            }
            fingerprint(&root, &mut hash);
            let value = EasyValue::Image {
                size: hash.len as i64,
                checksum: hash.finish() as i32,
            };
            (value, root)
        }
        Err(err) => {
            let root = EasyNode {
                children: vec![EasyNode::with_value(
                    "(읽지 못함)",
                    EasyValue::Value(text(err)),
                )],
                ..EasyNode::new(name.clone())
            };
            (
                EasyValue::Image {
                    size: -1,
                    checksum: side,
                },
                root,
            )
        }
    };
    EasyNode {
        value: Some(value),
        image_root: Some(Box::new(root)),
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
    // 보고서는 자식을 이름으로 맞추므로(`compare_nodes`) 순서만 바뀐 것은 같게 센다.
    let mut children: Vec<&EasyNode> = node.children.iter().collect();
    children.sort_by(|a, b| a.name.cmp(&b.name));
    for child in children {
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
    const FILESYSTEM_FIELDS: &'static [&'static str] = &["old", "new"];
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
        let UnityEasySummary { pages, tooltip_ids } = unity_easy_compare(
            engine,
            Path::new(&input.old),
            Path::new(&input.new),
            scratch.path(),
            &wz_diff::FixedClock::at(modified),
            &UnityEasyOptions {
                pixels: input.pixels,
                output_added_img: input.output_added_img,
                output_removed_img: input.output_removed_img,
                tooltips: super::tooltip_kinds(&input.tooltips),
                tooltip_language: input.tooltip_language,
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
        Ok(UnityEasyCompareOutput {
            pages,
            tooltip_ids,
            files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 카탈로그 이름이 같은 폴더와 이미지(`String/KR/Mob/…` 의 `Mob`, `String/KR/Mob`)는 짝짓지 않는다.
    /// 옛 쪽의 폴더만 빠지면 그대로인 이미지는 변경이 아니다(#208 리뷰).
    #[test]
    fn folders_and_images_with_one_catalog_name_never_pair() {
        // 폴더가 아닌 항목은 종류와 상관없이 같은 열쇠를 받고, 폴더는 받지 않는다. raw·소리 가지도
        // `"image"` 종류라 `Builder::item` 이 모든 가지 뒤에서 이 열쇠를 단다.
        for kind in ["image", "prefab"] {
            assert_eq!(item_match_key(kind, "Mob"), Some(catalog_key("Mob")));
        }
        for kind in ["dir", "info", "canvas"] {
            assert_eq!(item_match_key(kind, "Mob"), None);
        }
        let image = |v: i32| {
            let mut node = EasyNode::with_value("Mob", EasyValue::Value(NodeValue::Int(v)));
            node.match_key = item_match_key("image", "Mob");
            node
        };
        let mut folder = EasyNode::new("Mob");
        folder.children.push(EasyNode::with_value(
            "Other",
            EasyValue::Value(NodeValue::Int(9)),
        ));
        let mut old = EasyNode::new("KR");
        old.children = vec![folder, image(1)];
        let mut new = EasyNode::new("KR");
        new.children = vec![image(1)];
        let diffs =
            wz_diff::easy_compare::compare_nodes(&new, &old, wz_diff::PngComparison::default());
        assert!(
            diffs
                .iter()
                .all(|d| d.diff_type == wz_diff::easy_compare::EasyDiffType::Remove),
            "{diffs:?}"
        );
        assert!(!diffs.is_empty());
    }

    /// 본문 `x` 와 JSON `{"(본문)": "x"}` 처럼 트리가 같아도 내용 종류가 다르면 바뀐 이미지다.
    #[test]
    fn text_and_json_bodies_with_the_same_tree_differ() {
        let tree = || EasyNode {
            children: vec![EasyNode::with_value(TEXT_BODY, EasyValue::Value(text("x")))],
            ..EasyNode::new("a.img")
        };
        let json = image_entry_of("a.img".into(), Ok(tree()), 0, ContentKind::Json);
        let raw = image_entry_of("a.img".into(), Ok(tree()), 1, ContentKind::Text);
        assert_ne!(json.value, raw.value);
        let again = image_entry_of("a.img".into(), Ok(tree()), 1, ContentKind::Json);
        assert_eq!(json.value, again.value);

        // 뿌리 값 `1` 과 `{"(뿌리 값)": 1}` 도 다른 이미지다.
        let scalar = EasyNode {
            value: Some(EasyValue::Value(NodeValue::Int(1))),
            ..EasyNode::new("a.img")
        };
        let property = EasyNode {
            children: vec![EasyNode::with_value(
                ROOT_VALUE,
                EasyValue::Value(NodeValue::Int(1)),
            )],
            ..EasyNode::new("a.img")
        };
        let scalar = image_entry_of("a.img".into(), Ok(scalar), 0, ContentKind::Json);
        let property = image_entry_of("a.img".into(), Ok(property), 1, ContentKind::Json);
        assert_ne!(scalar.value, property.value);
    }

    #[test]
    fn sibling_order_alone_does_not_change_the_fingerprint() {
        let leaf =
            |name: &str, v: i32| EasyNode::with_value(name, EasyValue::Value(NodeValue::Int(v)));
        let tree = |children| EasyNode {
            children,
            ..EasyNode::new("a.img")
        };
        let a = image_entry(
            "a.img".into(),
            Ok(tree(vec![leaf("x", 1), leaf("y", 2)])),
            0,
        );
        let b = image_entry(
            "a.img".into(),
            Ok(tree(vec![leaf("y", 2), leaf("x", 1)])),
            1,
        );
        assert_eq!(a.value, b.value);
        let c = image_entry(
            "a.img".into(),
            Ok(tree(vec![leaf("y", 3), leaf("x", 1)])),
            1,
        );
        assert_ne!(a.value, c.value);
    }

    #[test]
    fn root_values_move_into_a_child_the_detail_table_compares() {
        let root = |v: i32| EasyNode {
            value: Some(EasyValue::Value(NodeValue::Int(v))),
            ..EasyNode::new("a.img")
        };
        let a = image_entry("a.img".into(), Ok(root(1)), 0);
        let b = image_entry("a.img".into(), Ok(root(2)), 1);
        assert_ne!(a.value, b.value);
        let inner = a.image_root.unwrap();
        assert!(inner.value.is_none());
        assert_eq!(inner.children[0].name, ROOT_VALUE);
    }

    #[test]
    fn unreadable_images_never_compare_equal() {
        let old = image_entry("a.img".into(), Err("깨짐".into()), 0);
        let new = image_entry("a.img".into(), Err("깨짐".into()), 1);
        assert_ne!(old.value, new.value);
        // 까닭은 안 트리에 보인다.
        let root = new.image_root.unwrap();
        assert_eq!(root.children[0].name, "(읽지 못함)");
    }
}
