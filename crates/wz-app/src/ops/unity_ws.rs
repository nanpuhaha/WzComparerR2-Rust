//! 가상 경로(`Workspace`)가 Classic World(Unity) 데이터를 루트로 받을 때의 해석(#171).
//!
//! 원본은 `Wzjs_Structure.Node` 를 `Wz_Node` 트리에 붙여 WZ 와 같은 뷰어·검색·내보내기가 쓴다.
//! 여기서는 `unity.list` 와 같은 목록([`super::unity_list_items`])으로 경로를 따라가고,
//! 종류는 WZ 가상 경로의 것으로 옮긴다: 폴더 → 디렉터리, WZJS·소리 묶음·프리팹 → 이미지,
//! 그 안 마디 → 속성.

use std::sync::Arc;

use serde_json::{json, Value};
use wz_core::image::{ImageValue, Node, PngRef, Vec2};
use wz_unity::classic::ClassicSource;
use wz_unity::{WzjsNode, WzjsValue};

use super::unity::{split_sound_path, value_json};
use super::{unity_list_items, UnityListItem};
use crate::workspace::{Child, Located, NodeKind, UnityAt};
use crate::{AppError, ErrorCode};

/// WZ 구조에 기대는 연산이 Unity 루트를 받았을 때.
pub(crate) fn unsupported(op: &str, path: &str) -> AppError {
    AppError::new(
        ErrorCode::UnsupportedFormat,
        format!("Classic World(Unity) 데이터에서는 {op} 를 아직 할 수 없다: {path}. unity.* 연산을 쓴다"),
    )
}

/// 경로 마디 수 한도. 실제 경로는 디렉터리 몇 단에 WZJS 깊이([`wz_unity::wzjs::MAX_DEPTH`])를
/// 더한 것을 넘지 않는다. [`resolve`] 는 마디마다 한 번 재귀하므로 요청 문자열이 스택을
/// 다 쓰지 않게 들어가기 전에 막는다.
const MAX_PATH_SEGMENTS: usize = wz_unity::wzjs::MAX_DEPTH + 64;

/// `path`(앞뒤 `/` 없음)를 연다. 부모 목록에 그 이름이 없으면 `not_found`.
/// 목록을 읽다 난 오류(WZJS 트리를 풀지 못함 등)는 그대로 돌려준다.
pub(crate) fn resolve(source: Arc<ClassicSource>, path: &str) -> Result<UnityAt, AppError> {
    if path.split('/').nth(MAX_PATH_SEGMENTS).is_some() {
        return Err(AppError::not_found(format!(
            "경로가 너무 깊다({MAX_PATH_SEGMENTS} 마디 넘음)"
        )));
    }
    resolve_within(source, path)
}

fn resolve_within(source: Arc<ClassicSource>, path: &str) -> Result<UnityAt, AppError> {
    if path.is_empty() {
        return Ok(UnityAt {
            source,
            path: String::new(),
            item: None,
        });
    }
    // 소리 조각 이름에는 `/` 가 들 수 있다(`Sound/Bgm00.img/Field/Wind`). `unity.list` 처럼
    // 묶음이 WZJS 항목이 아닐 때만 조각 목록이다.
    if let Some((key, clip)) = split_sound_path(&source, path) {
        if !source.catalog().entries.contains_key(key) {
            let item = sound_item(clip.to_string());
            return Ok(UnityAt {
                source,
                path: path.to_string(),
                item: Some(item),
            });
        }
    }
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    let parent_at = resolve_within(Arc::clone(&source), parent)?;
    let not_found = || AppError::not_found(format!("경로가 없다: {path}"));
    if parent_at.item.as_ref().is_some_and(is_leaf) {
        return Err(not_found());
    }
    // 같은 이름이면 첫 것(WZJS `find`·WZ `Node::child` 와 같다).
    let item = unity_list_items(&source, parent)?
        .into_iter()
        .find(|i| i.name == name)
        .ok_or_else(not_found)?;
    Ok(UnityAt {
        source,
        path: path.to_string(),
        item: Some(item),
    })
}

fn sound_item(name: String) -> UnityListItem {
    UnityListItem {
        name,
        kind: "sound".into(),
        class_id: Some(wz_unity::objects::class_id::AUDIO_CLIP),
        children: None,
        fields: Vec::new(),
    }
}

/// 자식 마디들(경로·목록 항목까지). 목록은 한 번만 읽는다. 같은 이름의 형제는 [`resolve`] 가
/// 첫 것으로 풀므로 여기서도 첫 것만 남긴다. 잎(값·캔버스·소리 조각)은 빈 목록.
pub(crate) fn child_ats(at: &UnityAt) -> Result<Vec<UnityAt>, AppError> {
    if at.item.as_ref().is_some_and(is_leaf) {
        return Ok(Vec::new());
    }
    let mut seen = std::collections::HashSet::new();
    Ok(unity_list_items(&at.source, &at.path)?
        .into_iter()
        .filter(|item| seen.insert(item.name.clone()))
        .map(|item| UnityAt {
            source: Arc::clone(&at.source),
            path: if at.path.is_empty() {
                item.name.clone()
            } else {
                format!("{}/{}", at.path, item.name)
            },
            item: Some(item),
        })
        .collect())
}

/// 자식 목록. 잎(값·캔버스·소리 조각)은 빈 목록.
pub(crate) fn children(at: &UnityAt) -> Result<Vec<Child>, AppError> {
    Ok(child_ats(at)?.into_iter().map(as_child).collect())
}

pub(crate) fn as_child(at: UnityAt) -> Child {
    let kind = at.kind();
    let Some(item) = at.item else {
        unreachable!("자식 마디는 항목이 있다")
    };
    Child {
        value_type: (kind == NodeKind::Property).then(|| value_type(&item).to_string()),
        children: (kind == NodeKind::Property).then(|| item.children.unwrap_or(0)),
        name: item.name,
        kind,
    }
}

/// 이름 하나 아래.
pub(crate) fn child(at: &UnityAt, name: &str) -> Result<Option<Located>, AppError> {
    let path = if at.path.is_empty() {
        name.to_string()
    } else {
        format!("{}/{name}", at.path)
    };
    match resolve(Arc::clone(&at.source), &path) {
        Ok(next) => Ok(Some(Located::Unity(Box::new(next)))),
        Err(err) if err.code == crate::ErrorCode::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// 자식이 없는 마디(목록을 다시 읽지 않는다).
fn is_leaf(item: &UnityListItem) -> bool {
    match item.kind.as_str() {
        // TextAsset(49) 이미지는 WZJS 가 아니라 펼칠 수 없다.
        "image" => item.class_id == Some(wz_unity::objects::class_id::TEXT_ASSET),
        "dir" | "prefab" | "info" => false,
        "sound" => true,
        // WZJS 마디는 기록된 자식 수로 정한다(값이 있는 마디에도 자식이 있을 수 있다).
        // 개수를 모르는 마디(프리팹 안 Sprite 등)는 펼쳐 본다.
        _ => item.children == Some(0),
    }
}

/// WZ 가상 경로의 값 타입 이름(`wz_core::image::ImageValue::type_name` 과 같은 말).
pub(crate) fn value_type(item: &UnityListItem) -> &'static str {
    match item.kind.as_str() {
        "int" => "Int",
        "long" => "Long",
        "float" => "Float",
        "double" => "Double",
        "string" => "String",
        "uol" => "UOL",
        "vector" => "Vector",
        "canvas" => "Canvas",
        "sound" => "Sound",
        _ => "Property",
    }
}

/// 속성 마디의 값(WZJS 값, 소리 조각 정보, 프리팹 설명 줄). 없으면 `None`.
pub(crate) fn value(at: &UnityAt) -> Option<Value> {
    let item = at.item.as_ref()?;
    match item.kind.as_str() {
        "info" => Some(json!(item.fields)),
        "sound" => {
            let (key, clip) = super::unity::split_sound_path(&at.source, &at.path)?;
            let clip = at.source.sound_clip(key, clip).ok()??;
            Some(json!({
                "channels": clip.channels,
                "frequency": clip.frequency,
                "duration_ms": clip.duration_ms,
            }))
        }
        _ => {
            let (image_key, inner) = at.source.catalog().split_image_prefix(&at.path)?;
            let tree = at.source.tree(image_key).ok()?;
            match &tree.find(inner)?.value {
                // WZ 가상 경로와 같은 정수 벡터(검색·XML 과 같은 값).
                WzjsValue::Vector(x, y) => {
                    let v = round_vector(*x, *y);
                    Some(json!({ "x": v.x, "y": v.y }))
                }
                other => value_json(other),
            }
        }
    }
}

/// WZJS 이미지(MonoBehaviour)거나 그 안 마디면 (이미지 열쇠, 안 경로). 폴더·소리·프리팹·
/// 시트 마디와 TextAsset 은 `None`.
fn wzjs_location(at: &UnityAt) -> Option<(&str, &str)> {
    let item = at.item.as_ref()?;
    match item.kind.as_str() {
        "dir" | "sound" | "prefab" | "info" => return None,
        "image" if item.class_id != Some(wz_unity::objects::class_id::MONO_BEHAVIOUR) => {
            return None
        }
        _ => {}
    }
    if wz_unity::classic::assets::is_asset_path(&at.path) {
        return None;
    }
    at.source.catalog().split_image_prefix(&at.path)
}

/// WZJS 이미지(MonoBehaviour)거나 그 안 마디인지.
pub(crate) fn is_wzjs(at: &UnityAt) -> bool {
    wzjs_location(at).is_some()
}

/// WZJS 이미지나 그 안 마디를 WZ 노드로 옮긴다(이름은 마디 이름). 그런 마디가 아니면 `None`.
/// 두 번째 값은 이미지 자체인지.
///
/// # Errors
///
/// 트리를 읽지 못하면 [`AppError`].
pub(crate) fn wzjs_subtree(at: &UnityAt) -> Result<Option<(Node, bool)>, AppError> {
    let Some((key, inner)) = wzjs_location(at) else {
        return Ok(None);
    };
    let tree = at
        .source
        .tree(key)
        .map_err(|err| AppError::invalid_input(err.to_string()))?;
    let node = if inner.is_empty() {
        &*tree
    } else {
        tree.find(inner)
            .ok_or_else(|| AppError::not_found(format!("경로가 없다: {}", at.path)))?
    };
    let mut converted = wzjs_to_node(node);
    if let Some(item) = &at.item {
        converted.name = item.name.as_str().into();
    }
    Ok(Some((converted, inner.is_empty())))
}

/// WZJS 이미지 자체면 그 트리를 WZ 노드로 옮긴다(#173). 맵·미니맵 렌더와 모델이 WZ 이미지처럼
/// 읽는다. 이미지가 아니면(폴더·마디·소리 묶음·TextAsset) `None`.
///
/// # Errors
///
/// 트리를 읽지 못하면 [`AppError`].
pub(crate) fn image_tree(at: &UnityAt) -> Result<Option<Node>, AppError> {
    if at.item.as_ref().map(|i| i.kind.as_str()) != Some("image") {
        return Ok(None);
    }
    Ok(wzjs_subtree(at)?.and_then(|(node, is_image)| is_image.then_some(node)))
}

/// [`image_tree`] 에 캔버스 크기까지 채운다. 모델 연산(몬스터·NPC)은 WZ 처럼 `PngRef` 의
/// 너비·높이로 쓸 프레임을 고르므로, 표지(0×0) 대신 스프라이트시트의 실제 크기를 넣는다(그림은
/// 풀지 않고 색인의 사각형에서, #180).
/// 그림(스프라이트)을 찾지 못한 캔버스는 값을 비워 그림 없는 마디로 둔다(프레임 고르기가
/// 0×0 을 고르지 않고 다음 후보로 넘어가게). 같은 이름 형제는 첫 것만 남긴다.
///
/// # Errors
///
/// 트리를 읽지 못하면 [`AppError`].
pub(crate) fn image_tree_sized(at: &UnityAt) -> Result<Option<Node>, AppError> {
    fn fill(source: &ClassicSource, path: &mut String, node: &mut Node) {
        size_canvas(source, path, node);
        for child in &mut node.children {
            let len = path.len();
            path.push('/');
            path.push_str(&child.name);
            fill(source, path, child);
            path.truncate(len);
        }
    }
    let Some(mut node) = image_tree(at)? else {
        return Ok(None);
    };
    keep_first_siblings(&mut node);
    let mut path = at.path.clone();
    fill(&at.source, &mut path, &mut node);
    Ok(Some(node))
}

/// `node` 가 캔버스면 `path` 의 그림 크기를 넣고, 그림이 없으면 값을 비운다.
pub(crate) fn size_canvas(source: &ClassicSource, path: &str, node: &mut Node) {
    let Some(ImageValue::Png(png)) = &mut node.value else {
        return;
    };
    // 크기만 쓰므로 픽셀은 풀지 않는다(#180). 이미지 트리의 캔버스는 늘 열쇠 안 그림이라 열쇠 밖
    // 그림(프리팹·아틀라스 페이지)은 오지 않는다.
    match source.image_size(path, None) {
        Ok(Some((width, height))) => {
            png.width = i32::try_from(width).unwrap_or(i32::MAX);
            png.height = i32::try_from(height).unwrap_or(i32::MAX);
        }
        _ => node.value = None,
    }
}

/// 그림을 찾을 경로: 캔버스·UOL·열쇠 밖 그림 마디는 그 자신, WZJS 이미지나 묶음 마디는
/// 원본 `canvas.export_png` 처럼 깊이 우선 첫 캔버스.
///
/// # Errors
///
/// 트리를 읽지 못하면 [`AppError`].
pub(crate) fn canvas_path(at: &UnityAt) -> Result<Option<String>, AppError> {
    let Some((key, inner)) = wzjs_location(at) else {
        return Ok(Some(at.path.clone()));
    };
    let tree = at
        .source
        .tree(key)
        .map_err(|err| AppError::invalid_input(err.to_string()))?;
    let node = if inner.is_empty() {
        &*tree
    } else {
        let Some(node) = tree.find(inner) else {
            return Ok(None);
        };
        node
    };
    if node.is_image_capable() {
        return Ok(Some(at.path.clone()));
    }
    Ok(first_reachable_canvas(node).map(|rel| format!("{}/{}", at.path, rel.join("/"))))
}

/// 깊이 우선 첫 캔버스의 안 경로. 경로로 닿는 마디만 본다(같은 이름의 형제는 첫 것,
/// `WzjsNode::find` 와 같다).
fn first_reachable_canvas(node: &WzjsNode) -> Option<Vec<String>> {
    fn walk(node: &WzjsNode, path: &mut Vec<String>) -> bool {
        let mut seen = std::collections::HashSet::new();
        for child in node
            .children
            .iter()
            .filter(|c| seen.insert(c.name.as_str()))
        {
            path.push(child.name.clone());
            if child.is_canvas() || walk(child, path) {
                return true;
            }
            path.pop();
        }
        false
    }
    let mut path = Vec::new();
    walk(node, &mut path).then_some(path)
}

/// 원본 `WzjsParser`: 벡터는 `Wz_Vector((int)Math.Round(x), (int)Math.Round(y))`(가운데는 짝수 쪽).
/// 가상 경로(`node.get`·검색·XML·렌더)는 모두 이 값을 본다. `unity.*` 는 WZJS 값 그대로다.
pub(crate) fn round_vector(x: f32, y: f32) -> Vec2 {
    let round = |v: f32| {
        let r = v.round_ties_even();
        if r >= i32::MAX as f32 {
            i32::MAX
        } else if r <= i32::MIN as f32 {
            i32::MIN
        } else {
            r as i32
        }
    };
    Vec2 {
        x: round(x),
        y: round(y),
    }
}

/// 같은 이름의 형제를 첫 것만 남긴다(가상 경로가 닿는 마디와 같게). `wz-db` Arena 는 같은 이름이면
/// 마지막 것을 고르므로 질의에 넣기 전에 쓴다.
pub(crate) fn keep_first_siblings(node: &mut Node) {
    let mut seen = std::collections::HashSet::new();
    node.children.retain(|c| seen.insert(c.name.clone()));
    for child in &mut node.children {
        keep_first_siblings(child);
    }
}

/// WZJS 마디 → WZ 노드. 캔버스는 픽셀 없는 [`PngRef`] 표지다(그림은 경로로 따로 찾는다).
/// 깊이는 WZJS 파서가 이미 [`wz_unity::wzjs::MAX_DEPTH`] 로 막는다.
pub(crate) fn wzjs_to_node(node: &WzjsNode) -> Node {
    let value = match &node.value {
        WzjsValue::SubTree => None,
        WzjsValue::Canvas => Some(ImageValue::Png(PngRef {
            width: 0,
            height: 0,
            format: 0,
            scale: 0,
            pages: 0,
            unknown1: 0,
            data_len: 0,
            offset: 0,
            sub_property: None,
        })),
        WzjsValue::U8(v) => Some(ImageValue::Int(i32::from(*v))),
        WzjsValue::U16(v) => Some(ImageValue::Int(i32::from(*v))),
        WzjsValue::Int(v) => Some(ImageValue::Int(*v)),
        WzjsValue::Long(v) => Some(ImageValue::Long(*v)),
        WzjsValue::Float(v) => Some(ImageValue::Float(*v)),
        WzjsValue::Double(v) => Some(ImageValue::Double(*v)),
        WzjsValue::String(v) => Some(ImageValue::Str(v.as_str().into())),
        WzjsValue::Uol(v) => Some(ImageValue::Uol(v.as_str().into())),
        WzjsValue::Vector(x, y) => Some(ImageValue::Vector(round_vector(*x, *y))),
    };
    Node {
        name: node.name.as_str().into(),
        value,
        children: node.children.iter().map(wzjs_to_node).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, value: WzjsValue, children: Vec<WzjsNode>) -> WzjsNode {
        let canvas = value == WzjsValue::Canvas;
        WzjsNode {
            name: name.into(),
            type_tag: if canvas {
                wz_unity::wzjs::TYPE_CANVAS
            } else {
                0
            },
            value,
            path: None,
            children,
        }
    }

    #[test]
    fn first_canvas_skips_hidden_duplicate_siblings() {
        let canvas = |name: &str| node(name, WzjsValue::Canvas, Vec::new());
        // 첫 `stand` 에는 캔버스가 없고, 가려진 두 번째 `stand` 에만 있다.
        let root = node(
            "x.img",
            WzjsValue::SubTree,
            vec![
                node("stand", WzjsValue::SubTree, Vec::new()),
                node("stand", WzjsValue::SubTree, vec![canvas("0")]),
                node("walk", WzjsValue::SubTree, vec![canvas("0")]),
            ],
        );
        assert!(root.children[1].children[0].is_canvas());
        assert_eq!(
            first_reachable_canvas(&root),
            Some(vec!["walk".into(), "0".into()])
        );
    }
}
