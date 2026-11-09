//! `Npc` — CharaSim NPC 모델 (`WzComparerR2.Common/CharaSim/Npc.cs`).
//!
//! 원본은 `illustration2` 를 GDI `Bitmap` 합성으로 만든다. macOS 에서는 픽셀을
//! 만들 수 없으므로 여기서는 각 프레임의 [`BitmapOriginRef`] 와 **합성에 쓰이는
//! draw 좌표**만 남긴다.
//!
//! # 원본과 다르게 처리한 지점
//!
//! - **`illustration2`** — `base` 와 `face/*` 의 PNG 디스크립터 + origin 을
//!   남기고, `baseOrigin != Point.Empty` 이면 `baseOrigin - faceOrigin` 을
//!   `draw_x/draw_y` 로 기록한다. `combined` 는 원본이 합성 비트맵을 만들었는지
//!   여부다.
//! - **Spine** — `GetSpineDefaultFunc` 는 하네스/CLI 에서 null 이므로 항상
//!   건너뛴다 (원본도 null 이면 곧바로 PNG 경로로 간다).
//! - **`Default`** — 원본은 `Bitmap != null` 로 판정한다. 여기서는 `PngRef`
//!   존재로 같은 규칙을 쓴다. `_outlink` 는 [`WzLookup`] 으로 해석한다
//!   (이 클라이언트 NPC 프레임 대부분이 `Npc/_Canvas/...` 를 가리킨다).
//!
//! # `CreateFromNode` 순서 (그대로 유지)
//!
//! 1. 노드 텍스트 `^(\d{7})\.img$` → ID
//! 2. `info`(UOL 해석) 순회 — shop/link/component/default/illustration2
//! 3. `Default` 가 비어 있으면 `stand/0` → `move/0` → `fly/0`

use wz_core::image::Node;

use crate::chara_node::{
    bitmap_origin_with, child, get_value_i32, resolve_node, BitmapOriginRef, WzLookup,
};
use crate::mob::find_path;

/// `Illustration2Bitmaps` 한 장.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NpcIllustration {
    pub frame: BitmapOriginRef,
    /// `baseOrigin.X - faceOrigin.X` (원본 `Graphics.DrawImageUnscaled` 좌표).
    pub draw_x: i32,
    pub draw_y: i32,
    /// 원본이 base 위에 face 를 합성했는지 (`baseOrigin != Point.Empty`).
    pub combined: bool,
}

/// `Npc` — CharaSim NPC.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Npc {
    pub id: i32,
    pub shop: bool,
    pub link: Option<i32>,
    pub is_component_npc: bool,
    pub default_frame: BitmapOriginRef,
    /// `Illustration2BaseBitmap` 이 있을 때만 `Some` (1x1 은 제외).
    pub illustration2_base: Option<BitmapOriginRef>,
    /// `baseOrigin` — base 가 유효할 때의 `Origin`.
    pub illustration2_base_origin: (i32, i32),
    pub illustration2_bitmaps: Vec<NpcIllustration>,
    pub illustration_index: usize,
}

impl Npc {
    /// `new Npc(...)` — 원본 생성자의 기본값.
    pub fn new() -> Self {
        Self {
            id: -1,
            ..Self::default()
        }
    }

    /// `Npc.CreateFromNode(node, findNode, wzf, getSpineDefaultFunc = null)`.
    pub fn create_from_node(
        root: &Node,
        base: &[String],
        node: &Node,
        lookup: Option<&dyn WzLookup>,
    ) -> Option<Self> {
        let npc_id = parse_npc_id(&node.name)?;
        let mut npc = Npc::new();
        npc.id = npc_id;

        let info = child(node, "info");
        let info_ctx = info.and_then(|info| {
            let mut path = base.to_vec();
            path.push("info".to_string());
            let info = resolve_node(root, &path, info)?;
            Some((info, path))
        });
        if let Some((info, info_path)) = info_ctx {
            for prop in info.object_children() {
                match prop.name.as_ref() {
                    "shop" => npc.shop = get_value_i32(Some(prop), 0) != 0,
                    "link" => npc.link = Some(get_value_i32(Some(prop), 0)),
                    "component" => npc.is_component_npc = true,
                    "default" => {
                        npc.default_frame = bitmap_origin_with(root, &info_path, prop, lookup);
                    }
                    "illustration2" => {
                        npc.parse_illustration2(root, &info_path, prop, lookup);
                    }
                    _ => {}
                }
            }
        }

        // 기본 그림. `Default` 가 비어 있으면 액션 프레임에서 고른다.
        if npc.default_frame.png.is_none() {
            let mut linked_image: Option<Node> = None;
            if let Some(link) = npc.link {
                if let Some(lookup) = lookup {
                    linked_image = lookup.find_image(&format!("Npc/{link:07}.img"));
                }
            }
            let action_root = linked_image.as_ref().unwrap_or(root);
            let mut frame = BitmapOriginRef::default();
            for action in ["stand", "move", "fly"] {
                let path = format!("{action}/0");
                let Some(act_node) = find_path(action_root, &path) else {
                    continue;
                };
                frame = bitmap_origin_with(action_root, &[action.to_string()], act_node, lookup);
                if frame.png.is_some() {
                    break;
                }
            }
            npc.default_frame = frame;
        }

        Some(npc)
    }

    /// `illustration2` 하위 순회.
    fn parse_illustration2(
        &mut self,
        root: &Node,
        info_path: &[String],
        illustration: &Node,
        lookup: Option<&dyn WzLookup>,
    ) {
        let mut base_origin = (0, 0);
        let mut illustration_path = info_path.to_vec();
        illustration_path.push("illustration2".to_string());
        for img in illustration.object_children() {
            match img.name.as_ref() {
                "base" => {
                    let frame = bitmap_origin_with(root, &illustration_path, img, lookup);
                    if let Some(png) = &frame.png {
                        if !(png.width == 1 && png.height == 1) {
                            self.illustration2_base = Some(frame.clone());
                            base_origin = frame.origin;
                        }
                    }
                }
                "face" => {
                    // `spine` 은 `GetSpineDefaultFunc` 가 있을 때만 쓰인다.
                    let mut face_path = illustration_path.clone();
                    face_path.push("face".to_string());
                    for face in img.object_children() {
                        let frame = bitmap_origin_with(root, &face_path, face, lookup);
                        let Some(png) = &frame.png else {
                            continue;
                        };
                        if png.width == 1 && png.height == 1 {
                            continue;
                        }
                        if base_origin != (0, 0) {
                            self.illustration2_bitmaps.push(NpcIllustration {
                                draw_x: base_origin.0 - frame.origin.0,
                                draw_y: base_origin.1 - frame.origin.1,
                                combined: true,
                                frame,
                            });
                        } else {
                            self.illustration2_bitmaps.push(NpcIllustration {
                                frame,
                                ..NpcIllustration::default()
                            });
                        }
                    }
                }
                _ => {}
            }
        }

        self.illustration2_base_origin = base_origin;
        if self.illustration2_bitmaps.is_empty() {
            // 원본은 base(null 포함) 를 그대로 한 장 추가한다.
            self.illustration2_bitmaps.push(NpcIllustration {
                frame: self.illustration2_base.clone().unwrap_or_default(),
                ..NpcIllustration::default()
            });
        }
        self.illustration_index = 0;
    }

    /// `IllustIndex` setter — 목록 크기로 clamp.
    pub fn set_illustration_index(&mut self, value: usize) {
        if self.illustration2_bitmaps.is_empty() {
            self.illustration_index = 0;
        } else {
            self.illustration_index = value.min(self.illustration2_bitmaps.len() - 1);
        }
    }
}

/// 노드 텍스트에서 NPC ID 파싱 (`^(\d{7})\.img$`).
pub fn parse_npc_id(text: &str) -> Option<i32> {
    let digits = text.strip_suffix(".img")?;
    if digits.len() != 7 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `Npc` 를 JSON 으로 — CLI(`wz npc-model`)와 파리티 테스트 공용.
pub fn npc_model_json(npc: &Npc) -> serde_json::Value {
    serde_json::json!({
        "id": npc.id,
        "shop": npc.shop,
        "link": npc.link,
        "is_component_npc": npc.is_component_npc,
        "default": origin_json(&npc.default_frame),
        "illustration2_base": npc.illustration2_base.as_ref().map(origin_json),
        "illustration2_base_origin": [npc.illustration2_base_origin.0, npc.illustration2_base_origin.1],
        "illustration2_bitmaps": npc.illustration2_bitmaps.iter().map(|item| {
            serde_json::json!({
                "frame": origin_json(&item.frame),
                "draw_x": item.draw_x,
                "draw_y": item.draw_y,
                "combined": item.combined,
            })
        }).collect::<Vec<_>>(),
        "illustration_index": npc.illustration_index,
    })
}

fn origin_json(frame: &BitmapOriginRef) -> serde_json::Value {
    let png = frame.png.as_ref();
    serde_json::json!({
        "has_png": png.is_some(),
        "width": png.map(|p| p.width).unwrap_or(0),
        "height": png.map(|p| p.height).unwrap_or(0),
        "origin_x": frame.origin.0,
        "origin_y": frame.origin.1,
    })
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

    fn int(name: &str, value: i32) -> Node {
        leaf(name, ImageValue::Int(value))
    }

    fn canvas(name: &str, w: i32, h: i32, ox: i32, oy: i32) -> Node {
        let mut node = leaf(
            name,
            ImageValue::Png(PngRef {
                width: w,
                height: h,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 1,
                offset: 0,
                sub_property: None,
            }),
        );
        node.children.push(leaf(
            "origin",
            ImageValue::Vector(wz_core::image::Vec2 { x: ox, y: oy }),
        ));
        node
    }

    #[test]
    fn parses_npc_id() {
        assert_eq!(parse_npc_id("0002000.img"), Some(2_000));
        assert_eq!(parse_npc_id("2000.img"), None);
        assert_eq!(parse_npc_id("0002000"), None);
    }

    #[test]
    fn create_reads_info_and_default() {
        let root = parent(
            "0002000.img",
            vec![
                parent(
                    "info",
                    vec![
                        int("shop", 1),
                        int("link", 0),
                        parent("component", vec![]),
                        canvas("default", 20, 30, 5, -6),
                    ],
                ),
                parent("stand", vec![canvas("0", 1, 1, 0, 0)]),
            ],
        );
        let npc = Npc::create_from_node(&root, &[], &root, None).expect("NPC");
        assert_eq!(npc.id, 2_000);
        assert!(npc.shop);
        assert_eq!(npc.link, Some(0));
        assert!(npc.is_component_npc);
        assert_eq!(
            npc.default_frame
                .png
                .as_ref()
                .map(|png| (png.width, png.height)),
            Some((20, 30))
        );
        assert_eq!(npc.default_frame.origin, (5, -6));
        assert!(npc.illustration2_bitmaps.is_empty());
    }

    #[test]
    fn illustration2_composes_draw_offset_and_falls_back_to_base() {
        let root = parent(
            "0002001.img",
            vec![
                parent(
                    "info",
                    vec![parent(
                        "illustration2",
                        vec![
                            canvas("base", 100, 80, 50, 40),
                            parent(
                                "face",
                                vec![canvas("0", 20, 20, 10, 10), canvas("1", 1, 1, 0, 0)],
                            ),
                        ],
                    )],
                ),
                parent("stand", vec![canvas("0", 30, 40, 15, 20)]),
            ],
        );
        let npc = Npc::create_from_node(&root, &[], &root, None).expect("NPC");
        assert_eq!(npc.illustration2_base_origin, (50, 40));
        assert_eq!(npc.illustration2_bitmaps.len(), 1);
        let item = &npc.illustration2_bitmaps[0];
        assert!(item.combined);
        assert_eq!((item.draw_x, item.draw_y), (40, 30));
        assert_eq!(item.frame.origin, (10, 10));
        // info/default 가 없으므로 stand/0 이 기본 그림.
        assert_eq!(npc.default_frame.origin, (15, 20));

        // base 가 1x1 이면 baseOrigin 은 Empty 로 남고 face 는 단독이 된다.
        let fallback_root = parent(
            "0002002.img",
            vec![parent(
                "info",
                vec![parent(
                    "illustration2",
                    vec![
                        canvas("base", 1, 1, 1, 1),
                        parent("face", vec![canvas("0", 20, 20, 10, 10)]),
                    ],
                )],
            )],
        );
        let npc = Npc::create_from_node(&fallback_root, &[], &fallback_root, None).expect("NPC");
        assert_eq!(npc.illustration2_base, None);
        assert_eq!(npc.illustration2_base_origin, (0, 0));
        assert_eq!(npc.illustration2_bitmaps.len(), 1);
        assert!(!npc.illustration2_bitmaps[0].combined);
    }
}
