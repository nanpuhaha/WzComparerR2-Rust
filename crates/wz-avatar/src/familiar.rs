//! `Familiar.CreateFromNode` — 몬스터 도감(패밀리어) 이미지 모델.
//!
//! 원본 `WzComparerR2.Common/CharaSim/Familiar.cs`.
//!
//! ```text
//! 9990001.img/
//!   stand/0                ← UOL 이면 해석 후 커버
//!   info/
//!     FAttribute           (문자열, 기본 "N")
//!     FCategory            (int, 기본 1)
//!     MobID
//!     monsterCardID
//!     range
//!     skill/id, skill/effectAfter
//!     portrait             ← 있으면 stand/0 커버를 덮어쓴다
//! ```
//!
//! macOS 에서는 GDI `BitmapOrigin` 의 픽셀을 만들 수 없으므로, UOL/`_inlink`
//! 해석 뒤 **PNG 디스크립터와 origin** 만 [`BitmapOriginRef`] 로 담는다.
//! `BitmapOrigin.CreateFromNode` 의 나머지 규칙은 `chara_node` 가 공유한다.
//!
//! 실데이터(`Character/Familiar`, `Etc/FamiliarInfo.img`)가 0건이라
//! (`wz parity-scan`) 이 모델은 합성 노드 fixture 로 검증한다. DB2 그리드
//! 행 모델은 `wz-db::db2_familiar` 에 따로 있다.

use std::collections::HashSet;

use wz_core::image::{ImageValue, Node};

use crate::chara_node::{
    bitmap_origin, child, get_value_i32, get_value_string, resolve_uol_path, BitmapOriginRef,
};

/// `Familiar`.
#[derive(Debug, Clone, PartialEq)]
pub struct Familiar {
    pub familiar_id: i32,
    pub mob_id: i32,
    pub monster_card_id: i32,
    pub familiar_category: i32,
    pub skill_id: i32,
    pub skill_effect_after: i32,
    pub range: i32,
    /// `FAttribute`. 원본 생성자는 `"N"` 으로 초기화하고,
    /// `FAttribute` 노드의 값이 null 이면 `GetValue<string>()` 가 null 을
    /// 돌려주므로 그대로 null 이 된다.
    pub familiar_attribute: Option<String>,
    pub familiar_cover: BitmapOriginRef,
}

impl Default for Familiar {
    fn default() -> Self {
        Self {
            familiar_id: 0,
            mob_id: 0,
            monster_card_id: 0,
            // 원본 생성자: FamiliarCategory = 1.
            familiar_category: 1,
            skill_id: 0,
            skill_effect_after: 0,
            range: 0,
            familiar_attribute: Some("N".to_string()),
            familiar_cover: BitmapOriginRef::default(),
        }
    }
}

impl Familiar {
    /// `Familiar.CreateFromNode(node, findNode, wzf = null)`.
    ///
    /// `image` 는 `Character/Familiar/<id>.img` 이미지 노드다. 이름이
    /// `^(\d+)\.img$` 가 아니거나 `Int32` 범위를 넘으면 `None`.
    ///
    /// `_inlink`/`source`/`_outlink` 는 다른 WZ 이미지를 찾아야 하므로
    /// `chara_node::bitmap_origin` 과 같은 범위(같은 이미지 안의 `_inlink`)
    /// 까지만 지원한다. 원본 `stand/0`·`info` 의 `.ResolveUol()` 는
    /// `HandleFullUol` 이 아니라 `Wz_Uol.HandleUol` 만 반복하는데,
    /// 상대 UOL 에서는 두 경로가 같다.
    pub fn create_from_node(image: &Node) -> Option<Self> {
        let familiar_id = familiar_id(&image.name)?;
        let mut familiar = Familiar {
            familiar_id,
            ..Default::default()
        };

        // stand/0 — 원본은 경로 탐색 뒤에 ResolveUol 한다. "stand" 자체가
        // UOL 이어도 경로 탐색은 풀지 않으므로 여기서도 풀지 않는다.
        if let Some(stand) = child(image, "stand")
            .and_then(|n| child(n, "0"))
            .and_then(|n| resolve_chain(image, &["stand".to_string()], n))
        {
            familiar.familiar_cover = bitmap_at(image, stand.0, &stand.1);
        }

        // info — 해석된 경로를 portrait 의 UOL 기준으로 재사용한다.
        let Some((info, info_path)) =
            child(image, "info").and_then(|n| resolve_chain(image, &[], n))
        else {
            return Some(familiar);
        };

        for prop in info.object_children() {
            match prop.name.as_ref() {
                "FAttribute" => familiar.familiar_attribute = attribute_value(prop),
                "FCategory" => familiar.familiar_category = int_value(prop),
                "MobID" => familiar.mob_id = int_value(prop),
                "monsterCardID" => familiar.monster_card_id = int_value(prop),
                "range" => familiar.range = int_value(prop),
                "skill" => {
                    for skill in prop.object_children() {
                        match skill.name.as_ref() {
                            "id" => familiar.skill_id = int_value(skill),
                            "effectAfter" => familiar.skill_effect_after = int_value(skill),
                            _ => {}
                        }
                    }
                }
                // portrait 는 stand/0 커버를 덮어쓴다.
                "portrait" => {
                    familiar.familiar_cover = resolve_chain(image, &info_path, prop)
                        .map(|(resolved, path)| bitmap_at(image, resolved, &path))
                        .unwrap_or_default();
                }
                _ => {}
            }
        }

        Some(familiar)
    }
}

/// `Wz_Node.ResolveUol()` — UOL 체인을 원본 `Wz_Uol.HandleUol` 의미로 푼다.
///
/// `parent_path` 는 시작 노드의 **부모** 경로다. `chara_node::resolve_node_path`
/// 는 경로를 노드 자신의 경로로 넘겨 체인에서 한 단계씩 어긋나므로,
/// 원본의 `ParentNode` 기준 이동을 그대로 재현하는 별도 루프를 쓴다.
fn resolve_chain<'a>(
    root: &'a Node,
    parent_path: &[String],
    node: &'a Node,
) -> Option<(&'a Node, Vec<String>)> {
    let mut cur = node;
    let mut parent = parent_path.to_vec();
    let mut seen: HashSet<*const Node> = HashSet::new();
    loop {
        match &cur.value {
            Some(ImageValue::Uol(target)) => {
                if !seen.insert(cur as *const Node) {
                    return None;
                }
                let (next, mut path) = resolve_uol_path(root, &parent, target)?;
                cur = next;
                // 다음 UOL 의 부모는 방금 해석된 노드의 부모다.
                path.pop();
                parent = path;
            }
            _ => {
                let mut path = parent;
                path.push(cur.name.to_string());
                return Some((cur, path));
            }
        }
    }
}

/// 해석된 노드(비 UOL)의 `BitmapOrigin` — `node_path` 는 노드 자신의 경로다.
fn bitmap_at(root: &Node, node: &Node, node_path: &[String]) -> BitmapOriginRef {
    let parent = &node_path[..node_path.len().saturating_sub(1)];
    bitmap_origin(root, parent, node)
}

/// `Wz_Node.GetValue<int>()` — `Wz_Uol` 은 `IConvertible` 이 아니므로 0.
///
/// 공용 [`get_value_i32`] 는 문자열과 UOL 을 같은 경로로 처리하지만,
/// 원본 `GetValue` 는 UOL 값을 숫자로 파싱하지 않는다.
fn int_value(node: &Node) -> i32 {
    if matches!(node.value, Some(ImageValue::Uol(_))) {
        0
    } else {
        get_value_i32(Some(node), 0)
    }
}

/// `Wz_Node.GetValue<string>()` — `Wz_Uol` 은 문자열이 아니므로 null.
fn attribute_value(node: &Node) -> Option<String> {
    if matches!(node.value, Some(ImageValue::Uol(_))) {
        None
    } else {
        get_value_string(Some(node))
    }
}

/// `Regex.Match(name, @"^(\d+)\.img$")` + `Int32.TryParse`.
fn familiar_id(name: &str) -> Option<i32> {
    let stem = name.strip_suffix(".img")?;
    if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    stem.parse::<i32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::{ImageValue, PngRef, Vec2};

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

    fn canvas(name: &str, width: i32, height: i32, origin: (i32, i32)) -> Node {
        let mut node = parent(
            name,
            vec![leaf(
                "origin",
                ImageValue::Vector(Vec2 {
                    x: origin.0,
                    y: origin.1,
                }),
            )],
        );
        node.value = Some(ImageValue::Png(PngRef {
            width,
            height,
            format: 1,
            scale: 0,
            pages: 0,
            unknown1: 0,
            data_len: 1,
            offset: 0,
            sub_property: None,
        }));
        node
    }

    #[test]
    fn stand_uol_and_portrait_override() {
        let stand = parent(
            "stand",
            vec![leaf("0", ImageValue::Uol("../source/icon".into()))],
        );
        let info = parent(
            "info",
            vec![
                leaf("FAttribute", ImageValue::Str("B".into())),
                leaf("FCategory", ImageValue::Int(2)),
                leaf("MobID", ImageValue::Int(100100)),
                leaf("monsterCardID", ImageValue::Int(2870001)),
                leaf("range", ImageValue::Int(300)),
                parent(
                    "skill",
                    vec![
                        leaf("id", ImageValue::Int(80000001)),
                        leaf("effectAfter", ImageValue::Int(1500)),
                    ],
                ),
                canvas("portrait", 40, 40, (1, -2)),
            ],
        );
        let image = parent(
            "9990001.img",
            vec![
                stand,
                info,
                parent("source", vec![canvas("icon", 32, 24, (-5, 3))]),
            ],
        );

        let familiar = Familiar::create_from_node(&image).expect("유효한 ID");
        assert_eq!(familiar.familiar_id, 9990001);
        assert_eq!(familiar.mob_id, 100100);
        assert_eq!(familiar.monster_card_id, 2870001);
        assert_eq!(familiar.familiar_category, 2);
        assert_eq!(familiar.skill_id, 80000001);
        assert_eq!(familiar.skill_effect_after, 1500);
        assert_eq!(familiar.range, 300);
        assert_eq!(familiar.familiar_attribute.as_deref(), Some("B"));
        let png = familiar.familiar_cover.png.expect("portrait PNG");
        assert_eq!((png.width, png.height), (40, 40));
        assert_eq!(familiar.familiar_cover.origin, (1, -2));
    }

    #[test]
    fn defaults_and_info_uol() {
        let image = parent(
            "9990002.img",
            vec![
                parent(
                    "stand",
                    vec![leaf("0", ImageValue::Uol("../source/icon".into()))],
                ),
                leaf("info", ImageValue::Uol("infoData".into())),
                parent(
                    "infoData",
                    vec![leaf("FAttribute", ImageValue::Str("A".into()))],
                ),
                parent("source", vec![canvas("icon", 8, 9, (0, 0))]),
            ],
        );

        let familiar = Familiar::create_from_node(&image).unwrap();
        assert_eq!(familiar.mob_id, 0);
        assert_eq!(familiar.monster_card_id, 0);
        assert_eq!(familiar.familiar_category, 1);
        assert_eq!(familiar.familiar_attribute.as_deref(), Some("A"));
        let png = familiar.familiar_cover.png.expect("stand PNG");
        assert_eq!((png.width, png.height), (8, 9));
    }

    #[test]
    fn rejects_non_numeric_or_overflowing_names() {
        for name in ["abc.img", "123.png", "9990003", "9990004.img.bak", "-1.img"] {
            let image = parent(name, vec![]);
            assert!(Familiar::create_from_node(&image).is_none(), "{name}");
        }
        let overflow = parent("99999999999.img", vec![]);
        assert!(Familiar::create_from_node(&overflow).is_none());
    }
}
