//! CharaSim 노드 파싱 공용 헬퍼.
//!
//! `GearLevelInfo` / `GearSealedInfo` / `Addition` / `Morph` 가 공유하는
//! `Wz_Node.GetValue<int>` · `Convert.ToString` · UOL 해석 ·
//! `BitmapOrigin.CreateFromNode`(픽셀 없는 버전) 을 모은 곳이다.

use std::collections::HashSet;

use wz_core::image::{ImageValue, Node, PngRef};

/// `node.object_children()` 에서 이름으로 첫 자식을 찾는다.
pub fn child<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == name)
}

/// `Wz_Node.GetValue<int>(defaultValue)`.
///
/// 원본은 `IConvertible.ToType(typeof(int))` 를 쓰므로 float/double 은
/// **banker's rounding** 으로 반올림하고, 변환 실패는 `defaultValue` 다.
pub fn get_value_i32(node: Option<&Node>, default_value: i32) -> i32 {
    let Some(node) = node else {
        return default_value;
    };
    let Some(value) = &node.value else {
        return default_value;
    };
    match value {
        ImageValue::Int(v) => *v,
        ImageValue::Short(v) => i32::from(*v),
        // `uint` 는 원본이 `(int)uint` 로 unchecked 캐스트한다.
        ImageValue::Uint(v) => *v as i32,
        ImageValue::Long(v) => i32::try_from(*v).unwrap_or(default_value),
        ImageValue::Float(v) => round_to_i32(f64::from(*v)).unwrap_or(default_value),
        ImageValue::Double(v) => round_to_i32(*v).unwrap_or(default_value),
        ImageValue::Str(s) | ImageValue::Uol(s) => s.trim().parse::<i32>().unwrap_or(default_value),
        _ => default_value,
    }
}

/// `Convert.ToInt32(double)` — 0.5 는 짝수로 (banker's rounding), 범위 밖은 실패.
fn round_to_i32(value: f64) -> Option<i32> {
    let rounded = value.round_ties_even();
    if rounded.is_finite() && rounded >= f64::from(i32::MIN) && rounded <= f64::from(i32::MAX) {
        Some(rounded as i32)
    } else {
        None
    }
}

/// `Convert.ToInt64(node.Value)` — 원본 `Item.Props`/`Specs` 의 `long` 변환.
///
/// `Int32` 와 같은 규칙이되 범위만 `i64` 다. `Short`/`Uint`/`Long`/문자열
/// 숫자를 받고, 실수는 banker's rounding, 그 외 타입은 `default_value`.
pub fn get_value_i64(node: Option<&Node>, default_value: i64) -> i64 {
    let Some(node) = node else {
        return default_value;
    };
    let Some(value) = &node.value else {
        // C# `Convert.ToInt64(null)` 은 0 이다.
        return 0;
    };
    match value {
        ImageValue::Int(v) => i64::from(*v),
        ImageValue::Short(v) => i64::from(*v),
        ImageValue::Uint(v) => i64::from(*v),
        ImageValue::Long(v) => *v,
        ImageValue::Float(v) => round_to_i64(f64::from(*v)).unwrap_or(default_value),
        ImageValue::Double(v) => round_to_i64(*v).unwrap_or(default_value),
        ImageValue::Str(s) | ImageValue::Uol(s) => s.trim().parse::<i64>().unwrap_or(default_value),
        _ => default_value,
    }
}

fn round_to_i64(value: f64) -> Option<i64> {
    let rounded = value.round_ties_even();
    if rounded.is_finite() && rounded >= i64::MIN as f64 && rounded <= i64::MAX as f64 {
        Some(rounded as i64)
    } else {
        None
    }
}

/// `Convert.ToSingle(node.Value)` — 지원하지 않는 값 타입은 `None`.
///
/// `null`/`Wz_Property` 는 0, 문자열은 불변 culture 숫자 파싱(실패 시 `None`).
pub fn get_value_f32(node: Option<&Node>, default_value: f32) -> Option<f32> {
    let node = node?;
    Some(match &node.value {
        None | Some(ImageValue::Null) | Some(ImageValue::Property(_)) => 0.0,
        Some(ImageValue::Int(v)) => *v as f32,
        Some(ImageValue::Short(v)) => f32::from(*v),
        Some(ImageValue::Uint(v)) => *v as f32,
        Some(ImageValue::Long(v)) => *v as f32,
        Some(ImageValue::Float(v)) => *v,
        Some(ImageValue::Double(v)) => *v as f32,
        Some(ImageValue::Str(s)) | Some(ImageValue::Uol(s)) => {
            s.trim().parse::<f32>().unwrap_or(default_value)
        }
        _ => return None,
    })
}

/// `Convert.ToString(node.Value)` — 원본이 예외 없이 문자열을 얻는 경로.
///
/// C# `Convert.ToString((object)null)` 은 빈 문자열이고, 지원하지 않는 값
/// 타입은 `ToString()` 을 부른다. Rust 트리에는 `Wz_Vector` 등 `ToString`
/// 대응이 없으므로 그 경우만 빈 문자열로 접는다 (실데이터 해당 없음).
pub fn convert_to_string(node: &Node) -> String {
    node_text(node).unwrap_or_default()
}

/// `Convert.ToString(node.Value)` — 노드 값의 문자열 표현.
///
/// 원본은 `IConvertible.ToString(null)` 을 쓴다. 정수/실수/문자열만 실제
/// 데이터에서 쓰이므로 그 셋만 재현하고 나머지는 `None`.
pub fn node_text(node: &Node) -> Option<String> {
    match &node.value {
        None => Some(String::new()),
        Some(ImageValue::Int(v)) => Some(v.to_string()),
        Some(ImageValue::Short(v)) => Some(v.to_string()),
        Some(ImageValue::Long(v)) => Some(v.to_string()),
        Some(ImageValue::Uint(v)) => Some(v.to_string()),
        Some(ImageValue::Float(v)) => Some(format_float(f64::from(*v))),
        Some(ImageValue::Double(v)) => Some(format_float(*v)),
        Some(ImageValue::Str(s)) => Some(s.to_string()),
        _ => None,
    }
}

fn format_float(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// `Wz_Node.GetValue<string>()` — 값이 없으면 `None`.
pub fn get_value_string(node: Option<&Node>) -> Option<String> {
    let node = node?;
    match &node.value {
        None => None,
        _ => node_text(node),
    }
}

/// `/`·`\\` 구분 UOL 경로를 `base`(UOL 노드의 **부모** 경로) 기준으로 푼다.
///
/// `..` 이 이미지 루트를 넘어가면 `None` 이다. 원본 `Wz_Uol.HandleUol` 은
/// 이미지 경계를 넘어 다른 WZ 이미지로 이동하지만, 트리 노드에는 부모/형제
/// 이미지 정보가 없으므로 여기서는 지원하지 않는다 (실데이터 해당 없음).
pub fn resolve_uol<'a>(root: &'a Node, base: &[String], target: &str) -> Option<&'a Node> {
    resolve_uol_path(root, base, target).map(|(node, _)| node)
}

/// [`resolve_uol`] 과 같지만 해석된 노드의 **경로**도 돌려준다.
///
/// `Item` 처럼 아이콘 UOL 의 기준 경로가 `info` 노드의 **해석된** 위치에
/// 달려 있는 경우에 필요하다 (`info` 자체가 UOL 이면 그 경로가 달라진다).
pub fn resolve_uol_path<'a>(
    root: &'a Node,
    base: &[String],
    target: &str,
) -> Option<(&'a Node, Vec<String>)> {
    let mut stack: Vec<&str> = base.iter().map(String::as_str).collect();
    for part in target.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    let mut cur = root;
    for part in &stack {
        cur = child(cur, part)?;
    }
    Some((cur, stack.into_iter().map(str::to_string).collect()))
}

/// UOL 체인을 끝까지 따라간 노드와 그 경로. 순환은 `None`.
pub fn resolve_node_path<'a>(
    root: &'a Node,
    base: &[String],
    node: &'a Node,
) -> Option<(&'a Node, Vec<String>)> {
    let mut cur = node;
    let mut path = base.to_vec();
    let mut seen: HashSet<*const Node> = HashSet::new();
    while let Some(ImageValue::Uol(target)) = &cur.value {
        if !seen.insert(cur as *const Node) {
            return None;
        }
        let (next, next_path) = resolve_uol_path(root, &path, target)?;
        cur = next;
        path = next_path;
    }
    Some((cur, path))
}

/// UOL 체인을 끝까지 따라간 노드. 순환은 `None`.
pub fn resolve_node<'a>(root: &'a Node, base: &[String], node: &'a Node) -> Option<&'a Node> {
    resolve_node_path(root, base, node).map(|(node, _)| node)
}

/// `BitmapOrigin.CreateFromNode` 의 macOS 검증 가능 부분.
///
/// 원본은 `Bitmap`(GDI 픽셀)을 만들지만, 여기서는 UOL/`_inlink` 해석 후
/// **PNG 디스크립터**와 `origin` 만 담는다. `source`/`_outlink` 는 다른 WZ
/// 파일을 찾아야 하므로 지원하지 않는다 (실데이터 해당 없음).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BitmapOriginRef {
    pub png: Option<PngRef>,
    pub origin: (i32, i32),
}

/// `BitmapOrigin.CreateFromNode(node, findNode, wzf)` 의 픽셀 없는 버전.
///
/// `base` 는 **`node` 의 부모 경로**다 (`Wz_Uol.HandleUol` 이 부모에서 시작).
pub fn bitmap_origin(root: &Node, base: &[String], node: &Node) -> BitmapOriginRef {
    let Some(mut resolved) = resolve_node(root, base, node) else {
        return BitmapOriginRef::default();
    };

    // `GetLinkedSourceNode` — `_inlink` 는 같은 이미지 안에서만 해석한다.
    if let Some(inlink) = child(resolved, "_inlink").and_then(node_text) {
        if !inlink.is_empty() {
            let mut cur = Some(root);
            for part in inlink.split('/') {
                cur = cur.and_then(|n| child(n, part));
            }
            resolved = match cur {
                Some(n) => n,
                None => return BitmapOriginRef::default(),
            };
        }
    }

    let png = match &resolved.value {
        Some(ImageValue::Png(png)) => Some(png.clone()),
        _ => None,
    };
    // Canvas 의 mini property 는 Rust 파서에서 `PngRef.sub_property` 에 담긴다.
    // 원본은 이를 캔버스 노드의 자식처럼 읽으므로 둘 다 본다.
    let origin = child(resolved, "origin")
        .or_else(|| {
            png.as_ref()
                .and_then(|png| png.sub_property.as_deref())
                .and_then(|sub| child(sub, "origin"))
        })
        .and_then(|n| match &n.value {
            Some(ImageValue::Vector(v)) => Some((v.x, v.y)),
            _ => None,
        })
        .unwrap_or((0, 0));
    BitmapOriginRef { png, origin }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::Vec2;

    fn leaf(name: &str, value: ImageValue) -> Node {
        let mut node = Node::new(name);
        node.value = Some(value);
        node
    }

    fn parent(name: &str, children: Vec<Node>) -> Node {
        let mut node = Node::new(name);
        node.children = children;
        node
    }

    #[test]
    fn get_value_rounds_float_like_convert_to_int32() {
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Float(10.4))), 0),
            10
        );
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Float(10.5))), 0),
            10
        );
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Float(11.5))), 0),
            12
        );
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Uint(u32::MAX))), 0),
            -1
        );
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Str(" 7 ".into()))), 0),
            7
        );
        assert_eq!(get_value_i32(None, 3), 3);
    }

    #[test]
    fn bitmap_origin_resolves_relative_uol_and_origin() {
        let icon = leaf(
            "icon",
            ImageValue::Png(PngRef {
                width: 32,
                height: 24,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 1,
                offset: 0,
                sub_property: Some(std::sync::Arc::new(parent(
                    "",
                    vec![leaf("origin", ImageValue::Vector(Vec2 { x: -5, y: 3 }))],
                ))),
            }),
        );
        let root = parent(
            "9101000.img",
            vec![parent("source", vec![icon]), parent("other", vec![])],
        );
        let uol = leaf("icon", ImageValue::Uol("../source/icon".into()));
        let origin = bitmap_origin(&root, &["other".to_string()], &uol);
        let png = origin.png.expect("UOL 이 아이콘을 풀어야 한다");
        assert_eq!((png.width, png.height), (32, 24));
        assert_eq!(origin.origin, (-5, 3));
    }
}
