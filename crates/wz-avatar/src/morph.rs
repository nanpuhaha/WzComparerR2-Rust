//! `Morph.CreateFromNode` — 변신/몬스터 외형 데이터.
//!
//! 원본 `WzComparerR2.Common/CharaSim/Morph.cs`.
//!
//! `Morph/<id>.img` 이미지 하나가 [`Morph`] 하나다.
//!
//! ```text
//! 0001.img/
//!   info/ speed, jump, swim, fs, morphEffect,
//!         noCancelDamage, noCancelMouse, kaiser, superman
//!   stand/0 · walk/0 · fly/0   ← 기본 프레임
//! ```
//!
//! 기본 프레임 선택은 원본 그대로다. `stand/0` → `walk/0` → `fly/0` 순으로
//! `BitmapOrigin.CreateFromNode` 를 호출하고, **1x1 이 아닌** PNG 를 찾으면
//! 멈춘다. 끝까지 못 찾으면 마지막(`fly/0`) 결과가 `Default` 로 남는다 —
//! `null` 이 아니다.
//!
//! 실데이터(`Morph_000.wz` 289 이미지)의 모든 프레임은 **1x1 placeholder**
//! 캔버스라 `Default` 는 항상 `fly/0` 의 1x1 PNG 가 된다.

use wz_core::image::Node;

use crate::chara_node::{bitmap_origin, child, get_value_i32, resolve_node, BitmapOriginRef};

/// `Morph`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Morph {
    pub id: i32,
    pub speed: i32,
    pub jump: i32,
    pub swim: i32,
    pub fs: i32,
    pub morph_effect: i32,
    pub no_cancel_damage: bool,
    pub no_cancel_mouse: bool,
    pub superman: bool,
    pub kaiser: bool,
    pub default: BitmapOriginRef,
}

impl Morph {
    /// `Morph.CreateFromNode(node, findNode, wzf)`.
    ///
    /// `image` 는 `Morph/<id>.img` 이미지 노드다. 이름이 `^(\d+)\.img$` 가
    /// 아니면 `None`.
    pub fn create_from_node(image: &Node) -> Option<Self> {
        let id = morph_id(&image.name)?;
        let mut morph = Morph {
            id,
            ..Default::default()
        };

        if let Some(info) = child(image, "info").and_then(|n| resolve_node(image, &[], n)) {
            for prop in info.object_children() {
                let value = get_value_i32(Some(prop), 0);
                match prop.name.as_ref() {
                    "speed" => morph.speed = value,
                    "jump" => morph.jump = value,
                    "swim" => morph.swim = value,
                    "fs" => morph.fs = value,
                    "morphEffect" => morph.morph_effect = value,
                    "noCancelDamage" => morph.no_cancel_damage = value != 0,
                    "noCancelMouse" => morph.no_cancel_mouse = value != 0,
                    "kaiser" => morph.kaiser = value != 0,
                    "superman" => morph.superman = value != 0,
                    _ => {}
                }
            }
        }

        // 원본: 마지막 대입이 남는다. 1x1 이 아닌 프레임을 찾으면 break.
        let mut frame = BitmapOriginRef::default();
        for action in ["stand", "walk", "fly"] {
            let base = vec![action.to_string()];
            let resolved = child(image, action)
                .and_then(|action_node| child(action_node, "0"))
                .map(|node| bitmap_origin(image, &base, node))
                .unwrap_or_default();
            let bigger_than_placeholder = resolved
                .png
                .as_ref()
                .is_some_and(|png| png.width != 1 || png.height != 1);
            frame = resolved;
            if bigger_than_placeholder {
                break;
            }
        }
        morph.default = frame;

        Some(morph)
    }
}

/// `Regex.Match(node.Text, @"^(\d+)\.img$")` + `Int32.TryParse`.
pub fn morph_id(name: &str) -> Option<i32> {
    let stem = name.strip_suffix(".img")?;
    if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    stem.parse::<i32>().ok()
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

    fn canvas(width: i32, height: i32) -> ImageValue {
        ImageValue::Png(PngRef {
            width,
            height,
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
    fn id_requires_ascii_digits_and_img_suffix() {
        assert_eq!(morph_id("0001.img"), Some(1));
        assert_eq!(morph_id("12.img"), Some(12));
        assert_eq!(morph_id("0000.img"), Some(0));
        assert_eq!(morph_id("12"), None);
        assert_eq!(morph_id("a.img"), None);
        assert_eq!(morph_id("99999999999.img"), None, "Int32 범위 초과");
    }

    #[test]
    fn info_and_default_frame_follow_original_loop() {
        let image = parent(
            "0001.img",
            vec![
                parent(
                    "info",
                    vec![
                        leaf("speed", ImageValue::Int(80)),
                        leaf("fs", ImageValue::Float(10.4)),
                        leaf("noCancelDamage", ImageValue::Int(1)),
                        leaf("superman", ImageValue::Int(0)),
                    ],
                ),
                parent("stand", vec![leaf("0", canvas(1, 1))]),
                parent("walk", vec![leaf("0", canvas(4, 5))]),
                parent("fly", vec![leaf("0", canvas(7, 8))]),
            ],
        );
        let morph = Morph::create_from_node(&image).unwrap();
        assert_eq!(morph.id, 1);
        assert_eq!(morph.speed, 80);
        assert_eq!(morph.fs, 10);
        assert!(morph.no_cancel_damage);
        assert!(!morph.superman);
        let png = morph.default.png.unwrap();
        assert_eq!(
            (png.width, png.height),
            (4, 5),
            "1x1 이 아닌 첫 프레임에서 멈춘다"
        );
    }

    #[test]
    fn all_placeholder_frames_leave_the_last_one() {
        let image = parent(
            "0002.img",
            vec![
                parent("stand", vec![leaf("0", canvas(1, 1))]),
                parent("walk", vec![leaf("0", canvas(1, 1))]),
                parent("fly", vec![leaf("0", canvas(1, 1))]),
            ],
        );
        let morph = Morph::create_from_node(&image).unwrap();
        let png = morph.default.png.unwrap();
        assert_eq!((png.width, png.height), (1, 1));
        assert_eq!(morph.default.origin, (0, 0));
    }
}
