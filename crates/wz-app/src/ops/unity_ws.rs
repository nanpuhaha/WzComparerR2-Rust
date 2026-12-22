//! 가상 경로(`Workspace`)가 Classic World(Unity) 데이터를 루트로 받을 때의 해석(#171).
//!
//! 원본은 `Wzjs_Structure.Node` 를 `Wz_Node` 트리에 붙여 WZ 와 같은 뷰어·검색·내보내기가 쓴다.
//! 여기서는 `unity.list` 와 같은 목록([`super::unity_list_items`])으로 경로를 따라가고,
//! 종류는 WZ 가상 경로의 것으로 옮긴다: 폴더 → 디렉터리, WZJS·소리 묶음·프리팹 → 이미지,
//! 그 안 마디 → 속성.

use std::sync::Arc;

use serde_json::{json, Value};
use wz_unity::classic::ClassicSource;

use super::unity::value_json;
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

/// `path`(앞뒤 `/` 없음)를 연다. 부모 목록에 그 이름이 없으면 `not_found`.
pub(crate) fn resolve(source: Arc<ClassicSource>, path: &str) -> Result<UnityAt, AppError> {
    if path.is_empty() {
        return Ok(UnityAt {
            source,
            path: String::new(),
            item: None,
        });
    }
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    let item = unity_list_items(&source, parent)
        .map_err(|_| AppError::not_found(format!("경로가 없다: {path}")))?
        .into_iter()
        .rfind(|i| i.name == name)
        .ok_or_else(|| AppError::not_found(format!("경로가 없다: {path}")))?;
    Ok(UnityAt {
        source,
        path: path.to_string(),
        item: Some(item),
    })
}

/// 자식 목록. 잎(값·캔버스·소리 조각)은 빈 목록.
pub(crate) fn children(at: &UnityAt) -> Result<Vec<Child>, AppError> {
    if at.item.as_ref().is_some_and(is_leaf) {
        return Ok(Vec::new());
    }
    Ok(unity_list_items(&at.source, &at.path)?
        .into_iter()
        .map(|item| {
            let at = UnityAt {
                source: Arc::clone(&at.source),
                path: String::new(),
                item: Some(item),
            };
            let kind = at.kind();
            let Some(item) = at.item else {
                unreachable!("방금 넣었다")
            };
            Child {
                value_type: (kind == NodeKind::Property).then(|| value_type(&item).to_string()),
                children: (kind == NodeKind::Property).then(|| item.children.unwrap_or(0)),
                name: item.name,
                kind,
            }
        })
        .collect())
}

/// 이름 하나 아래(같은 이름이면 마지막 것).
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
        "dir" | "image" | "prefab" | "sub" | "info" => false,
        // 캔버스 아래에도 마디가 있을 수 있다(WZJS 캔버스의 origin 등, 프리팹 Sprite 의 텍스처).
        "canvas" | "uol" => item.children.unwrap_or(0) == 0,
        _ => true,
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
            value_json(&tree.find(inner)?.value)
        }
    }
}
