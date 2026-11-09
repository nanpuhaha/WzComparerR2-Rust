//! `Map` — CharaSim 맵 모델 (`WzComparerR2.Common/CharaSim/Map.cs`).
//!
//! # 다른 맵 모델과의 역할 구분
//!
//! | 모델 | 위치 | 용도 |
//! |---|---|---|
//! | [`MapModel`] (이 모듈) | wz-avatar | 툴팁/DB 조회용 메타데이터(링크·BGM·미니맵·life·portal) |
//! | `wz-db::map::MapData` | wz-db | `MapRender/MapData.cs` 포트 — 렌더링용 씬 그래프(발판/타일/오브젝트) |
//! | `wz-db::map_ui` | wz-db | 미니맵/월드맵 **화면 기하·상태** |
//!
//! `MapTooltipRenderer` 가 쓰던 텍스트 전용 부분집합(`MapTooltipFields`,
//! `MapTooltipText`)은 이 모듈로 합쳤다. [`MapModel::text`] 가 같은 줄/필드를
//! 낸다. 파싱은 `Map.CreateFromNode` 한 번뿐이다.
//!
//! # `CreateFromNode` 순서 (원본 그대로)
//!
//! 1. ID — `^(\d{9})\.img$`
//! 2. `info` — `mapMark`/`link`/`barrier`/`barrierArc`/`barrierAut`/`bgm`,
//!    `AFKmob/flyingMob`
//! 3. `link` 대상 맵 이미지 (`lookup` 이 있을 때만) — 없으면 자기 자신
//! 4. `miniMap` — `width`/`height`/`centerX`/`centerY`
//! 5. `Etc/MapObjectInfo.img/<id>` — `mob`/`npc` 목록 (읽었으면 life 의
//!    추가를 막는다)
//! 6. `life` — NPC/몹 목록 + 미니맵 아이콘(NPC 는 `hide` 제외, 몹은 `fly`
//!    여부로 `y`/`cy` 선택)
//! 7. `portal` — `pt` 2/7/10/8/11 별 미니맵 아이콘
//! 8. `illuminantCluster` — `start` 벡터
//!
//! # 원본과 다르게 처리한 지점
//!
//! - `MiniMapNode`(Wz_Node 참조)는 모델에 담지 않고 [`MapModel::has_mini_map`]
//!   으로 존재만 남긴다 (Rust 트리는 노드 참조를 오래 보관하지 않는다).
//! - `link` 대상 이미지/life 는 `lookup` 이 있을 때만 다른 파일을 본다.
//!   `lookup` 이 없으면 원본의 `findNode == null` 경로와 같다.

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node};

use crate::chara_node::{
    child, get_value_i32, get_value_string, resolve_node, resolve_node_path, WzLookup,
};

/// `Map.MiniMapIcon` — 미니맵 위 아이콘 하나.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MiniMapIcon {
    pub x: i32,
    pub y: i32,
    /// `Type` — 0 일반, 1 상점, 2 이벤트, 3 이동/숨김, 4 창고 등.
    pub icon_type: i32,
}

/// `Map` — CharaSim 맵.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapModel {
    pub map_id: i32,
    pub link: Option<i32>,
    pub barrier: i32,
    pub barrier_arc: i32,
    pub barrier_aut: i32,
    pub mini_map_width: i32,
    pub mini_map_height: i32,
    pub mini_map_center_x: i32,
    pub mini_map_center_y: i32,
    /// 원본의 `MiniMapNode != null`.
    pub has_mini_map: bool,
    pub map_mark: Option<String>,
    pub bgm: Option<String>,
    pub mobs: Vec<i32>,
    pub npcs: Vec<i32>,
    pub mini_map_npcs: Vec<MiniMapIcon>,
    pub mini_map_mobs: Vec<MiniMapIcon>,
    pub mini_map_portals: Vec<MiniMapIcon>,
    pub mini_map_illuminant_clusters: Vec<MiniMapIcon>,
}

impl MapModel {
    /// `Map.CreateFromNode(node, findNode, wzf)`.
    ///
    /// `base` 는 `node` 자신의 경로다 (이미지 루트면 빈 슬라이스).
    pub fn create_from_node(
        root: &Node,
        base: &[String],
        node: &Node,
        lookup: Option<&dyn WzLookup>,
    ) -> Option<Self> {
        let map_id = parse_map_id(&node.name)?;
        let own_path = base.to_vec();
        let mut map = MapModel {
            map_id,
            ..Default::default()
        };

        // 2. `info`
        if let Some(info_node) = child(node, "info") {
            if let Some((info, info_path)) = resolve_node_path(root, &own_path, info_node) {
                for prop in info.object_children() {
                    match prop.name.as_ref() {
                        "mapMark" => map.map_mark = get_value_string(Some(prop)),
                        "link" => map.link = optional_i32(prop),
                        "barrier" => map.barrier = get_value_i32(Some(prop), 0),
                        "barrierArc" => map.barrier_arc = get_value_i32(Some(prop), 0),
                        "barrierAut" => map.barrier_aut = get_value_i32(Some(prop), 0),
                        "bgm" => map.bgm = get_value_string(Some(prop)),
                        _ => {}
                    }
                }
                let flying = child(info, "AFKmob")
                    .and_then(|n| child(n, "flyingMob"))
                    .map(|n| get_value_i32(Some(n), 0))
                    .unwrap_or(0);
                if flying != 0 {
                    map.mobs.push(flying);
                }
                let _ = info_path;
            }
        }

        // 3. `link` 대상 맵 이미지
        let link_owned: Option<Node> = match (map.link, lookup) {
            (Some(link), Some(lookup)) => {
                lookup.find_node(&format!("Map/Map/Map{}/{link:09}.img", link / 100_000_000))
            }
            _ => None,
        };
        let (link_root, link_base): (&Node, Vec<String>) = match &link_owned {
            Some(image) => (image, Vec::new()),
            None => (root, base.to_vec()),
        };
        let link_path = {
            let mut path = link_base.clone();
            path.push(link_root.name.to_string());
            path
        };

        // 4. `miniMap`
        if let Some(mini_map_node) = child(link_root, "miniMap") {
            if let Some((mini_map, _)) = resolve_node_path(link_root, &link_path, mini_map_node) {
                map.has_mini_map = true;
                map.mini_map_width = get_value_i32(child(mini_map, "width"), 0);
                map.mini_map_height = get_value_i32(child(mini_map, "height"), 0);
                map.mini_map_center_x = get_value_i32(child(mini_map, "centerX"), 0);
                map.mini_map_center_y = get_value_i32(child(mini_map, "centerY"), 0);
            }
        }

        // 5. `Etc/MapObjectInfo.img/<id>`
        let map_info =
            lookup.and_then(|lookup| lookup.find_node(&format!("Etc/MapObjectInfo.img/{map_id}")));
        let map_object_info_readied = map_info.is_some();
        if let Some(map_info) = &map_info {
            if let Some(mob_node) = child(map_info, "mob") {
                for value in mob_node.object_children() {
                    map.mobs.push(get_value_i32(Some(value), 0));
                }
            }
            if let Some(npc_node) = child(map_info, "npc") {
                for value in npc_node.object_children() {
                    map.npcs.push(get_value_i32(Some(value), 0));
                }
            }
        }

        // 6. `life`
        let mut mob_can_fly: std::collections::HashMap<i32, bool> =
            std::collections::HashMap::new();
        if let Some(life_node) = child(link_root, "life") {
            if let Some((life, _)) = resolve_node_path(link_root, &link_path, life_node) {
                for entry in life.object_children() {
                    let life_type = get_value_string(child(entry, "type"));
                    let life_id = get_value_i32(child(entry, "id"), 0);
                    if life_id == 0 {
                        continue;
                    }
                    match life_type.as_deref() {
                        Some("n") => {
                            if !map_object_info_readied && !map.npcs.contains(&life_id) {
                                map.npcs.push(life_id);
                            }
                            let mut npc_item = MiniMapIcon {
                                x: get_value_i32(child(entry, "x"), 0),
                                y: get_value_i32(child(entry, "y"), 0),
                                icon_type: 0,
                            };
                            // 0 일반 / 1 상점 / 2 이벤트 / 3 이동 / 4 창고
                            let npc_info = lookup.and_then(|lookup| {
                                lookup.find_node(&format!("Npc/{life_id:07}.img/info"))
                            });
                            if let Some(npc_info) = &npc_info {
                                let mini_map_type =
                                    get_value_i32(child(npc_info, "miniMapType"), 0);
                                if get_value_i32(child(npc_info, "shop"), 0) != 0
                                    || mini_map_type == 1
                                {
                                    npc_item.icon_type = 1;
                                } else if mini_map_type == 2 {
                                    npc_item.icon_type = 2;
                                } else if mini_map_type == 3 {
                                    npc_item.icon_type = 3;
                                } else if get_value_i32(child(npc_info, "trunkPut"), -1) != -1 {
                                    npc_item.icon_type = 4;
                                }
                            }
                            let hide = get_value_i32(child(entry, "hide"), 0) != 0
                                || npc_info
                                    .as_ref()
                                    .map(|npc| get_value_i32(child(npc, "hide"), 0) != 0)
                                    .unwrap_or(false);
                            if !hide {
                                map.mini_map_npcs.push(npc_item);
                            }
                        }
                        Some("m") => {
                            if !map_object_info_readied && !map.mobs.contains(&life_id) {
                                map.mobs.push(life_id);
                            }
                            // `mobNode.FindNodeByPath("fly") != null` — 몹 이미지
                            // 전체가 아니라 `fly` 노드만 조회한다 (캐시 효율).
                            let can_fly = *mob_can_fly.entry(life_id).or_insert_with(|| {
                                lookup
                                    .and_then(|lookup| {
                                        lookup.find_node(&format!("Mob/{life_id:07}.img/fly"))
                                    })
                                    .is_some()
                            });
                            map.mini_map_mobs.push(MiniMapIcon {
                                x: get_value_i32(child(entry, "x"), 0),
                                y: get_value_i32(child(entry, if can_fly { "y" } else { "cy" }), 0),
                                icon_type: 0,
                            });
                        }
                        _ => {}
                    }
                }
            }
        }

        // 7. `portal`
        if let Some(portal_node) = child(link_root, "portal") {
            if let Some((portal_root, _)) = resolve_node_path(link_root, &link_path, portal_node) {
                for portal in portal_root.object_children() {
                    let mut item = MiniMapIcon {
                        x: get_value_i32(child(portal, "x"), 0),
                        y: get_value_i32(child(portal, "y"), 0),
                        icon_type: 0,
                    };
                    match get_value_i32(child(portal, "pt"), -1) {
                        2 | 7 => {
                            item.icon_type =
                                if get_value_i32(child(portal, "enchantPortal"), 0) != 0 {
                                    1
                                } else {
                                    0
                                };
                            map.mini_map_portals.push(item);
                        }
                        10 => {
                            let to_map = get_value_i32(child(portal, "tm"), 0);
                            let to_name = get_value_string(child(portal, "tn"));
                            item.icon_type = if to_map == map.map_id
                                || (to_map == 999_999_999
                                    && to_name.as_deref().is_some_and(|name| !name.is_empty()))
                            {
                                2
                            } else {
                                3
                            };
                            map.mini_map_portals.push(item);
                        }
                        8 | 11 => {
                            item.icon_type = 3;
                            if get_value_i32(child(portal, "shownAtMinimap"), 0) != 0 {
                                map.mini_map_portals.push(item);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        // 8. `illuminantCluster`
        if let Some(cluster_node) = child(link_root, "illuminantCluster") {
            if let Some((clusters, _)) = resolve_node_path(link_root, &link_path, cluster_node) {
                for cluster in clusters.object_children() {
                    if let Some(ImageValue::Vector(start)) = child(cluster, "start")
                        .and_then(|n| resolve_node(link_root, &link_path, n))
                        .and_then(|n| n.value.as_ref())
                    {
                        map.mini_map_illuminant_clusters.push(MiniMapIcon {
                            x: start.x,
                            y: start.y,
                            icon_type: 0,
                        });
                    }
                }
            }
        }

        Some(map)
    }

    /// `MapTooltipRenderer` 가 참조하는 문자열 묶음.
    ///
    /// `link` 폴백은 호출자가 `StringLinker.StringMap` 에서 미리 처리한다.
    pub fn text(
        &self,
        street: Option<String>,
        map_name: Option<String>,
        desc: Option<String>,
        mob_names: &dyn Fn(i32) -> Option<String>,
        npc_names: &dyn Fn(i32) -> Option<String>,
    ) -> MapTooltipText {
        MapTooltipText {
            street: street.unwrap_or_else(|| "(null)".into()),
            map_name: map_name.unwrap_or_else(|| "(null)".into()),
            id_text: format!("ID:{}", self.map_id),
            desc,
            bgm: self.bgm.clone().filter(|s| !s.is_empty()),
            mobs: self
                .mobs
                .iter()
                .map(|id| (*id, mob_names(*id).unwrap_or_else(|| "(null)".into())))
                .collect(),
            npcs: self
                .npcs
                .iter()
                .map(|id| (*id, npc_names(*id).unwrap_or_else(|| "(null)".into())))
                .collect(),
        }
    }
}

/// 렌더러가 참조하는 문자열 묶음 (`MapTooltipText`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapTooltipText {
    /// `GetMapName` 의 두 줄 (street, mapName). 없으면 `(null)`.
    pub street: String,
    pub map_name: String,
    pub id_text: String,
    pub desc: Option<String>,
    pub bgm: Option<String>,
    /// `(id, name)`; 이름이 없으면 `(null)`.
    pub mobs: Vec<(i32, String)>,
    pub npcs: Vec<(i32, String)>,
}

/// `^(\d{9})\.img$`.
pub fn parse_map_id(text: &str) -> Option<i32> {
    let digits = text.strip_suffix(".img")?;
    if digits.len() != 9 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `GetValueEx<int?>` — 노드가 없거나 값이 없으면 `None`.
fn optional_i32(node: &Node) -> Option<i32> {
    match &node.value {
        None => None,
        Some(ImageValue::Int(v)) => Some(*v),
        Some(ImageValue::Short(v)) => Some(i32::from(*v)),
        Some(ImageValue::Uint(v)) => Some(*v as i32),
        Some(ImageValue::Long(v)) => i32::try_from(*v).ok(),
        Some(ImageValue::Str(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

/// `Map` 를 JSON 으로 — CLI(`wz map-model`)와 파리티 테스트 공용.
pub fn map_model_json(map: &MapModel) -> serde_json::Value {
    let icons = |icons: &[MiniMapIcon]| {
        icons
            .iter()
            .map(|icon| {
                serde_json::json!({
                    "x": icon.x,
                    "y": icon.y,
                    "type": icon.icon_type,
                })
            })
            .collect::<Vec<_>>()
    };
    serde_json::json!({
        "id": map.map_id,
        "link": map.link,
        "barrier": map.barrier,
        "barrier_arc": map.barrier_arc,
        "barrier_aut": map.barrier_aut,
        "has_mini_map": map.has_mini_map,
        "mini_map_width": map.mini_map_width,
        "mini_map_height": map.mini_map_height,
        "mini_map_center_x": map.mini_map_center_x,
        "mini_map_center_y": map.mini_map_center_y,
        "map_mark": map.map_mark,
        "bgm": map.bgm,
        "mobs": map.mobs,
        "npcs": map.npcs,
        "mini_map_npcs": icons(&map.mini_map_npcs),
        "mini_map_mobs": icons(&map.mini_map_mobs),
        "mini_map_portals": icons(&map.mini_map_portals),
        "mini_map_illuminant_clusters": icons(&map.mini_map_illuminant_clusters),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn reads_info_minimap_and_life_without_lookup() {
        let root = parent(
            "000010000.img",
            vec![
                parent(
                    "info",
                    vec![
                        leaf("bgm", ImageValue::Str("Bgm00/GoPicnic".into())),
                        leaf("barrier", ImageValue::Int(5)),
                        leaf("link", ImageValue::Int(0)),
                        parent("AFKmob", vec![leaf("flyingMob", ImageValue::Int(100))]),
                    ],
                ),
                parent(
                    "miniMap",
                    vec![
                        leaf("width", ImageValue::Int(300)),
                        leaf("height", ImageValue::Int(200)),
                        leaf("centerX", ImageValue::Int(10)),
                        leaf("centerY", ImageValue::Int(20)),
                    ],
                ),
                parent(
                    "life",
                    vec![
                        life("0", "n", 2000, 1, 2),
                        life("1", "m", 100100, 3, 4),
                        life("2", "m", 100100, 5, 6),
                        life("3", "x", 9, 0, 0),
                        life("4", "m", 0, 7, 8),
                    ],
                ),
                parent(
                    "portal",
                    vec![
                        portal("0", 2, 0, 0, None, None, None),
                        portal("1", 10, 0, 0, Some(1000), None, None),
                        portal("2", 10, 0, 0, Some(999_999_999), Some("마을"), None),
                        portal("3", 11, 0, 0, None, None, None),
                        portal("4", 11, 1, 1, None, None, Some(1)),
                    ],
                ),
            ],
        );
        let map = MapModel::create_from_node(&root, &[], &root, None).expect("맵");
        assert_eq!(map.map_id, 10000);
        assert_eq!(map.link, Some(0));
        assert_eq!(map.barrier, 5);
        assert_eq!(map.bgm.as_deref(), Some("Bgm00/GoPicnic"));
        assert_eq!(map.mobs, vec![100, 100100]);
        assert_eq!(map.npcs, vec![2000]);
        assert!(map.has_mini_map);
        assert_eq!(
            (
                map.mini_map_width,
                map.mini_map_height,
                map.mini_map_center_x,
                map.mini_map_center_y
            ),
            (300, 200, 10, 20)
        );
        assert_eq!(map.mini_map_npcs.len(), 1);
        assert_eq!(map.mini_map_npcs[0].icon_type, 0);
        assert_eq!(map.mini_map_mobs.len(), 2);
        // `fly` 가 없으므로 `cy` 를 읽는다.
        assert_eq!(map.mini_map_mobs[0].y, 104);
        assert_eq!(map.mini_map_mobs[1].y, 106);
        // pt 2 → 추가, pt 10(다른 맵) → type 3, pt 10(자기/999999999+이름) → type 2,
        // pt 11(shownAtMinimap 없음) → 제외, pt 11(1) → type 3.
        assert_eq!(map.mini_map_portals.len(), 4);
        assert_eq!(map.mini_map_portals[0].icon_type, 0);
        assert_eq!(map.mini_map_portals[1].icon_type, 3);
        assert_eq!(map.mini_map_portals[2].icon_type, 2);
        assert_eq!(map.mini_map_portals[3].icon_type, 3);
    }

    fn life(name: &str, kind: &str, id: i32, x: i32, y: i32) -> Node {
        parent(
            name,
            vec![
                leaf("type", ImageValue::Str(kind.into())),
                leaf("id", ImageValue::Int(id)),
                leaf("x", ImageValue::Int(x)),
                leaf("y", ImageValue::Int(y)),
                leaf("cy", ImageValue::Int(y + 100)),
            ],
        )
    }

    fn portal(
        name: &str,
        pt: i32,
        x: i32,
        y: i32,
        tm: Option<i32>,
        tn: Option<&str>,
        shown_at_minimap: Option<i32>,
    ) -> Node {
        let mut children = vec![
            leaf("pt", ImageValue::Int(pt)),
            leaf("x", ImageValue::Int(x)),
            leaf("y", ImageValue::Int(y)),
        ];
        if let Some(tm) = tm {
            children.push(leaf("tm", ImageValue::Int(tm)));
        }
        if let Some(tn) = tn {
            children.push(leaf("tn", ImageValue::Str(tn.into())));
        }
        if let Some(shown) = shown_at_minimap {
            children.push(leaf("shownAtMinimap", ImageValue::Int(shown)));
        }
        parent(name, children)
    }

    #[test]
    fn parses_exactly_nine_digit_map_id() {
        assert_eq!(parse_map_id("000010000.img"), Some(10_000));
        assert_eq!(parse_map_id("10000.img"), None);
        assert_eq!(parse_map_id("0001000000.img"), None);
        assert_eq!(parse_map_id("000010000"), None);
    }

    #[test]
    fn text_formats_missing_names() {
        let map = MapModel {
            map_id: 123,
            bgm: Some("".into()),
            mobs: vec![1],
            npcs: vec![],
            ..Default::default()
        };
        let text = map.text(None, None, None, &|_| None, &|_| None);
        assert_eq!(text.street, "(null)");
        assert_eq!(text.map_name, "(null)");
        assert_eq!(text.id_text, "ID:123");
        assert_eq!(text.bgm, None);
        assert_eq!(text.mobs, vec![(1, "(null)".to_string())]);
    }
}
