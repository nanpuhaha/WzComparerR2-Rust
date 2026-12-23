//! `unity.*` — 메이플스토리 월드 Classic World(Unity) 데이터 읽기(#105, #151).
//!
//! 원본 UnityLib 의 `ClassicWzSource` 를 [`wz_unity::classic::ClassicSource`] 로 옮긴 것을
//! 쓴다. 논리 경로는 `.img` 앞까지가 폴더, 이미지 열쇠 뒤는 WZJS 트리다
//! (`Character/00002000.img/stand1/0/body`).

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_unity::classic::{ClientInfo, ListEntry};

/// 연 Classic World 폴더. GUI 가 wz-unity 에 직접 기대지 않도록 다시 내보낸다.
pub use wz_unity::classic::ClassicSource as UnitySource;
use wz_unity::classic::ClassicSource;
use wz_unity::wzjs::{WzjsNode, WzjsValue};

use crate::{
    AppError, Artifact, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces,
};

/// 한 번에 내보내는 WZJS 마디 수 상한.
pub const MAX_DUMP_NODES: usize = 20_000;
/// 내보내는 WZJS 깊이 상한. 마디마다 JSON 이 두 겹(객체·`children` 배열) 깊어지므로 serde_json
/// 의 기본 재귀 한도(128)를 넘지 않게 한다(데몬 IPC 가 그 한도로 읽는다).
pub const MAX_DUMP_DEPTH: u32 = 50;

fn open(engine: &Engine, root: &str) -> Result<Arc<ClassicSource>, AppError> {
    engine.unity_source(Path::new(root))
}

fn norm(path: &str) -> String {
    path.trim_matches('/').to_string()
}

// ---------------------------------------------------------------- unity.info

/// `unity.info` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnityRootInput {
    /// Classic World 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa` 이나 번들 폴더도 된다).
    pub root: String,
}

/// 클라이언트 정보.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnityClient {
    pub company_name: Option<String>,
    pub product_name: Option<String>,
    pub version: Option<String>,
    /// "이름 버전".
    pub display_name: Option<String>,
}

/// `unity.info` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnityInfoOutput {
    /// 찾은 번들 폴더.
    pub bundle_dir: String,
    pub client: UnityClient,
    /// `.bundle` 수.
    pub bundles: usize,
    /// 논리 경로 항목(WZJS·TextAsset·소리 등) 수.
    pub entries: usize,
    /// 이미지 수(WZJS·TextAsset·소리 묶음).
    pub images: usize,
    /// 소리 묶음 수.
    pub sound_groups: usize,
    /// 프리팹 수.
    pub prefabs: usize,
    /// 스프라이트시트 열쇠 수.
    pub sprite_sheets: usize,
    /// 스프라이트셋 에셋 수.
    pub sprite_sets: usize,
}

/// `unity.info`: Classic World 폴더를 열어 클라이언트 이름·버전과 색인 크기를 알려 준다.
#[derive(Debug)]
pub struct UnityInfo;

impl Operation for UnityInfo {
    const NAME: &'static str = "unity.info";
    type Input = UnityRootInput;
    type Output = UnityInfoOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary:
                "메이플스토리 월드 Classic World(Unity) 데이터의 클라이언트 이름·버전과 색인 크기",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: UnityRootInput,
        _: &OpContext,
    ) -> Result<UnityInfoOutput, AppError> {
        unity_info(engine, Path::new(&input.root))
    }
}

/// 클라이언트 "이름 버전"(원본 `Wzjs_Structure.ClientVersion` 표시). 없으면 `None`.
#[must_use]
pub fn unity_client_info(source: &ClassicSource) -> Option<String> {
    ClientInfo::resolve(&source.catalog().root_path).display_name()
}

/// `unity.info` 와 `wz unity-info` 가 함께 쓰는 본체(경로를 그대로 받는다).
///
/// # Errors
///
/// 폴더를 열지 못하면 [`AppError`].
pub fn unity_info(engine: &Engine, root: &Path) -> Result<UnityInfoOutput, AppError> {
    let source = engine.unity_source(root)?;
    let catalog = source.catalog();
    let client = ClientInfo::resolve(&catalog.root_path);
    let display_name = client.display_name();
    Ok(UnityInfoOutput {
        bundle_dir: catalog.root_path.display().to_string(),
        client: UnityClient {
            company_name: client.company_name,
            product_name: client.product_name,
            version: client.version,
            display_name,
        },
        bundles: catalog.bundles.len(),
        entries: catalog.entries.len(),
        images: source.image_count(),
        sound_groups: catalog.sound.keys().count(),
        prefabs: catalog.prefabs.len(),
        sprite_sheets: catalog.image.sheets_by_path.len(),
        sprite_sets: catalog.image.set_assets.len(),
    })
}

// ---------------------------------------------------------------- unity.list

/// `unity.list` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnityListInput {
    /// Classic World 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa` 이나 번들 폴더도 된다).
    pub root: String,
    /// 논리 가상 경로. 비우면 맨 위, 이미지(`Character/00002000.img`)나 그 안 마디면 WZJS 자식.
    #[serde(default)]
    pub path: String,
}

/// 목록 한 줄. GUI 가 데몬의 `unity.list` 응답을 다시 읽으므로 역직렬화도 된다.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema, PartialEq)]
pub struct UnityListItem {
    pub name: String,
    /// `dir`(폴더), `image`(이미지), `sound`(소리 조각), 또는 WZJS 마디 종류(`sub`·`canvas`·`int`·`string`·`uol` …).
    pub kind: String,
    /// 이미지면 색인 오브젝트의 Unity 클래스(114 WZJS, 49 TextAsset, 83 소리).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_id: Option<i32>,
    /// WZJS 마디면 자식 수.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<usize>,
    /// 프리팹 GameObject·컴포넌트(`kind` = `info`)의 설명 줄(원본 `UnityPrefabNodeInfo`). WZJS 값
    /// 마디(`int`·`string`·`vector` …)는 `Value: <JSON>` 한 줄.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
}

/// `unity.list` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnityListOutput {
    pub path: String,
    pub items: Vec<UnityListItem>,
}

/// `unity.list`: 논리 폴더나 WZJS 마디의 한 단계 목록.
#[derive(Debug)]
pub struct UnityList;

impl Operation for UnityList {
    const NAME: &'static str = "unity.list";
    type Input = UnityListInput;
    type Output = UnityListOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "Classic World(Unity) 데이터의 논리 폴더나 WZJS 마디 한 단계 목록",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: UnityListInput,
        _: &OpContext,
    ) -> Result<UnityListOutput, AppError> {
        unity_list(engine, Path::new(&input.root), &input.path)
    }
}

/// `unity.list` 와 `wz unity-ls` 가 함께 쓰는 본체(경로를 그대로 받는다).
///
/// # Errors
///
/// 폴더를 열지 못하거나 경로가 없으면 [`AppError`].
pub fn unity_list(engine: &Engine, root: &Path, path: &str) -> Result<UnityListOutput, AppError> {
    let source = engine.unity_source(root)?;
    let path = norm(path);
    let items = list_items(&source, &path)?;
    Ok(UnityListOutput { path, items })
}

/// `unity.list` 의 목록 부분. GUI 도 쓴다.
///
/// # Errors
///
/// 경로가 없거나 WZJS 를 풀지 못하면 [`AppError`].
pub fn list_items(source: &ClassicSource, path: &str) -> Result<Vec<UnityListItem>, AppError> {
    // 원본 `WzjsNodeBuilder` 가 열쇠 밖에 만드는 마디(`_Prefab`·`_SpriteSheet`·`_SpriteSet`).
    if wz_unity::classic::assets::is_asset_path(path) {
        let children = source
            .asset_children(path)
            .map_err(|err| AppError::not_found(err.to_string()))?
            .unwrap_or_default();
        return Ok(children.into_iter().map(asset_item).collect());
    }
    // 소리 묶음(`Sound/Bgm00.img`)은 조각 목록.
    if !source.catalog().entries.contains_key(path) {
        if let Some(group) = source.catalog().sound.group(path) {
            return Ok(group
                .clips
                .keys()
                .map(|name| UnityListItem {
                    name: name.clone(),
                    kind: "sound".into(),
                    class_id: Some(wz_unity::objects::class_id::AUDIO_CLIP),
                    children: None,
                    fields: Vec::new(),
                })
                .collect());
        }
    }
    if let Some((image_key, inner)) = source.catalog().split_image_prefix(path) {
        let node = wzjs_node(source, image_key, inner)?;
        return Ok(node
            .children
            .iter()
            .map(|c| UnityListItem {
                name: c.name.clone(),
                kind: kind_name(&c.value).to_string(),
                class_id: None,
                children: Some(c.children.len()),
                // 값 마디는 값을 한 줄로 싣는다(GUI 상세 영역·에이전트가 따로 읽지 않게).
                fields: value_json(&c.value)
                    .map(|v| vec![format!("Value: {v}")])
                    .unwrap_or_default(),
            })
            .collect());
    }
    let items: Vec<UnityListItem> = source
        .list(path)
        .into_iter()
        .map(|e| match e {
            ListEntry::Directory(name) => UnityListItem {
                name,
                kind: "dir".into(),
                class_id: None,
                children: None,
                fields: Vec::new(),
            },
            ListEntry::Image { name, class_id } => UnityListItem {
                name,
                kind: "image".into(),
                class_id: Some(class_id),
                children: None,
                fields: Vec::new(),
            },
        })
        .collect();
    if items.is_empty() && !path.is_empty() {
        return Err(AppError::not_found(format!("Unity 경로가 없다: {path}")));
    }
    Ok(items)
}

fn asset_item(child: wz_unity::classic::assets::AssetChild) -> UnityListItem {
    use wz_unity::classic::assets::AssetKind;
    let kind = match child.kind {
        AssetKind::Folder => "dir",
        AssetKind::Prefab => "prefab",
        AssetKind::Info(_) => "info",
        AssetKind::Canvas => "canvas",
    };
    UnityListItem {
        name: child.name,
        kind: kind.into(),
        class_id: None,
        children: child.children,
        fields: child.fields,
    }
}

fn wzjs_node(
    source: &ClassicSource,
    image_key: &str,
    inner: &str,
) -> Result<WzjsNodeRef, AppError> {
    let tree = source
        .tree(image_key)
        .map_err(|err| AppError::invalid_input(err.to_string()))?;
    if !inner.is_empty() && tree.find(inner).is_none() {
        return Err(AppError::not_found(format!(
            "WZJS 마디가 없다: {image_key}/{inner}"
        )));
    }
    Ok(WzjsNodeRef {
        tree,
        inner: inner.to_string(),
    })
}

/// 캐시의 트리와 그 안 경로.
struct WzjsNodeRef {
    tree: Arc<WzjsNode>,
    inner: String,
}

impl std::ops::Deref for WzjsNodeRef {
    type Target = WzjsNode;
    fn deref(&self) -> &WzjsNode {
        if self.inner.is_empty() {
            &self.tree
        } else {
            // wzjs_node 가 있는 것을 확인했다.
            self.tree.find(&self.inner).unwrap_or(&self.tree)
        }
    }
}

fn kind_name(value: &WzjsValue) -> &'static str {
    match value {
        WzjsValue::SubTree => "sub",
        WzjsValue::Canvas => "canvas",
        WzjsValue::U8(_) | WzjsValue::U16(_) | WzjsValue::Int(_) => "int",
        WzjsValue::Long(_) => "long",
        WzjsValue::Float(_) => "float",
        WzjsValue::Double(_) => "double",
        WzjsValue::String(_) => "string",
        WzjsValue::Uol(_) => "uol",
        WzjsValue::Vector(..) => "vector",
    }
}

pub(crate) fn value_json(value: &WzjsValue) -> Option<serde_json::Value> {
    use serde_json::json;
    Some(match value {
        WzjsValue::SubTree | WzjsValue::Canvas => return None,
        WzjsValue::U8(v) => json!(v),
        WzjsValue::U16(v) => json!(v),
        WzjsValue::Int(v) => json!(v),
        WzjsValue::Long(v) => json!(v),
        WzjsValue::Float(v) => json!(v),
        WzjsValue::Double(v) => json!(v),
        WzjsValue::String(v) | WzjsValue::Uol(v) => json!(v),
        WzjsValue::Vector(x, y) => json!({ "x": x, "y": y }),
    })
}

// ---------------------------------------------------------------- unity.dump

/// 카탈로그의 이미지·소리 묶음 논리 경로 전부(이름 순, 겹침 없음). 펼치지 않은 폴더는 목록을
/// 읽지 않았으므로, GUI 트리 검색은 이것으로 접힌 가지 아래까지 찾는다.
#[must_use]
pub fn unity_catalog_paths(source: &ClassicSource) -> Vec<String> {
    let catalog = source.catalog();
    let mut out: Vec<String> = catalog
        .entries
        .keys()
        .map(String::as_str)
        .chain(catalog.sound.keys())
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `unity.dump` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnityDumpInput {
    /// Classic World 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa` 이나 번들 폴더도 된다).
    pub root: String,
    /// 이미지나 그 안 마디의 논리 가상 경로(`Character/00002000.img/stand1`). TextAsset 은 원문.
    pub path: String,
    /// 이 깊이까지만(0 이면 그 마디만). 생략하거나 50 을 넘으면 50.
    #[serde(default)]
    pub max_depth: Option<u32>,
}

/// WZJS 마디.
#[derive(Debug, Serialize, schemars::JsonSchema, PartialEq)]
pub struct UnityNode {
    pub name: String,
    /// `sub`·`canvas`·`int`·`long`·`float`·`double`·`string`·`uol`·`vector`.
    pub kind: String,
    /// 값(폴더·캔버스는 없음, 벡터는 `{x,y}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<UnityNode>,
}

/// `unity.dump` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnityDumpOutput {
    pub path: String,
    /// WZJS 트리(TextAsset 이면 없음).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree: Option<UnityNode>,
    /// TextAsset 원문(JSON 등).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// 내보낸 마디 수.
    pub nodes: usize,
    /// 마디 수 상한([`MAX_DUMP_NODES`])이나 깊이([`MAX_DUMP_DEPTH`]) 때문에 잘렸는지.
    pub truncated: bool,
}

/// `unity.dump`: WZJS 트리를 JSON 으로, TextAsset 은 원문으로.
#[derive(Debug)]
pub struct UnityDump;

impl Operation for UnityDump {
    const NAME: &'static str = "unity.dump";
    type Input = UnityDumpInput;
    type Output = UnityDumpOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "Classic World(Unity) 이미지의 WZJS 트리를 JSON 으로(TextAsset 은 원문)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: UnityDumpInput,
        cx: &OpContext,
    ) -> Result<UnityDumpOutput, AppError> {
        let source = open(engine, &input.root)?;
        let path = norm(&input.path);
        let catalog = source.catalog();
        if let Some(loc) = catalog.entries.get(&path) {
            if loc.class_id == wz_unity::objects::class_id::TEXT_ASSET {
                let text = source
                    .read_text_asset(&path)
                    .map_err(|err| AppError::invalid_input(err.to_string()))?;
                return Ok(UnityDumpOutput {
                    path,
                    tree: None,
                    text: Some(String::from_utf8_lossy(&text.script).into_owned()),
                    nodes: 0,
                    truncated: false,
                });
            }
        }
        let (image_key, inner) = catalog
            .split_image_prefix(&path)
            .ok_or_else(|| AppError::not_found(format!("Unity 이미지가 없다: {path}")))?;
        let node = wzjs_node(&source, image_key, inner)?;
        let (tree, nodes, truncated) = dump(&node, input.max_depth);
        cx.check_cancelled()?;
        Ok(UnityDumpOutput {
            path,
            tree: Some(tree),
            text: None,
            nodes,
            truncated,
        })
    }
}

/// 깊이·마디 수 상한을 지켜 내보낸다. (트리, 마디 수, 잘렸는지)
fn dump(node: &WzjsNode, max_depth: Option<u32>) -> (UnityNode, usize, bool) {
    let mut budget = Budget {
        left: MAX_DUMP_NODES,
        truncated: false,
    };
    let depth = max_depth.unwrap_or(MAX_DUMP_DEPTH).min(MAX_DUMP_DEPTH);
    let tree = dump_node(node, Some(depth), &mut budget);
    (tree, MAX_DUMP_NODES - budget.left, budget.truncated)
}

struct Budget {
    left: usize,
    truncated: bool,
}

fn dump_node(node: &WzjsNode, depth: Option<u32>, budget: &mut Budget) -> UnityNode {
    budget.left = budget.left.saturating_sub(1);
    let mut children = Vec::new();
    if !node.children.is_empty() {
        match depth {
            Some(0) => budget.truncated = true,
            _ => {
                for child in &node.children {
                    if budget.left == 0 {
                        budget.truncated = true;
                        break;
                    }
                    children.push(dump_node(child, depth.map(|d| d - 1), budget));
                }
            }
        }
    }
    UnityNode {
        name: node.name.clone(),
        kind: kind_name(&node.value).to_string(),
        value: value_json(&node.value),
        children,
    }
}

// ---------------------------------------------------------------- unity.image

/// `unity.image` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnityImageInput {
    /// Classic World 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa` 이나 번들 폴더도 된다).
    pub root: String,
    /// 캔버스·UOL 마디나 스프라이트셋의 논리 가상 경로(`Character/00002000.img/stand1/0/body`).
    /// 원본 트리의 열쇠 밖 그림도 된다: 프리팹(`_Prefab/UI/UIMiniMap.prefab/…/mark`,
    /// `_Prefab/_Texture2D/<파일>/<이름 [PathID]>`), 시트 아틀라스(`Character/_SpriteSheet/00002000.img`),
    /// 셋 페이지(`UI/_SpriteSet/…`).
    pub path: String,
    /// 지역판(`KR`·`JP`·`TW`·`CN`·`Common`). 생략하면 원본 우선순위. 시트 아틀라스는 `KR/0` 처럼
    /// 지역/페이지, 셋 페이지는 번호.
    #[serde(default)]
    pub region: Option<String>,
}

/// `unity.image` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnityImageOutput {
    pub path: String,
    /// 이 그림이 있는 지역판(우선순위 순).
    pub regions: Vec<String>,
    pub width: u32,
    pub height: u32,
    /// PNG. 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    pub png: Artifact,
}

/// `unity.image`: 캔버스·UOL 마디의 그림을 스프라이트시트·스프라이트셋에서 잘라 PNG 로.
#[derive(Debug)]
pub struct UnityImage;

impl Operation for UnityImage {
    const NAME: &'static str = "unity.image";
    type Input = UnityImageInput;
    type Output = UnityImageOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "Classic World(Unity) 캔버스·UOL 마디의 그림을 PNG 로(작으면 Base64, 크면 산출물 파일)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: UnityImageInput,
        cx: &OpContext,
    ) -> Result<UnityImageOutput, AppError> {
        let source = open(engine, &input.root)?;
        let path = norm(&input.path);
        let regions = unity_regions(&source, &path);
        // 고른(또는 자동으로 고른) 지역판에 프레임이 없거나 그 시트를 읽지 못할 수 있다. 그때 오류의
        // `details.regions` 로 이 마디의 지역판을 알려 준다(GUI 지역판 고르기와 에이전트가 다른
        // 지역판으로 다시 부를 때).
        let image = unity_png(&source, &path, input.region.as_deref()).map_err(|mut err| {
            if !regions.is_empty() && err.details.is_none() {
                err.details = Some(serde_json::json!({ "regions": regions }));
            }
            err
        })?;
        cx.check_cancelled()?;
        let png = cx.artifacts().store(&image.bytes, "image/png", "png")?;
        Ok(UnityImageOutput {
            regions,
            path,
            width: image.width,
            height: image.height,
            png,
        })
    }
}

/// `unity.image` 와 `wz unity-image` 가 함께 쓰는 변환.
///
/// # Errors
///
/// 그림이 없거나 풀지 못하면 [`AppError`].
pub fn unity_png(
    source: &ClassicSource,
    path: &str,
    region: Option<&str>,
) -> Result<super::PngImage, AppError> {
    let image = unity_rgba(source, path, region)?
        .ok_or_else(|| AppError::not_found(format!("그림이 없는 Unity 경로다: {path}")))?;
    Ok(super::PngImage {
        width: image.width,
        height: image.height,
        bytes: wz_image::encode_png_rgba8(image.width, image.height, &image.rgba),
    })
}

/// 그림 마디의 RGBA. 열쇠 밖 그림(프리팹 Texture2D·Sprite, 시트 아틀라스, 셋 페이지)은 `region` 이
/// 페이지 이름이다(시트 `KR/0`, 셋 `0`). GUI 도 쓴다.
///
/// # Errors
///
/// 풀지 못하면 [`AppError`].
pub fn unity_rgba(
    source: &ClassicSource,
    path: &str,
    region: Option<&str>,
) -> Result<Option<Arc<wz_unity::texture::RgbaImage>>, AppError> {
    let image = if wz_unity::classic::assets::is_asset_path(path) {
        source.asset_canvas(path, region).map(|i| i.map(Arc::new))
    } else {
        source.image(path, region)
    };
    image.map_err(|err| AppError::invalid_input(err.to_string()))
}

/// 그림 마디의 크기(너비, 높이). 열쇠 안 그림은 픽셀을 풀지 않고 스프라이트시트 색인·Sprite
/// 사각형에서 읽는다(#180, [`ClassicSource::image_size`]). 열쇠 밖 그림(프리팹 Texture2D·Sprite,
/// 시트 아틀라스, 셋 페이지)은 [`unity_rgba`] 로 풀어 잰다.
///
/// # Errors
///
/// 색인이나 그림을 읽지 못하면 [`AppError`].
pub fn unity_size(
    source: &ClassicSource,
    path: &str,
    region: Option<&str>,
) -> Result<Option<(u32, u32)>, AppError> {
    if wz_unity::classic::assets::is_asset_path(path) {
        return Ok(unity_rgba(source, path, region)?.map(|i| (i.width, i.height)));
    }
    source
        .image_size(path, region)
        .map_err(|err| AppError::invalid_input(err.to_string()))
}

/// 그림 마디의 지역판(열쇠 밖 그림은 페이지 이름). 없으면 빈 목록. GUI 도 쓴다.
#[must_use]
pub fn unity_regions(source: &ClassicSource, path: &str) -> Vec<String> {
    if wz_unity::classic::assets::is_asset_path(path) {
        source.asset_canvas_pages(path).unwrap_or_default()
    } else {
        source.image_regions(path)
    }
}

// ---------------------------------------------------------------- unity.sound

/// `unity.sound` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnitySoundInput {
    /// Classic World 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa` 이나 번들 폴더도 된다).
    pub root: String,
    /// 소리 조각의 논리 가상 경로(`Sound/Bgm00.img/GoPicnic`).
    pub path: String,
}

/// `unity.sound` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnitySoundOutput {
    pub path: String,
    pub channels: i32,
    pub frequency: i32,
    /// 길이(밀리초, AudioClip 값).
    pub duration_ms: i32,
    /// Ogg Vorbis. 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    pub ogg: Artifact,
}

/// `unity.sound`: AudioClip 의 FSB5 소리를 Ogg Vorbis 로 다시 싸서 돌려준다.
#[derive(Debug)]
pub struct UnitySound;

impl Operation for UnitySound {
    const NAME: &'static str = "unity.sound";
    type Input = UnitySoundInput;
    type Output = UnitySoundOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary:
                "Classic World(Unity) 소리 조각을 Ogg Vorbis 로(작으면 Base64, 크면 산출물 파일)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: UnitySoundInput,
        cx: &OpContext,
    ) -> Result<UnitySoundOutput, AppError> {
        let source = engine.unity_source_with(Path::new(&input.root), cx)?;
        let path = norm(&input.path);
        let sound = unity_ogg(&source, &path)?;
        cx.check_cancelled()?;
        let ogg = cx.artifacts().store(&sound.bytes, "audio/ogg", "ogg")?;
        Ok(UnitySoundOutput {
            path,
            channels: sound.channels,
            frequency: sound.frequency,
            duration_ms: sound.duration_ms,
            ogg,
        })
    }
}

/// [`unity_ogg`] 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnityOgg {
    pub channels: i32,
    pub frequency: i32,
    pub duration_ms: i32,
    /// Ogg Vorbis 파일 바이트.
    pub bytes: Vec<u8>,
}

/// `묶음/조각` 을 나눈다. 조각 이름에 `/` 가 들어갈 수 있으므로(`Sound/Reactor.img/1000/0`)
/// 앞에서부터 그 조각을 가진 처음 묶음을 쓰고 나머지를 통째로 조각 이름으로 둔다.
pub(crate) fn split_sound_path<'p>(
    source: &ClassicSource,
    path: &'p str,
) -> Option<(&'p str, &'p str)> {
    path.match_indices('/').find_map(|(i, _)| {
        let (key, clip) = (&path[..i], &path[i + 1..]);
        let found = source
            .catalog()
            .sound
            .group(key)
            .is_some_and(|g| g.clips.contains_key(clip));
        found.then_some((key, clip))
    })
}

/// `unity.sound` 와 `wz unity-sound` 가 함께 쓰는 변환. `path` 는 `묶음/조각`.
///
/// # Errors
///
/// 소리 조각이 없거나 FSB5 를 다시 싸지 못하면 [`AppError`].
pub fn unity_ogg(source: &ClassicSource, path: &str) -> Result<UnityOgg, AppError> {
    let (key, clip) = split_sound_path(source, path)
        .ok_or_else(|| AppError::not_found(format!("Unity 소리 조각이 없다: {path}")))?;
    // 요청한 조각만 읽는다(같은 묶음의 다른 조각이 깨져 있어도 내보낸다).
    let (info, bytes) = source
        .sound_clip_ogg(key, clip)
        .map_err(|e| AppError::invalid_input(e.to_string()))?;
    Ok(UnityOgg {
        channels: info.channels,
        frequency: info.frequency,
        duration_ms: info.duration_ms,
        bytes,
    })
}

// ---------------------------------------------------------------- unity.compare

/// 비교 설정(`pixels`·마디 변화 상한).
pub use wz_unity::classic::compare::CompareOptions as UnityCompareOptions;

/// 한 번에 내보내는 이미지 변화 수 상한.
pub const MAX_COMPARE_IMAGES: usize = 5_000;

/// `unity.compare` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnityCompareInput {
    /// 옛 Classic World 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa` 이나 번들 폴더도 된다).
    pub old: String,
    /// 새 Classic World 클라이언트 폴더(`<Client>_Data`, `StreamingAssets/aa` 이나 번들 폴더도 된다).
    pub new: String,
    /// 캔버스를 그림 픽셀로 비교(느리다). 끄면 지역판 목록만 본다.
    #[serde(default)]
    pub pixels: bool,
    /// 이미지 하나에서 모으는 마디 변화 수 상한(생략하면 `CompareOptions` 기본값 200).
    #[serde(default)]
    pub max_node_changes: Option<usize>,
}

/// 마디 하나의 변화.
#[derive(Debug, Serialize, schemars::JsonSchema, PartialEq)]
pub struct UnityNodeChange {
    /// 이미지 안 경로.
    pub path: String,
    /// `added`·`removed`·`changed`.
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<String>,
}

/// 이미지 하나의 변화.
#[derive(Debug, Serialize, schemars::JsonSchema, PartialEq)]
pub struct UnityImageChange {
    pub path: String,
    /// `added`·`removed`·`changed`.
    pub kind: &'static str,
    /// `wzjs`·`text`·`sound`·`object`.
    pub content: &'static str,
    /// 바뀐 마디(이미지가 통째로 더해지거나 빠지면 비어 있다).
    pub nodes: Vec<UnityNodeChange>,
    /// 마디 변화가 상한에서 잘렸는지.
    pub truncated: bool,
    /// 읽지 못한 까닭(원본처럼 다름으로 센다).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `unity.compare` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UnityCompareOutput {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub changes: Vec<UnityImageChange>,
    /// 이미지 변화가 상한([`MAX_COMPARE_IMAGES`])에서 잘렸는지.
    pub truncated: bool,
}

/// `unity.compare`: 두 Classic World 데이터의 이미지별 차이(원본 `UnityFileComparer`).
#[derive(Debug)]
pub struct UnityCompare;

impl Operation for UnityCompare {
    const NAME: &'static str = "unity.compare";
    const FILESYSTEM_FIELDS: &'static [&'static str] = &["old", "new"];
    type Input = UnityCompareInput;
    type Output = UnityCompareOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "두 Classic World(Unity) 데이터의 이미지별 차이(WZJS 값·TextAsset·소리, 선택하면 캔버스 픽셀)",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: UnityCompareInput,
        cx: &OpContext,
    ) -> Result<UnityCompareOutput, AppError> {
        let options = wz_unity::classic::compare::CompareOptions {
            pixels: input.pixels,
            max_node_changes: input
                .max_node_changes
                .unwrap_or(UnityCompareOptions::default().max_node_changes),
        };
        unity_compare(
            engine,
            Path::new(&input.old),
            Path::new(&input.new),
            options,
            cx,
        )
    }
}

/// `unity.compare` 와 `wz unity-compare` 가 함께 쓰는 본체.
///
/// # Errors
///
/// 폴더를 열지 못하거나 취소되면 [`AppError`].
pub fn unity_compare(
    engine: &Engine,
    old: &Path,
    new: &Path,
    options: wz_unity::classic::compare::CompareOptions,
    cx: &OpContext,
) -> Result<UnityCompareOutput, AppError> {
    use wz_unity::classic::compare::{compare_summary, ChangeKind};
    cx.check_cancelled()?;
    let a = engine.unity_source_with(old, cx)?;
    let b = engine.unity_source_with(new, cx)?;
    cx.check_cancelled()?;
    // 이미지 변화는 상한까지만 메모리에 둔다(수는 끝까지 센다).
    let summary = compare_summary(&a, &b, options, MAX_COMPARE_IMAGES, &|| cx.is_cancelled())
        .map_err(|e| AppError::invalid_input(e.to_string()))?;
    cx.check_cancelled()?;
    let kind = |k: ChangeKind| match k {
        ChangeKind::Added => "added",
        ChangeKind::Removed => "removed",
        ChangeKind::Changed => "changed",
    };
    let changes = summary
        .changes
        .into_iter()
        .map(|c| UnityImageChange {
            path: c.key,
            kind: kind(c.kind),
            content: c.content,
            nodes: c
                .nodes
                .into_iter()
                .map(|n| UnityNodeChange {
                    path: n.path,
                    kind: kind(n.kind),
                    old: n.old,
                    new: n.new,
                })
                .collect(),
            truncated: c.truncated,
            error: c.error,
        })
        .collect();
    Ok(UnityCompareOutput {
        added: summary.added,
        removed: summary.removed,
        changed: summary.changed,
        changes,
        truncated: summary.truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_chains_stop_at_a_depth_serde_can_read_back() {
        let mut node = WzjsNode {
            name: "leaf".into(),
            type_tag: 6,
            value: WzjsValue::Int(1),
            path: None,
            children: vec![],
        };
        for i in 0..200 {
            node = WzjsNode {
                name: format!("n{i}"),
                type_tag: 2,
                value: WzjsValue::SubTree,
                path: None,
                children: vec![node],
            };
        }
        let (tree, nodes, truncated) = dump(&node, None);
        assert!(truncated);
        assert_eq!(nodes, MAX_DUMP_DEPTH as usize + 1);
        let out = UnityDumpOutput {
            path: "x".into(),
            tree: Some(tree),
            text: None,
            nodes,
            truncated,
        };
        let text = serde_json::to_string(&out).unwrap();
        let back: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["nodes"], nodes);
        let (_, _, truncated) = dump(&node, Some(10_000));
        assert!(truncated, "요청한 깊이도 상한을 넘지 않는다");
    }

    #[test]
    fn dump_respects_depth_and_budget() {
        let leaf = |n: &str| WzjsNode {
            name: n.into(),
            type_tag: 6,
            value: WzjsValue::Int(1),
            path: None,
            children: vec![],
        };
        let tree = WzjsNode {
            name: "root".into(),
            type_tag: 2,
            value: WzjsValue::SubTree,
            path: None,
            children: vec![
                WzjsNode {
                    name: "a".into(),
                    type_tag: 2,
                    value: WzjsValue::SubTree,
                    path: None,
                    children: vec![leaf("x")],
                },
                leaf("b"),
            ],
        };
        let mut b = Budget {
            left: 100,
            truncated: false,
        };
        let full = dump_node(&tree, None, &mut b);
        assert_eq!((100 - b.left, b.truncated), (4, false));
        assert_eq!(
            full.children[0].children[0].value,
            Some(serde_json::json!(1))
        );
        let mut b = Budget {
            left: 100,
            truncated: false,
        };
        let shallow = dump_node(&tree, Some(1), &mut b);
        assert!(shallow.children[0].children.is_empty());
        assert!(b.truncated);
        let mut b = Budget {
            left: 2,
            truncated: false,
        };
        let cut = dump_node(&tree, None, &mut b);
        assert_eq!(cut.children.len(), 1);
        assert!(b.truncated);
    }
}
