//! `GearSealedInfo.CreateFromNode` — 봉인 해제 단계별 정보.
//!
//! 원본 `WzComparerR2.Common/CharaSim/GearSealedInfo.cs`.
//!
//! ```text
//! info/sealed/
//!   info/
//!     <level>/          ← 노드 이름을 Int32.TryParse 해 Level 로
//!       exp : int
//!       icon : canvas | UOL
//!       iconRaw : canvas | UOL
//!       <GearPropType> : int
//! ```
//!
//! # 원본과 다른 점
//!
//! - 원본 `Icon`/`IconRaw` 는 GDI `BitmapOrigin`(픽셀)이다. 여기서는 UOL 을
//!   해석한 **PNG 디스크립터 + origin**([`BitmapOriginRef`])만 담는다.
//! - 원본 `default` 갈래는 `try/finally` 라 알 수 없는 자식 이름에서
//!   **예외가 전파**된다. 여기서는 [`UnknownSealedProp`] 오류로 돌려준다.
//!
//! 실데이터(`Data/Character`, `Data/Item` 39,144 이미지)에는 `info/sealed`
//! 노드가 **0개**라 실제 대조는 합성 케이스로만 한다
//! (`docs/parity-inventory.md` 참고).

use std::collections::BTreeMap;

use wz_core::image::Node;
use wz_db::gear_prop::GearPropType;

use crate::chara_node::{bitmap_origin, child, get_value_i32, BitmapOriginRef};

/// `GearSealedInfo`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GearSealedInfo {
    pub level: i32,
    pub bonus_props: BTreeMap<GearPropType, i32>,
    pub exp: i32,
    pub has_icon: bool,
    pub icon: Option<BitmapOriginRef>,
    pub icon_raw: Option<BitmapOriginRef>,
}

/// 원본이 예외를 던지는 지점 — 알 수 없는 속성 이름.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownSealedProp {
    pub name: String,
}

impl std::fmt::Display for UnknownSealedProp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GearSealedInfo: 알 수 없는 속성 `{}`", self.name)
    }
}

impl std::error::Error for UnknownSealedProp {}

impl GearSealedInfo {
    /// `GearSealedInfo.CreateFromNode(node, findNode, wzf)`.
    ///
    /// `image_root` 는 UOL 해석 기준 이미지 노드, `node_base` 는 `node` 까지의
    /// 경로(이미지 루트 제외)다. `icon`/`iconRaw` 의 UOL 은 `node_base` 기준이다.
    pub fn try_create_from_node(
        node: &Node,
        image_root: &Node,
        node_base: &[String],
    ) -> Result<Self, UnknownSealedProp> {
        let mut info = GearSealedInfo::default();
        for sub in node.object_children() {
            match sub.name.as_ref() {
                "exp" => info.exp = get_value_i32(Some(sub), 0),
                "icon" => {
                    info.icon = Some(bitmap_origin(image_root, node_base, sub));
                    info.has_icon = true;
                }
                "iconRaw" => {
                    info.icon_raw = Some(bitmap_origin(image_root, node_base, sub));
                    info.has_icon = true;
                }
                other => {
                    let Some(prop) = GearPropType::parse_ci(other) else {
                        return Err(UnknownSealedProp {
                            name: other.to_string(),
                        });
                    };
                    info.bonus_props.insert(prop, get_value_i32(Some(sub), 0));
                }
            }
        }
        Ok(info)
    }
}

/// `info/sealed/info` 아래 모든 레벨을 조립한다.
///
/// `sealed_base` 는 `sealed` 노드까지의 경로다.
pub fn parse_sealed_node(
    sealed_node: &Node,
    image_root: &Node,
    sealed_base: &[String],
) -> Result<Vec<GearSealedInfo>, UnknownSealedProp> {
    let mut seals = Vec::new();
    let Some(info_node) = child(sealed_node, "info") else {
        return Ok(seals);
    };
    let mut info_base = sealed_base.to_vec();
    info_base.push("info".to_string());
    for level_node in info_node.object_children() {
        let mut node_base = info_base.clone();
        node_base.push(level_node.name.to_string());
        let mut info = GearSealedInfo::try_create_from_node(level_node, image_root, &node_base)?;
        info.level = level_node.name.parse::<i32>().unwrap_or(0);
        seals.push(info);
    }
    Ok(seals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::{ImageValue, PngRef};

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

    fn png() -> ImageValue {
        ImageValue::Png(PngRef {
            width: 2,
            height: 3,
            format: 1,
            scale: 0,
            pages: 0,
            unknown1: 0,
            data_len: 1,
            offset: 0,
            sub_property: None,
        })
    }

    #[test]
    fn parses_props_and_icons() {
        let root = parent(
            "image.img",
            vec![parent(
                "sealed",
                vec![parent(
                    "info",
                    vec![parent(
                        "5",
                        vec![
                            leaf("exp", ImageValue::Int(123)),
                            leaf("icon", png()),
                            leaf("incSTR", ImageValue::Int(7)),
                            leaf("IncDex", ImageValue::Int(8)),
                        ],
                    )],
                )],
            )],
        );
        let sealed = root.child("sealed").unwrap();
        let base = vec!["sealed".to_string()];
        let seals = parse_sealed_node(sealed, &root, &base).unwrap();
        assert_eq!(seals.len(), 1);
        assert_eq!(seals[0].level, 5);
        assert_eq!(seals[0].exp, 123);
        assert!(seals[0].has_icon);
        assert_eq!(
            seals[0].icon.as_ref().unwrap().png.as_ref().unwrap().height,
            3
        );
        assert_eq!(seals[0].bonus_props.get(&GearPropType(3)), Some(&7));
        assert_eq!(seals[0].bonus_props.get(&GearPropType(5)), Some(&8));
    }

    #[test]
    fn unknown_prop_is_an_error_like_the_original() {
        let info = parent("5", vec![leaf("nope", ImageValue::Int(1))]);
        let err = GearSealedInfo::try_create_from_node(&info, &info, &[]).unwrap_err();
        assert_eq!(err.name, "nope");
    }
}
