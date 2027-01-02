// wz-gui — 비동기 I/O 및 백그라운드 파싱.
//
// `docs/gui-architecture.md` §5: UI 스레드는 블로킹 I/O 를 하지 않는다.
// 워커 스레드가 결과를 채널로 보내고, UI 스레드는 `poll_load_result` 로
// 매 프레임 폴링한다.

use super::*;
use crate::state::AppState;
use wz_db::MapData;

// ── 파일 열기 ─────────────────────────────────────────────────────────

fn reactor_origin(png: &wz_core::image::PngRef) -> (i32, i32) {
    let Some(sub) = &png.sub_property else {
        return (0, 0);
    };
    for child in &sub.children {
        if child.name.as_ref() == "origin" {
            if let Some(wz_core::image::ImageValue::Vector(v)) = &child.value {
                return (v.x, v.y);
            }
        }
    }
    (0, 0)
}

pub fn load_skill_view(
    root: &std::path::Path,
    id: i32,
    ani_path: &str,
) -> Option<crate::skill::SkillView> {
    let image_name = format!("{}.img", crate::skill::skill_image_name(id));
    let base = root.join("Skill").join("_Canvas");
    for entry in std::fs::read_dir(base).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("wz") {
            continue;
        }
        let Ok(archive) = wz_core::WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        let Some(image_entry) = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some(image_name.as_str()))
        else {
            continue;
        };
        let Some(offset) = image_entry.offset else {
            continue;
        };
        let Ok(node) = archive.parse_image_at(offset) else {
            continue;
        };
        // 동작은 `hit/0` 처럼 여러 마디일 수 있다.
        let path = format!("skill/{id:07}/{ani_path}");
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let Some(target) = helper_path(&node, &segments) else {
            continue;
        };
        let source = archive.source().clone();
        let mut frames = Vec::new();
        let mut delays = Vec::new();
        let mut children: Vec<&wz_core::image::Node> = target
            .object_children()
            .iter()
            .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
            .collect();
        children.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
        if children.is_empty() {
            if let Some((w, h, rgba)) = decode_canvas_node(root, target, &source) {
                frames.push(crate::skill::SkillFrame {
                    width: w,
                    height: h,
                    rgba,
                    origin: node_origin(target),
                });
                delays.push(node_scalar_int(target, "delay").unwrap_or(100).max(20) as u32);
            }
        } else {
            for child in children {
                let Some((w, h, rgba)) = decode_canvas_node(root, child, &source) else {
                    continue;
                };
                frames.push(crate::skill::SkillFrame {
                    width: w,
                    height: h,
                    rgba,
                    origin: node_origin(child),
                });
                delays.push(node_scalar_int(child, "delay").unwrap_or(100).max(20) as u32);
            }
        }
        if frames.is_empty() {
            return None;
        }
        return Some(crate::skill::SkillView {
            id,
            x: 0,
            y: 0,
            flip: false,
            frames,
            delays,
        });
    }
    None
}

fn node_vector(node: &wz_core::image::Node, key: &str) -> Option<(i32, i32)> {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == key)
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Vector(v)) => Some((v.x, v.y)),
            _ => None,
        })
}

fn node_text(node: &wz_core::image::Node, key: &str) -> Option<String> {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == key)
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
            _ => None,
        })
}

pub fn load_worldmap_view(
    root: &std::path::Path,
    name: &str,
) -> Option<crate::worldmap::WorldMapView> {
    let image_name = format!("{name}.img");
    let dir = root.join("Map").join("WorldMap");
    let (node, source) = find_image_in_dir(&dir, &image_name)?;
    let resources = load_worldmap_resources(root);
    Some(parse_worldmap_node_with(
        root, name, &node, &source, &resources,
    ))
}

/// 현재 맵을 담은 월드맵 이름 (`UIWorldMap.JumpToCurrentMap`).
///
/// 85개 이미지의 `MapList`/`parentMap` 만 파싱해 가장 깊은 parent 체인의
/// 월드맵을 고른다. 어느 월드맵에도 없으면 `None`.
pub fn find_worldmap_for_map(root: &std::path::Path, map_id: i32) -> Option<String> {
    let names = crate::worldmap::list_worldmaps(root);
    if names.is_empty() {
        return None;
    }
    let dir = root.join("Map").join("WorldMap");
    let mut parents = Vec::with_capacity(names.len());
    let mut contains = Vec::with_capacity(names.len());
    for name in &names {
        let summary = find_image_in_dir(&dir, &format!("{name}.img")).map(|(node, _)| {
            let parent = helper_path(&node, &["info", "parentMap"]).and_then(|n| match &n.value {
                Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
                _ => None,
            });
            let mut map_nos = Vec::new();
            if let Some(list) = helper_path(&node, &["MapList"]) {
                for spot in list.object_children() {
                    let Some(map_no) = spot
                        .object_children()
                        .iter()
                        .find(|c| c.name.as_ref() == "mapNo")
                    else {
                        continue;
                    };
                    for child in map_no.object_children() {
                        if let Some(wz_core::image::ImageValue::Int(value)) = &child.value {
                            map_nos.push(*value);
                        }
                    }
                }
            }
            (parent, map_nos)
        });
        match summary {
            Some((parent, map_nos)) => {
                parents.push(parent);
                contains.push(map_nos.contains(&map_id));
            }
            None => {
                parents.push(None);
                contains.push(false);
            }
        }
    }
    if !contains.iter().any(|hit| *hit) {
        return None;
    }
    wz_db::map_ui::worldmap_jump_target(&names, &parents, &contains)
        .and_then(|index| names.get(index).cloned())
}

/// 월드맵 공용 리소스 (`Map/MapHelper.img/worldMap/*`) 와 표시 이름 사전.
#[derive(Default)]
struct WorldMapResources {
    map_images: std::collections::BTreeMap<i32, crate::worldmap::WorldMapTexture>,
    cur_pos: Option<crate::worldmap::WorldMapTexture>,
    border: Option<crate::worldmap::WorldMapTexture>,
    display_names: std::collections::HashMap<String, String>,
}

fn load_worldmap_resources(root: &std::path::Path) -> WorldMapResources {
    let mut resources = WorldMapResources::default();
    if let Some((helper, source)) = find_map_helper(root) {
        if let Some(map_image) = helper_path(&helper, &["worldMap", "mapImage"]) {
            for child in map_image.object_children() {
                let Ok(spot_type) = child.name.as_ref().parse::<i32>() else {
                    continue;
                };
                if let Some(texture) = worldmap_texture(root, child, &source) {
                    resources.map_images.insert(spot_type, texture);
                }
            }
        }
        if let Some(cur_pos) = helper_path(&helper, &["worldMap", "curPos", "0"]) {
            resources.cur_pos = worldmap_texture(root, cur_pos, &source);
        }
    }
    resources.display_names = load_worldmap_display_names(root);
    resources.border = load_worldmap_border(root);
    resources
}

/// 월드맵 창 배경 `UIWindow2.img/WorldMap/Border/0`(원본 `UIWorldMap` 의 `canvasBackTexture`).
/// `WorldMap` 이름이 여러 번 나오므로 `Border` 를 가진 노드를 고른다.
fn load_worldmap_border(root: &std::path::Path) -> Option<crate::worldmap::WorldMapTexture> {
    let (ui, source) = find_image_in_dir(&root.join("UI"), "UIWindow2.img")?;
    let node = ui
        .object_children()
        .iter()
        .filter(|child| child.name.as_ref() == "WorldMap")
        .find_map(|child| helper_path(child, &["Border", "0"]))?;
    worldmap_texture(root, node, &source)
}

/// `UIWorldMap.LoadWzResource` 의 `combo:worldSearch`/`regionSearch*` 이름 사전.
fn load_worldmap_display_names(
    root: &std::path::Path,
) -> std::collections::HashMap<String, String> {
    let mut names = std::collections::HashMap::new();
    let Some((ui, _)) = find_image_in_dir(&root.join("UI"), "UIWindow2.img") else {
        return names;
    };
    // `WorldMap` 이름이 여러 번 나올 수 있으므로 `combo:worldSearch` 를 가진
    // 노드를 고른다 (원본 `FindNodeByPath` 와 동일한 대상).
    let Some(world_map) = ui
        .object_children()
        .iter()
        .filter(|child| child.name.as_ref() == "WorldMap")
        .find(|child| helper_path(child, &["combo:worldSearch", "contents"]).is_some())
    else {
        return names;
    };
    for search in [
        "combo:worldSearch",
        "combo:regionSearch1",
        "combo:regionSearch2",
        "combo:regionSearch3",
    ] {
        let Some(contents) = helper_path(world_map, &[search, "contents"]) else {
            continue;
        };
        for unit in contents
            .object_children()
            .iter()
            .flat_map(|n| n.object_children())
        {
            let data = node_text(unit, "data");
            let string = node_text(unit, "string");
            if let (Some(data), Some(string)) = (data, string) {
                names.insert(data, string);
            }
        }
    }
    names
}

/// `String/WorldMap.img/<접미사>/name`. 이 클라이언트에는 없을 수 있다.
fn load_worldmap_string_name(root: &std::path::Path, map_name: &str) -> Option<String> {
    let suffix = map_name.strip_prefix("WorldMap")?;
    let (image, _) = find_image_in_dir(&root.join("String"), "WorldMap.img")?;
    let node = helper_path(&image, &[suffix])?;
    node_text(node, "name")
}

/// 텍스처 + `origin`/`z` (`UIWorldMap.LoadTextureItem`).
///
/// 캔버스 노드의 `origin`/`z` 는 노드 자식이 아니라 PNG sub-property 에 있을
/// 수 있으므로 둘 다 확인한다.
fn canvas_sub_property(
    node: &wz_core::image::Node,
) -> Option<std::sync::Arc<wz_core::image::Node>> {
    node.first_canvas()?.sub_property.clone()
}

fn canvas_int(node: &wz_core::image::Node, key: &str) -> Option<i32> {
    node_scalar_int(node, key)
        .or_else(|| canvas_sub_property(node).and_then(|sub| node_scalar_int(&sub, key)))
}

fn canvas_vector(node: &wz_core::image::Node, key: &str) -> Option<(i32, i32)> {
    node_vector(node, key)
        .or_else(|| canvas_sub_property(node).and_then(|sub| node_vector(&sub, key)))
}

fn worldmap_texture(
    root: &std::path::Path,
    node: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
) -> Option<crate::worldmap::WorldMapTexture> {
    let (width, height, rgba) = decode_canvas_node(root, node, source)?;
    Some(crate::worldmap::WorldMapTexture {
        width,
        height,
        rgba,
        origin: canvas_vector(node, "origin").unwrap_or((0, 0)),
        z: canvas_int(node, "z").unwrap_or(0),
    })
}

#[cfg(test)]
fn parse_worldmap_node(
    root: &std::path::Path,
    name: &str,
    node: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
) -> crate::worldmap::WorldMapView {
    parse_worldmap_node_with(root, name, node, source, &WorldMapResources::default())
}

fn parse_worldmap_node_with(
    root: &std::path::Path,
    name: &str,
    node: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
    resources: &WorldMapResources,
) -> crate::worldmap::WorldMapView {
    // C#: `UseImageNameAsInfoName=false` 면 `info/WorldMap`, 비면 이미지 이름.
    let info_name = helper_path(node, &["info", "WorldMap"]).and_then(|n| match &n.value {
        Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
        _ => None,
    });
    let map_name = info_name.unwrap_or_else(|| name.to_string());
    // C#: `String/WorldMap.img/<WorldMap 접미사>/name` → 사전이 있으면 덮어쓴다.
    let string_display = load_worldmap_string_name(root, &map_name);
    let display_name = resources
        .display_names
        .get(&map_name)
        .cloned()
        .or(string_display)
        .unwrap_or_else(|| map_name.clone());
    let parent_map = helper_path(node, &["info", "parentMap"]).and_then(|n| match &n.value {
        Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
        _ => None,
    });
    let base = helper_path(node, &["BaseImg", "0"]).and_then(|n| worldmap_texture(root, n, source));

    let mut spots = Vec::new();
    if let Some(list) = helper_path(node, &["MapList"]) {
        // KMST 1125: 스팟 인덱스가 연속이 아닐 수 있다.
        let mut children: Vec<&wz_core::image::Node> = list
            .object_children()
            .iter()
            .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
            .collect();
        children.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
        for spot_node in children {
            let vector = node_vector(spot_node, "spot");
            let is_prebb = vector.is_none();
            let spot = vector.unwrap_or_else(|| {
                (
                    node_scalar_int(spot_node, "x").unwrap_or(0),
                    node_scalar_int(spot_node, "y").unwrap_or(0),
                )
            });
            let mut map_nos = Vec::new();
            if let Some(map_no) = spot_node
                .object_children()
                .iter()
                .find(|c| c.name.as_ref() == "mapNo")
            {
                for child in map_no.object_children() {
                    if let Some(value) = match &child.value {
                        Some(wz_core::image::ImageValue::Int(v)) => Some(*v),
                        Some(wz_core::image::ImageValue::Short(v)) => Some(i32::from(*v)),
                        _ => None,
                    } {
                        map_nos.push(value);
                    }
                }
            }
            spots.push(crate::worldmap::WorldMapSpot {
                x: spot.0 as f32,
                y: spot.1 as f32,
                is_prebb,
                spot_type: node_scalar_int(spot_node, "type").unwrap_or(0),
                title: node_text(spot_node, "title"),
                desc: node_text(spot_node, "desc"),
                no_tooltip: node_scalar_int(spot_node, "noToolTip").unwrap_or(0) != 0,
                map_nos,
                path: spot_node
                    .object_children()
                    .iter()
                    .find(|c| c.name.as_ref() == "path")
                    .and_then(|n| worldmap_texture(root, n, source)),
            });
        }
    }

    let mut links = Vec::new();
    if let Some(link_root) = helper_path(node, &["MapLink"]) {
        let mut children: Vec<&wz_core::image::Node> = link_root
            .object_children()
            .iter()
            .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
            .collect();
        children.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
        for link_node in children {
            let link = helper_path(link_node, &["link"]);
            links.push(crate::worldmap::WorldMapLink {
                index: link_node.name.as_ref().parse().unwrap_or(0),
                tooltip: node_text(link_node, "toolTip"),
                desc: node_text(link_node, "desc"),
                link_map: link.and_then(|n| node_text(n, "linkMap")),
                link_img: link
                    .and_then(|n| helper_path(n, &["linkImg"]))
                    .and_then(|n| worldmap_texture(root, n, source)),
            });
        }
    }

    let mut quests = Vec::new();
    if let Some(quest_root) = helper_path(node, &["QuestLimit"]) {
        let mut qnodes: Vec<&wz_core::image::Node> = Vec::new();
        if let Some(default) = quest_root
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == "default")
        {
            qnodes.push(default);
        }
        let mut numeric: Vec<&wz_core::image::Node> = quest_root
            .object_children()
            .iter()
            .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
            .collect();
        numeric.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
        qnodes.extend(numeric);
        for q in qnodes {
            let list = |key: &str| {
                q.object_children()
                    .iter()
                    .find(|c| c.name.as_ref() == key)
                    .map(|n| {
                        n.object_children()
                            .iter()
                            .filter_map(|c| match &c.value {
                                Some(wz_core::image::ImageValue::Int(v)) => Some(*v),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            };
            quests.push(crate::worldmap::WorldMapQuest {
                name: q.name.to_string(),
                base: q
                    .object_children()
                    .iter()
                    .find(|c| c.name.as_ref() == "0")
                    .and_then(|n| worldmap_texture(root, n, source)),
                open_maps: list("openMap"),
                close_maps: list("closeMap"),
                is_default: node_scalar_int(q, "default").unwrap_or(0) != 0,
                quest: node_scalar_int(q, "quest").unwrap_or(0),
                state: node_scalar_int(q, "state").unwrap_or(0),
                close_map_image_type: q
                    .object_children()
                    .iter()
                    .find(|c| c.name.as_ref() == "closeMapImageType")
                    .and_then(|c| match &c.value {
                        Some(wz_core::image::ImageValue::Int(v)) => Some(*v),
                        _ => None,
                    }),
            });
        }
    }
    let mut fogs = Vec::new();
    if let Some(fog_root) = helper_path(node, &["Fog"]) {
        let mut fnodes: Vec<&wz_core::image::Node> = fog_root
            .object_children()
            .iter()
            .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
            .collect();
        fnodes.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
        for f in fnodes {
            let mut image = f
                .object_children()
                .iter()
                .find(|c| c.name.as_ref() == "0")
                .and_then(|n| worldmap_texture(root, n, source));
            if let Some(image) = &mut image {
                // C#: `fog.Img.Origin.Y -= 20; fog.Img.Z = 255;`
                image.origin.1 -= 20;
                image.z = 255;
            }
            fogs.push(crate::worldmap::WorldMapFog {
                name: f.name.to_string(),
                image,
                quest: node_scalar_int(f, "quest").unwrap_or(0),
                state: node_scalar_int(f, "qState").unwrap_or(0),
            });
        }
    }

    crate::worldmap::WorldMapView {
        name: name.to_string(),
        display_name,
        parent_map,
        base,
        spots,
        links,
        quests,
        fogs,
        map_images: resources.map_images.clone(),
        cur_pos: resources.cur_pos.clone(),
        border: resources.border.clone(),
    }
}

fn load_map_tooltips(
    root: &std::path::Path,
    map_id: Option<i32>,
    rects: &[wz_db::MapTooltip],
) -> Vec<crate::state::MapTooltipView> {
    let mut out: Vec<crate::state::MapTooltipView> = rects
        .iter()
        .map(|t| crate::state::MapTooltipView {
            x1: t.x1,
            y1: t.y1,
            x2: t.x2,
            y2: t.y2,
            title: None,
            desc: None,
        })
        .collect();
    let Some(map_id) = map_id else {
        return out;
    };
    let Some((help, _)) = find_image_in_dir(&root.join("String"), "ToolTipHelp.img") else {
        return out;
    };
    for view in &mut out {
        let index = view_index(rects, view);
        let Some(index) = index else {
            continue;
        };
        let id = map_id.to_string();
        let idx = index.to_string();
        if let Some(node) = helper_path(&help, &["Mapobject", &id, &idx]) {
            view.title = node
                .object_children()
                .iter()
                .find(|c| c.name.as_ref() == "Title")
                .and_then(|c| match &c.value {
                    Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
                    _ => None,
                });
            view.desc = node
                .object_children()
                .iter()
                .find(|c| c.name.as_ref() == "Desc")
                .and_then(|c| match &c.value {
                    Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
                    _ => None,
                });
        }
    }
    out
}

fn view_index(rects: &[wz_db::MapTooltip], view: &crate::state::MapTooltipView) -> Option<i32> {
    rects
        .iter()
        .find(|r| r.x1 == view.x1 && r.y1 == view.y1 && r.x2 == view.x2 && r.y2 == view.y2)
        .map(|r| r.index)
}

fn find_map_helper(
    root: &std::path::Path,
) -> Option<(
    wz_core::image::Node,
    std::sync::Arc<dyn wz_pool::ByteSource>,
)> {
    let base = root.join("Map");
    for entry in std::fs::read_dir(base).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("wz") {
            continue;
        }
        let Ok(archive) = wz_core::WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        let Some(image_entry) = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some("MapHelper.img"))
        else {
            continue;
        };
        let Some(offset) = image_entry.offset else {
            continue;
        };
        let Ok(node) = archive.parse_image_at(offset) else {
            continue;
        };
        return Some((node, archive.source().clone()));
    }
    None
}

fn helper_path<'a>(
    node: &'a wz_core::image::Node,
    segments: &[&str],
) -> Option<&'a wz_core::image::Node> {
    let mut cur = node;
    for segment in segments {
        cur = cur
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == *segment)?;
    }
    Some(cur)
}

fn collect_portal_animation(
    root: &std::path::Path,
    node: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
) -> crate::portal::PortalAnimation {
    let target = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "portalStart")
        .unwrap_or(node);
    let mut animation = crate::portal::PortalAnimation::default();
    let mut children: Vec<&wz_core::image::Node> = target
        .object_children()
        .iter()
        .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
        .collect();
    children.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
    if children.is_empty() {
        if let Some((w, h, rgba)) = decode_canvas_node(root, target, source) {
            animation.frames.push(crate::portal::PortalFrame {
                width: w,
                height: h,
                rgba,
                origin: node_origin(target),
            });
            animation
                .delays
                .push(node_scalar_int(target, "delay").unwrap_or(100).max(20) as u32);
        }
        return animation;
    }
    for child in children {
        let Some((w, h, rgba)) = decode_canvas_node(root, child, source) else {
            continue;
        };
        animation.frames.push(crate::portal::PortalFrame {
            width: w,
            height: h,
            rgba,
            origin: node_origin(child),
        });
        animation
            .delays
            .push(node_scalar_int(child, "delay").unwrap_or(100).max(20) as u32);
    }
    animation
}

fn find_obj_image(
    root: &std::path::Path,
    name: &str,
) -> Option<(
    wz_core::image::Node,
    std::sync::Arc<dyn wz_pool::ByteSource>,
)> {
    find_image_in_dir(&root.join("Map").join("Obj").join("_Canvas"), name)
}

fn collect_illuminant_animation(
    root: &std::path::Path,
    node: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
) -> crate::illuminant::IlluminantAnimation {
    let mut animation = crate::illuminant::IlluminantAnimation::default();
    let mut children: Vec<&wz_core::image::Node> = node
        .object_children()
        .iter()
        .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
        .collect();
    children.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
    if children.is_empty() {
        if let Some((w, h, rgba)) = decode_canvas_node(root, node, source) {
            animation.frames.push(crate::illuminant::IlluminantFrame {
                width: w,
                height: h,
                rgba,
                origin: node_origin(node),
            });
            animation
                .delays
                .push(node_scalar_int(node, "delay").unwrap_or(100).max(20) as u32);
        }
        return animation;
    }
    for child in children {
        let Some((w, h, rgba)) = decode_canvas_node(root, child, source) else {
            continue;
        };
        animation.frames.push(crate::illuminant::IlluminantFrame {
            width: w,
            height: h,
            rgba,
            origin: node_origin(child),
        });
        animation
            .delays
            .push(node_scalar_int(child, "delay").unwrap_or(100).max(20) as u32);
    }
    animation
}

fn load_illuminant_view(
    root: &std::path::Path,
    helper: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
    cluster: &wz_db::IlluminantCluster,
) -> Option<crate::illuminant::IlluminantView> {
    let start_index = (cluster.start_point * 2).to_string();
    let end_index = (cluster.end_point * 2 + 1).to_string();
    let start_node = helper_path(helper, &["fieldGimmick", "cluster", &start_index])?;
    let end_node = helper_path(helper, &["fieldGimmick", "cluster", &end_index])?;
    let start_anim = collect_illuminant_animation(root, start_node, source);
    let end_anim = collect_illuminant_animation(root, end_node, source);
    if start_anim.frames.is_empty() && end_anim.frames.is_empty() {
        return None;
    }
    Some(crate::illuminant::IlluminantView {
        name: cluster.name.clone(),
        start: cluster.start,
        end: cluster.end,
        size: cluster.size,
        start_anim,
        end_anim,
    })
}

fn load_portal_view(
    root: &std::path::Path,
    helper: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
    portal: &wz_db::MapPortal,
) -> Option<crate::portal::PortalView> {
    let type_name = crate::portal::type_name(portal.p_type);
    let image_name = if portal.image == 0 {
        "default".to_string()
    } else {
        portal.image.to_string()
    };
    let node = helper_path(helper, &["portal", "game", type_name, &image_name])
        .or_else(|| helper_path(helper, &["portal", "game", type_name]))?;
    let animation = collect_portal_animation(root, node, source);
    if animation.frames.is_empty() {
        return None;
    }
    Some(crate::portal::PortalView {
        id: portal.id,
        portal_type: portal.p_type,
        x: portal.x,
        y: portal.y,
        shown_at_minimap: portal.shown_at_minimap || portal.enchant_portal,
        animation,
    })
}

fn load_minimap_icons(
    root: &std::path::Path,
    helper: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
) -> Option<crate::state::MinimapIcons> {
    let load = |name: &str| {
        helper_path(helper, &["minimap", name])
            .and_then(|node| decode_canvas_node(root, node, source))
    };
    let mut mob = Vec::new();
    if let Some(node) = helper_path(helper, &["minimap", "mob"]) {
        let mut entries: Vec<(i32, &wz_core::image::Node)> = node
            .object_children()
            .iter()
            .filter_map(|child| {
                child
                    .name
                    .as_ref()
                    .parse::<i32>()
                    .ok()
                    .map(|index| (index, child))
            })
            .collect();
        entries.sort_by_key(|(index, _)| *index);
        let max_index = entries.iter().map(|(index, _)| *index).max().unwrap_or(-1);
        if max_index >= 0 {
            mob.resize(max_index as usize + 1, None);
        }
        for (index, child) in entries {
            mob[index as usize] = decode_canvas_node(root, child, source);
        }
    }
    Some(crate::state::MinimapIcons {
        portal: load("portal"),
        enchant_portal: load("enchantportal"),
        hidden_portal: load("hiddenportal"),
        transport: load("transport"),
        npc: load("npc"),
        event_npc: load("eventnpc"),
        shop: load("shop"),
        trunk: load("trunk"),
        arrow_up: load("arrowup"),
        another: load("another"),
        mob,
    })
}

/// 미니맵 창 프레임(`UIWindow2.img/MiniMap/MaxMap`)과 지도 마크(`MapHelper.img/mark/<mapMark>`).
///
/// 원본 `UIMinimapResource` 는 실행 파일 리소스의 같은 그림을 쓴다. 여기서는 데이터에서 읽는다.
/// 조각 하나라도 없으면 프레임 없이(맵 영역만) 그린다.
fn load_minimap_frame(
    root: &std::path::Path,
    map_mark: Option<&str>,
) -> Option<crate::state::MinimapFrame> {
    use wz_db::map_ui::NinePart;
    let mark = map_mark.filter(|m| !m.is_empty()).and_then(|name| {
        let (helper, source) = find_map_helper(root)?;
        helper_path(&helper, &["mark", name])
            .and_then(|node| decode_canvas_node(root, node, &source))
    });
    let (ui, source) = find_image_in_dir(&root.join("UI"), "UIWindow2.img")?;
    let mut parts = Vec::new();
    for part in NinePart::ALL {
        if part == NinePart::C {
            continue;
        }
        let name = match part {
            NinePart::Nw if mark.is_none() => "nw2",
            other => other.wz_name(),
        };
        let node = helper_path(&ui, &["MiniMap", "MaxMap", name])?;
        parts.push((part, decode_canvas_node(root, node, &source)?));
    }
    Some(crate::state::MinimapFrame { parts, mark })
}

/// `Npc/<id>.img/info` 의 미니맵 아이콘 분류 필드.
fn load_npc_icon_info(root: &std::path::Path, id: i32) -> Option<crate::minimap::NpcIconInfo> {
    let (node, _) = find_life_image(root, true, id)?;
    let info = helper_path(&node, &["info"])?;
    Some(crate::minimap::NpcIconInfo {
        hide: node_scalar_int(info, "hide").unwrap_or(0) != 0,
        shop: node_scalar_int(info, "shop").unwrap_or(0) != 0,
        mini_map_type: node_scalar_int(info, "miniMapType").unwrap_or(0),
        trunk_put: info
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == "trunkPut")
            .and_then(|c| match &c.value {
                Some(wz_core::image::ImageValue::Int(v)) => Some(*v),
                _ => None,
            }),
    })
}

/// `Mob/<id>.img/info/minimap`.
fn load_mob_minimap_type(root: &std::path::Path, id: i32) -> Option<i32> {
    let (node, _) = find_life_image(root, false, id)?;
    let info = helper_path(&node, &["info"])?;
    node_scalar_int(info, "minimap")
}

/// 맵 데이터의 포탈/조명/NPC/몹을 미니맵 아이콘으로 분류한다.
fn build_minimap_markers(
    root: &std::path::Path,
    map: &MapData,
) -> Vec<crate::minimap::MinimapIcon> {
    let mut npc_ids = std::collections::BTreeSet::new();
    let mut mob_ids = std::collections::BTreeSet::new();
    for life in &map.life {
        if life.hide {
            continue;
        }
        let Ok(id) = life.id.parse::<i32>() else {
            continue;
        };
        match life.life_type.as_str() {
            "n" | "N" => {
                npc_ids.insert(id);
            }
            "m" | "M" => {
                mob_ids.insert(id);
            }
            _ => {}
        }
    }
    let npc_cache: std::collections::HashMap<i32, Option<crate::minimap::NpcIconInfo>> = npc_ids
        .into_iter()
        .map(|id| (id, load_npc_icon_info(root, id)))
        .collect();
    let mob_cache: std::collections::HashMap<i32, Option<i32>> = mob_ids
        .into_iter()
        .map(|id| (id, load_mob_minimap_type(root, id)))
        .collect();
    crate::minimap::build_icons(map, &|id| npc_cache.get(&id).copied().flatten(), &|id| {
        mob_cache.get(&id).copied().flatten()
    })
}

fn find_life_image(
    root: &std::path::Path,
    npc: bool,
    id: i32,
) -> Option<(
    wz_core::image::Node,
    std::sync::Arc<dyn wz_pool::ByteSource>,
)> {
    let dir = root.join(if npc { "Npc" } else { "Mob" });
    let image = format!("{id:07}.img");
    let mut dirs = vec![dir.clone()];
    dirs.push(dir.join("_Canvas"));
    for base in dirs {
        for entry in std::fs::read_dir(base).ok()?.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("wz") {
                continue;
            }
            let Ok(archive) = wz_core::WzArchive::open(&path) else {
                continue;
            };
            let Ok(tree) = archive.read_tree() else {
                continue;
            };
            let Some(image_entry) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(image.as_str()))
            else {
                continue;
            };
            let Some(offset) = image_entry.offset else {
                continue;
            };
            let Ok(node) = archive.parse_image_at(offset) else {
                continue;
            };
            return Some((node, archive.source().clone()));
        }
    }
    None
}

fn collect_life_animation(
    root: &std::path::Path,
    node: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
    preferred: &[&str],
) -> crate::life::LifeAnimation {
    let mut animation = crate::life::LifeAnimation::default();
    let Some(target) = preferred.iter().find_map(|name| {
        node.object_children()
            .iter()
            .find(|c| c.name.as_ref() == *name)
    }) else {
        return animation;
    };
    let mut children: Vec<&wz_core::image::Node> = target
        .object_children()
        .iter()
        .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
        .collect();
    children.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
    if children.is_empty() {
        if let Some((w, h, rgba)) = decode_canvas_node(root, target, source) {
            animation.frames.push(crate::life::LifeFrame {
                width: w,
                height: h,
                rgba,
                origin: node_origin(target),
            });
            animation
                .delays
                .push(node_scalar_int(target, "delay").unwrap_or(100).max(20) as u32);
        }
        return animation;
    }
    for child in children {
        let Some((w, h, rgba)) = decode_canvas_node(root, child, source) else {
            continue;
        };
        animation.frames.push(crate::life::LifeFrame {
            width: w,
            height: h,
            rgba,
            origin: node_origin(child),
        });
        animation
            .delays
            .push(node_scalar_int(child, "delay").unwrap_or(100).max(20) as u32);
    }
    animation
}

fn load_life_view(root: &std::path::Path, life: &wz_db::MapLife) -> Option<crate::life::LifeView> {
    let npc = matches!(life.kind(), wz_db::LifeKind::Npc);
    let mut id = life.id.parse::<i32>().unwrap_or(0);
    if id == 0 {
        return None;
    }
    let (mut node, mut source) = find_life_image(root, npc, id)?;
    for _ in 0..8 {
        let Some(link) = node
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == "info")
            .and_then(|info| {
                info.object_children()
                    .iter()
                    .find(|c| c.name.as_ref() == "link")
            })
            .and_then(|c| match &c.value {
                Some(wz_core::image::ImageValue::Int(v)) => Some(*v),
                _ => None,
            })
        else {
            break;
        };
        id = link;
        let (linked, linked_source) = find_life_image(root, npc, id)?;
        node = linked;
        source = linked_source;
    }
    let animation = collect_life_animation(root, &node, &source, &["stand", "default"]);
    let walk = collect_life_animation(root, &node, &source, &["move", "walk1"]);
    let hit = collect_life_animation(root, &node, &source, &["hit1", "hit"]);
    let die = collect_life_animation(root, &node, &source, &["die1", "die"]);
    let chase = collect_life_animation(root, &node, &source, &["chase"]);
    let fly = collect_life_animation(root, &node, &source, &["fly"]);
    let mut attacks = Vec::new();
    for animation_name in node.object_children().iter().filter_map(|c| {
        let name = c.name.to_string();
        (name.starts_with("attack") || name.starts_with("skill")).then_some(name)
    }) {
        let animation = collect_life_animation(root, &node, &source, &[animation_name.as_str()]);
        if !animation.frames.is_empty() {
            attacks.push(animation);
        }
    }
    let info = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "info");
    let info_int = |key: &str| info.and_then(|n| node_scalar_int(n, key)).unwrap_or(0) as f32;
    if animation.frames.is_empty() {
        return None;
    }
    let hide_name = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "info")
        .and_then(|info| {
            info.object_children()
                .iter()
                .find(|c| c.name.as_ref() == "hideName")
        })
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Int(v)) => Some(*v != 0),
            _ => None,
        })
        .unwrap_or(false);
    Some(crate::life::LifeView {
        id,
        index: life.index,
        npc,
        x: life.x,
        y: life.y,
        flip: life.flip,
        hidden: life.hide,
        name: None,
        hide_name,
        animation,
        walk,
        hit,
        die,
        chase,
        fly,
        attacks,
        attack_index: 0,
        attack_cooldown: 0.0,
        speed: info_int("speed").max(60.0),
        chase_speed: info_int("chaseSpeed").max(60.0),
        fly_speed: info_int("flySpeed").max(60.0),
        has_chase: node
            .object_children()
            .iter()
            .any(|c| c.name.as_ref() == "chase"),
        has_fly: node
            .object_children()
            .iter()
            .any(|c| c.name.as_ref() == "fly"),
        state: crate::life::LifeState::Alive,
        state_started: 0.0,
        hp: 100,
        rx0: life.rx0.unwrap_or(life.x),
        rx1: life.rx1.unwrap_or(life.x),
        fh: life.fh,
        position_x: life.x as f32,
        position_y: life.y as f32,
        direction: if life.flip { -1.0 } else { 1.0 },
        moving: false,
    })
}

fn find_reactor_node(
    root: &std::path::Path,
    id: i32,
) -> Option<(
    wz_core::image::Node,
    std::sync::Arc<dyn wz_pool::ByteSource>,
)> {
    let base = root.join("Reactor").join("_Canvas");
    let image = format!("{id:07}.img");
    for entry in std::fs::read_dir(base).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("wz") {
            continue;
        }
        let Ok(archive) = wz_core::WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        let Some(image_entry) = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some(image.as_str()))
        else {
            continue;
        };
        let Some(offset) = image_entry.offset else {
            continue;
        };
        let Ok(node) = archive.parse_image_at(offset) else {
            continue;
        };
        return Some((node, archive.source().clone()));
    }
    None
}

fn collect_reactor_animation(
    node: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
) -> crate::reactor::ReactorAnimation {
    let mut animation = crate::reactor::ReactorAnimation::default();
    let mut children: Vec<&wz_core::image::Node> = node
        .object_children()
        .iter()
        .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
        .collect();
    children.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
    if children.is_empty() {
        if let Some(png) = node.first_canvas() {
            if let Ok((w, h, rgba)) = wz_image::decode_png_ref_to_rgba(&png, source) {
                animation.frames.push(crate::reactor::ReactorFrame {
                    width: w,
                    height: h,
                    rgba,
                    origin: reactor_origin(&png),
                });
                animation
                    .delays
                    .push(node_scalar_int(node, "delay").unwrap_or(100).max(20) as u32);
            }
        }
        return animation;
    }
    for child in children {
        let Some(png) = child.first_canvas() else {
            continue;
        };
        let Ok((w, h, rgba)) = wz_image::decode_png_ref_to_rgba(&png, source) else {
            continue;
        };
        animation.frames.push(crate::reactor::ReactorFrame {
            width: w,
            height: h,
            rgba,
            origin: reactor_origin(&png),
        });
        animation
            .delays
            .push(node_scalar_int(child, "delay").unwrap_or(100).max(20) as u32);
    }
    animation
}

fn load_reactor_view(
    root: &std::path::Path,
    reactor: &wz_db::MapReactor,
) -> Option<crate::reactor::ReactorView> {
    let mut id = reactor.id;
    let (mut node, mut source) = find_reactor_node(root, id)?;
    if let Some(info) = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "info")
    {
        if let Some(link) = info
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == "link")
            .and_then(|c| match &c.value {
                Some(wz_core::image::ImageValue::Int(v)) => Some(*v),
                _ => None,
            })
        {
            id = link;
            let (linked, linked_source) = find_reactor_node(root, link)?;
            node = linked;
            source = linked_source;
        }
    }

    let mut view = crate::reactor::ReactorView {
        index: reactor.index,
        id,
        x: reactor.x,
        y: reactor.y,
        flip: reactor.flip,
        ..Default::default()
    };
    let mut stages: Vec<(i32, &wz_core::image::Node)> = node
        .object_children()
        .iter()
        .filter_map(|c| c.name.as_ref().parse::<i32>().ok().map(|i| (i, c)))
        .collect();
    stages.sort_by_key(|(i, _)| *i);
    for (stage, stage_node) in stages {
        let animation = collect_reactor_animation(stage_node, &source);
        if !animation.is_empty() {
            view.stages.insert(stage, animation);
        }
        if let Some(hit) = stage_node
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == "hit")
        {
            let hit_animation = collect_reactor_animation(hit, &source);
            if !hit_animation.is_empty() {
                view.hits.insert(stage, hit_animation);
            }
        }
    }
    if view.stages.is_empty() && view.hits.is_empty() {
        return None;
    }
    Some(view)
}

fn find_particle_desc_node(root: &std::path::Path, name: &str) -> Option<wz_core::image::Node> {
    let base = root.join("Effect");
    for entry in std::fs::read_dir(base).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("wz") {
            continue;
        }
        let Ok(archive) = wz_core::WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        let Some(image_entry) = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some("particle.img"))
        else {
            continue;
        };
        let Some(offset) = image_entry.offset else {
            continue;
        };
        let Ok(node) = archive.parse_image_at(offset) else {
            continue;
        };
        if let Some(found) = node
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == name)
        {
            return Some(found.clone());
        }
    }
    None
}

fn walk_node<'a>(
    node: &'a wz_core::image::Node,
    segments: &[&str],
) -> Option<&'a wz_core::image::Node> {
    if segments.is_empty() {
        return Some(node);
    }
    let head = segments[0];
    let next = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == head)
        .or_else(|| match &node.value {
            Some(wz_core::image::ImageValue::Png(png)) => {
                png.sub_property.as_ref().and_then(|sub| {
                    sub.object_children()
                        .iter()
                        .find(|c| c.name.as_ref() == head)
                })
            }
            _ => None,
        })?;
    walk_node(next, &segments[1..])
}

fn load_particle_texture(root: &std::path::Path, outlink: &str) -> Option<(u32, u32, Vec<u8>)> {
    let (image, sub) = outlink.split_once(".img/")?;
    let image_name = format!("{}.img", image.rsplit('/').next()?);
    let segments: Vec<&str> = sub.split('/').filter(|s| !s.is_empty()).collect();
    let base = root.join("Effect").join("_Canvas");
    for entry in std::fs::read_dir(base).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("wz") {
            continue;
        }
        let Ok(archive) = wz_core::WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        let Some(image_entry) = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some(image_name.as_str()))
        else {
            continue;
        };
        let Some(offset) = image_entry.offset else {
            continue;
        };
        let Ok(node) = archive.parse_image_at(offset) else {
            continue;
        };
        let target = walk_node(&node, &segments)?;
        let png = target.first_canvas()?;
        if let Ok((w, h, rgba)) = wz_image::decode_png_ref_to_rgba(&png, archive.source()) {
            return Some((w, h, rgba));
        }
    }
    None
}

fn node_scalar_int(node: &wz_core::image::Node, key: &str) -> Option<i32> {
    let child = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == key)?;
    match &child.value {
        Some(wz_core::image::ImageValue::Int(v)) => Some(*v),
        Some(wz_core::image::ImageValue::Short(v)) => Some(i32::from(*v)),
        Some(wz_core::image::ImageValue::Long(v)) => Some(*v as i32),
        _ => None,
    }
}

fn decode_node_frame(
    node: &wz_core::image::Node,
    archive: &wz_core::WzArchive,
) -> Option<(u32, u32, Vec<u8>)> {
    let png = node.first_canvas()?;
    wz_image::decode_png_ref_to_rgba(&png, archive.source()).ok()
}

fn collect_frames(
    node: &wz_core::image::Node,
    archive: &wz_core::WzArchive,
    out: &mut Vec<(u32, u32, Vec<u8>)>,
    delays: &mut Vec<u32>,
) {
    if let Some(frame) = decode_node_frame(node, archive) {
        out.push(frame);
        delays.push(node_scalar_int(node, "delay").unwrap_or(100).max(20) as u32);
        return;
    }
    for child in node.object_children() {
        collect_frames(child, archive, out, delays);
    }
}

fn node_origin(node: &wz_core::image::Node) -> (i32, i32) {
    if let Some(origin) = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "origin")
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Vector(v)) => Some((v.x, v.y)),
            _ => None,
        })
    {
        return origin;
    }
    node.first_canvas()
        .map(|png| reactor_origin(&png))
        .unwrap_or((0, 0))
}

fn png_outlink(png: &wz_core::image::PngRef) -> Option<String> {
    let sub = png.sub_property.as_ref()?;
    sub.object_children()
        .iter()
        .find(|c| c.name.as_ref() == "_outlink")
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
            _ => None,
        })
}

fn decode_canvas_node(
    root: &std::path::Path,
    node: &wz_core::image::Node,
    source: &std::sync::Arc<dyn wz_pool::ByteSource>,
) -> Option<(u32, u32, Vec<u8>)> {
    if let Some(outlink) = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "_outlink")
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
            _ => None,
        })
    {
        return decode_outlink_canvas(root, &outlink, 0);
    }
    let png = node.first_canvas()?;
    if let Some(outlink) = png_outlink(&png) {
        return decode_outlink_canvas(root, &outlink, 0);
    }
    wz_image::decode_png_ref_to_rgba(&png, source).ok()
}

fn decode_outlink_canvas(
    root: &std::path::Path,
    outlink: &str,
    depth: usize,
) -> Option<(u32, u32, Vec<u8>)> {
    if depth > 8 {
        return None;
    }
    let (image_part, sub) = outlink.split_once(".img/")?;
    // 데이터 폴더 안의 평범한 경로만 따른다.
    let inside = |part| matches!(part, std::path::Component::Normal(_));
    if image_part.is_empty() || !std::path::Path::new(image_part).components().all(inside) {
        return None;
    }
    let image_name = format!("{}.img", image_part.rsplit('/').next()?);
    let dir = root.join(image_part).parent()?.to_path_buf();
    let (image, source) = find_image_in_dir(&dir, &image_name)?;
    let segments: Vec<&str> = sub.split('/').filter(|s| !s.is_empty()).collect();
    let target = walk_node(&image, &segments)?;
    if let Some(next) = target
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "_outlink")
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
            _ => None,
        })
    {
        return decode_outlink_canvas(root, &next, depth + 1);
    }
    let png = target.first_canvas()?;
    if let Some(next) = png_outlink(&png) {
        return decode_outlink_canvas(root, &next, depth + 1);
    }
    wz_image::decode_png_ref_to_rgba(&png, &source).ok()
}

fn find_image_in_dir(
    dir: &std::path::Path,
    image_name: &str,
) -> Option<(
    wz_core::image::Node,
    std::sync::Arc<dyn wz_pool::ByteSource>,
)> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("wz") {
            continue;
        }
        let Ok(archive) = wz_core::WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        let Some(image_entry) = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some(image_name))
        else {
            continue;
        };
        let Some(offset) = image_entry.offset else {
            continue;
        };
        let Ok(node) = archive.parse_image_at(offset) else {
            continue;
        };
        return Some((node, archive.source().clone()));
    }
    None
}

fn load_minimap_canvas(
    root: &std::path::Path,
    map_node: &wz_core::image::Node,
) -> Option<(u32, u32, Vec<u8>)> {
    let mini = map_node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "miniMap")?;
    let canvas = mini
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "canvas")?;
    if let Some(outlink) = canvas
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "_outlink")
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
            _ => None,
        })
    {
        return decode_outlink_canvas(root, &outlink, 0);
    }
    let png = canvas.first_canvas()?;
    if let Some(outlink) = png_outlink(&png) {
        return decode_outlink_canvas(root, &outlink, 0);
    }
    let source = map_node_source(root, map_node)?;
    wz_image::decode_png_ref_to_rgba(&png, &source).ok()
}

fn map_node_source(
    _root: &std::path::Path,
    _node: &wz_core::image::Node,
) -> Option<std::sync::Arc<dyn wz_pool::ByteSource>> {
    None
}

fn water_shader_kind(node: &wz_core::image::Node) -> Option<crate::water::WaterKind> {
    let shader = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "shader")
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Str(s)) => Some(s.to_string()),
            _ => None,
        })?;
    if shader.contains("waterBack") {
        Some(crate::water::WaterKind::Back)
    } else if shader.contains("waterFront") {
        Some(crate::water::WaterKind::Front)
    } else {
        None
    }
}

fn node_float_value(node: &wz_core::image::Node, key: &str) -> Option<f32> {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == key)
        .and_then(|c| match &c.value {
            Some(wz_core::image::ImageValue::Float(v)) => Some(*v),
            Some(wz_core::image::ImageValue::Double(v)) => Some(*v as f32),
            Some(wz_core::image::ImageValue::Int(v)) => Some(*v as f32),
            _ => None,
        })
}

fn node_vec2_value(node: &wz_core::image::Node, key: &str) -> Option<[f32; 2]> {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == key)
        .and_then(|c| {
            let x = node_float_value(c, "x")?;
            let y = node_float_value(c, "y")?;
            Some([x, y])
        })
}

fn node_vec3_value(node: &wz_core::image::Node, key: &str) -> Option<[f32; 3]> {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == key)
        .and_then(|c| {
            let x = node_float_value(c, "x")?;
            let y = node_float_value(c, "y")?;
            let z = node_float_value(c, "z")?;
            Some([x, y, z])
        })
}

fn parse_water_back_params(root: &wz_core::image::Node) -> Option<wz_render::WaterBackParams> {
    let constant = helper_path(root, &["shader", "waterBack", "constant"])?;
    let mut params = wz_render::WaterBackParams::default();
    params.min_y = node_float_value(constant, "min_y").unwrap_or(params.min_y);
    params.max_y = node_float_value(constant, "max_y").unwrap_or(params.max_y);
    for (i, band) in params.bands.iter_mut().enumerate().take(10) {
        if let Some(color) = node_vec3_value(constant, &format!("color{i}")) {
            band[0] = color[0];
            band[1] = color[1];
            band[2] = color[2];
            band[3] = node_float_value(constant, &format!("level{i}")).unwrap_or(0.0);
        }
    }
    Some(params)
}

fn parse_water_front_params(root: &wz_core::image::Node) -> Option<wz_render::WaterFrontParams> {
    let constant = helper_path(root, &["shader", "waterFront", "constant"])?;
    let mut p = wz_render::WaterFrontParams::default();
    p.value = node_vec2_value(constant, "value").unwrap_or(p.value);
    p.cgrad = node_vec2_value(constant, "cgrad").unwrap_or(p.cgrad);
    p.octave = node_vec2_value(constant, "octave").unwrap_or(p.octave);
    p.strength = node_float_value(constant, "strength").unwrap_or(p.strength);
    p.edge = node_float_value(constant, "edge").unwrap_or(p.edge);
    p.godray_min_y = node_float_value(constant, "godray_min_y").unwrap_or(p.godray_min_y);
    p.godray_max_y = node_float_value(constant, "godray_max_y").unwrap_or(p.godray_max_y);
    p.godray_move = node_float_value(constant, "godray_move").unwrap_or(p.godray_move);
    p.godray_bright = node_float_value(constant, "godray_bright").unwrap_or(p.godray_bright);
    p.godray_color = node_vec3_value(constant, "godray_color").unwrap_or(p.godray_color);
    p.godray_uv_rot = node_float_value(constant, "godray_uv_rot").unwrap_or(p.godray_uv_rot);
    p.godray_uv_scale = node_vec2_value(constant, "godray_uv_scale").unwrap_or(p.godray_uv_scale);
    p.aberration = node_float_value(constant, "aberration").unwrap_or(p.aberration);
    p.dist_strength = node_float_value(constant, "dist_strength").unwrap_or(p.dist_strength);
    p.diffuse = node_vec3_value(constant, "diffuse").unwrap_or(p.diffuse);
    p.screen_min_y = node_float_value(constant, "screen_min_y").unwrap_or(p.screen_min_y);
    p.screen_max_y = node_float_value(constant, "screen_max_y").unwrap_or(p.screen_max_y);
    p.screen_color = node_vec3_value(constant, "screen_color").unwrap_or(p.screen_color);
    Some(p)
}

fn load_water_layer(
    root: &std::path::Path,
    background: &wz_db::BackItem,
) -> Option<crate::water::WaterLayer> {
    let image_name = format!("{}.img", background.b_s);
    let no = background.no.trim_matches('/');
    let dirs = [
        root.join("Map").join("Back"),
        root.join("Map").join("Back").join("_Canvas"),
    ];
    for base in dirs {
        for entry in std::fs::read_dir(base).ok()?.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("wz") {
                continue;
            }
            let Ok(archive) = wz_core::WzArchive::open(&path) else {
                continue;
            };
            let Ok(tree) = archive.read_tree() else {
                continue;
            };
            let Some(image_entry) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(image_name.as_str()))
            else {
                continue;
            };
            let Some(offset) = image_entry.offset else {
                continue;
            };
            let Ok(node) = archive.parse_image_at(offset) else {
                continue;
            };
            let Some(target) = walk_node(&node, &["back", no]) else {
                continue;
            };
            let Some(kind) = water_shader_kind(target) else {
                continue;
            };
            let back_params = parse_water_back_params(&node);
            let front_params = parse_water_front_params(&node);
            let source = archive.source().clone();
            let mut frames = Vec::new();
            let mut delays = Vec::new();
            let mut frame_nodes: Vec<&wz_core::image::Node> = target
                .object_children()
                .iter()
                .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
                .collect();
            frame_nodes.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
            if frame_nodes.is_empty() {
                frame_nodes.push(target);
            }
            for frame in frame_nodes {
                let mut textures = Vec::new();
                let mut texture_nodes: Vec<&wz_core::image::Node> = frame
                    .object_children()
                    .iter()
                    .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
                    .collect();
                texture_nodes.sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
                if texture_nodes.is_empty() {
                    if let Some(texture) = decode_canvas_node(root, frame, &source) {
                        textures.push(texture);
                    }
                } else {
                    for texture_group in texture_nodes {
                        let mut texture_indices: Vec<&wz_core::image::Node> = texture_group
                            .object_children()
                            .iter()
                            .filter(|c| c.name.as_ref().parse::<i32>().is_ok())
                            .collect();
                        texture_indices
                            .sort_by_key(|c| c.name.as_ref().parse::<i32>().unwrap_or(0));
                        if texture_indices.is_empty() {
                            if let Some(texture) = decode_canvas_node(root, texture_group, &source)
                            {
                                textures.push(texture);
                            }
                        } else {
                            for index in texture_indices {
                                if let Some(texture) = decode_canvas_node(root, index, &source) {
                                    textures.push(texture);
                                }
                            }
                        }
                    }
                }
                if !textures.is_empty() {
                    frames.push(crate::water::WaterFrame { textures });
                    delays.push(node_scalar_int(frame, "delay").unwrap_or(100).max(20) as u32);
                }
            }
            if frames.is_empty() {
                return None;
            }
            let (w, h) = frames
                .first()
                .and_then(|f| f.textures.first())
                .map(|(w, h, _)| (*w, *h))
                .unwrap_or((1, 1));
            return Some(crate::water::WaterLayer {
                background: crate::background::BackgroundLayer {
                    x: background.x,
                    y: background.y,
                    rx: background.rx,
                    ry: background.ry,
                    cx: background.cx,
                    cy: background.cy,
                    tile_mode: crate::background::tile_mode_from_type(background.tile_mode),
                    w: background.w,
                    wx: background.wx,
                    wy: background.wy,
                    flow_x: background.flow_x,
                    flow_y: background.flow_y,
                    screen_mode: background.screen_mode,
                    flip: background.flip,
                    alpha: background.alpha.clamp(0, 255) as u8,
                    front: background.front,
                    frames: vec![(w, h, Vec::new())],
                    delays: vec![100],
                },
                kind,
                frames,
                delays,
                back_params,
                front_params,
            });
        }
    }
    None
}

fn load_background_layer(
    root: &std::path::Path,
    background: &wz_db::BackItem,
) -> Option<crate::background::BackgroundLayer> {
    let image_name = format!("{}.img", background.b_s);
    let no = background.no.trim_matches('/');
    let dirs = [
        root.join("Map").join("Back"),
        root.join("Map").join("Back").join("_Canvas"),
    ];
    let mut candidates: Vec<Vec<&str>> = Vec::new();
    if background.ani == 1 {
        candidates.push(vec!["ani", no]);
    }
    candidates.push(vec!["back", no]);
    if no.is_empty() {
        candidates.clear();
        candidates.push(Vec::new());
    }

    for base in dirs {
        for entry in std::fs::read_dir(base).ok()?.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("wz") {
                continue;
            }
            let Ok(archive) = wz_core::WzArchive::open(&path) else {
                continue;
            };
            let Ok(tree) = archive.read_tree() else {
                continue;
            };
            let Some(image_entry) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(image_name.as_str()))
            else {
                continue;
            };
            let Some(offset) = image_entry.offset else {
                continue;
            };
            let Ok(node) = archive.parse_image_at(offset) else {
                continue;
            };
            for segments in &candidates {
                let Some(target) = walk_node(&node, segments) else {
                    continue;
                };
                if water_shader_kind(target).is_some() {
                    continue;
                }
                let mut frames = Vec::new();
                let mut delays = Vec::new();
                collect_frames(target, &archive, &mut frames, &mut delays);
                if frames.is_empty() {
                    continue;
                }
                return Some(crate::background::BackgroundLayer {
                    x: background.x,
                    y: background.y,
                    rx: background.rx,
                    ry: background.ry,
                    cx: background.cx,
                    cy: background.cy,
                    tile_mode: crate::background::tile_mode_from_type(background.tile_mode),
                    w: background.w,
                    wx: background.wx,
                    wy: background.wy,
                    flow_x: background.flow_x,
                    flow_y: background.flow_y,
                    screen_mode: background.screen_mode,
                    flip: background.flip,
                    alpha: background.alpha.clamp(0, 255) as u8,
                    front: background.front,
                    frames,
                    delays,
                });
            }
        }
    }
    None
}

fn map_id_from_path(path: &str) -> Option<i32> {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".img")
        .parse::<i32>()
        .ok()
}

pub fn load_map_by_path(state: &mut AppState) {
    if state.tree.is_none() {
        state.map_status = "WZ 파일을 먼저 열어 주세요".into();
        return;
    }
    let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
        state.map_status = "아카이브 없음".into();
        return;
    };
    let path = state.map_path.clone();
    let Some(off) = archive.find_entry_offset(&path) else {
        // 연 파일에 없는 맵(월드맵에서 고른 다른 지역 등)은 데이터 폴더에서 찾는다.
        match (
            map_id_from_path(&path),
            find_data_root(state.archive_path.as_deref()),
        ) {
            (Some(id), Some(root)) => open_map(state, root, id),
            _ => state.map_status = format!("엔트리 없음: {path}"),
        }
        return;
    };
    let Ok(node) = archive.parse_image_at(off) else {
        state.map_status = "이미지 파싱 실패".into();
        return;
    };
    let data_root = find_data_root(state.archive_path.as_deref());
    show_map(state, read_map(data_root, &node, map_id_from_path(&path)));
}

/// 데이터 폴더에서 맵 `id` 의 가상 경로.
pub fn map_path(id: i32) -> String {
    let full = format!("{id:09}");
    format!("Map/Map/Map{}/{full}.img", &full[..1])
}

/// 데이터 폴더 `root` 에서 맵 `id` 를 연다. 맵이 든 파일을 열어 두지 않아도 된다. 읽는 일은 뒤
/// 스레드에서 하고 [`poll_map_images`](super::poll_map_images) 가 받아 보인다.
pub fn open_map(state: &mut AppState, root: std::path::PathBuf, id: i32) {
    let engine = std::sync::Arc::clone(state.ops.engine());
    let (tx, rx) = crossbeam_channel::bounded(1);
    state.map_opening = Some((root.clone(), id, rx));
    state.map_opening_followed = false;
    state.map_trouble = None;
    state.map_status = format!("맵 {id} 여는 중");
    std::thread::spawn(move || {
        let path = map_path(id);
        let result =
            wz_app::ops::read_image(&engine, &root, &path, &crate::app_ops::AppOps::context())
                .map(|node| read_map(Some(root), &node, Some(id)))
                .map_err(|err| err.message);
        let _ = tx.send(result);
    });
}

/// 맵 이미지에서 읽은 것. 타일·몹 같은 그림은 [`show_map`] 이 따로 읽는다.
pub struct MapHead {
    map: MapData,
    data_root: Option<std::path::PathBuf>,
    minimap: Option<(u32, u32, Vec<u8>, wz_db::MiniMapInfo)>,
    tooltips: Vec<crate::state::MapTooltipView>,
    icons: Option<crate::state::MinimapIcons>,
    frame: Option<crate::state::MinimapFrame>,
    markers: Vec<crate::minimap::MinimapIcon>,
    back: Option<(u32, u32, Vec<u8>)>,
}

fn read_map(
    data_root: Option<std::path::PathBuf>,
    node: &wz_core::image::Node,
    id: Option<i32>,
) -> MapHead {
    let mut map = MapData::parse_from_node(node);
    if map.info.map_id.is_none() {
        map.info.map_id = id;
    }
    let root = data_root.as_deref();
    MapHead {
        minimap: root
            .and_then(|root| load_minimap_canvas(root, node))
            .and_then(|(w, h, rgba)| map.mini_map.clone().map(|info| (w, h, rgba, info))),
        tooltips: root
            .map(|root| load_map_tooltips(root, map.info.map_id, &map.tooltips))
            .unwrap_or_default(),
        icons: root.and_then(|root| {
            let (helper, source) = find_map_helper(root)?;
            load_minimap_icons(root, &helper, &source)
        }),
        frame: root.and_then(|root| load_minimap_frame(root, map.info.map_mark.as_deref())),
        markers: root
            .map(|root| build_minimap_markers(root, &map))
            .unwrap_or_default(),
        back: root
            .zip(map.backgrounds.first())
            .and_then(|(root, first)| load_back_image(root, &first.b_s)),
        map,
        data_root,
    }
}

/// 읽은 맵을 무대에 올리고, 그림을 뒤 스레드에서 읽기 시작한다.
pub fn show_map(state: &mut AppState, head: MapHead) {
    let MapHead { map, data_root, .. } = head;
    state.map_opening = None;
    state.map_trouble = None;
    // 앞 맵의 그림을 읽던 스레드가 있으면 그 결과는 받지 않는다.
    state.map_images_rx = None;
    state.data_root = data_root.clone();
    state.map_root = data_root.clone();
    state.map_shown += 1;
    state.map_minimap = head.minimap;
    state.map_tooltips = head.tooltips;
    state.map_minimap_texture = None;
    state.map_minimap_icons = head.icons;
    state.map_minimap_icon_textures = None;
    state.map_minimap_frame = head.frame;
    state.map_minimap_frame_textures = None;
    state.map_minimap_markers = head.markers;
    state.map_minimap_canvas_offset = (0.0, 0.0);
    state.worldmap_current_map = map.info.map_id;
    state.map_back_image = head.back;
    // 앞 맵의 그림을 새 맵 자리에 그리지 않는다.
    state.map_layer_images.clear();
    state.map_reactor_images.clear();
    state.map_background_images.clear();
    state.map_waters.clear();
    state.map_lifes.clear();
    state.map_portals.clear();
    state.map_illuminants.clear();
    state.invalidate_viewport_assets();

    // 타일/오브젝트 이미지는 워커 스레드에서 로드한다 (UI 블로킹 방지).
    if let Some(root) = data_root.clone() {
        let layer_map = map.clone();
        let engine = std::sync::Arc::clone(state.ops.engine());
        let reactors_clone = map.reactors.clone();
        let backgrounds_clone = map.backgrounds.clone();
        let particles_clone = map.particles.clone();
        let life_clone = map.life.clone();
        let portals_clone = map.portals.clone();
        let clusters_clone = map.illuminant_clusters.clone();
        let (tx, rx) = crossbeam_channel::unbounded();
        state.map_images_rx = Some(rx);
        std::thread::spawn(move || {
            // 타일과 오브젝트는 `map.render`(wz-app)와 같은 자리와 순서로 놓는다.
            let layers = wz_app::ops::map_layers(
                &engine,
                &root,
                &layer_map,
                &crate::app_ops::AppOps::context(),
            );
            let trouble = layers.as_ref().err().map(|err| err.message.clone());
            let layers = layers
                .unwrap_or_default()
                .into_iter()
                .map(|layer| crate::state::MapLayerImage {
                    tile: layer.tile,
                    x: layer.left,
                    y: layer.top,
                    width: layer.width,
                    height: layer.height,
                    rgba: layer.rgba,
                })
                .collect();
            let mut reactors = Vec::new();
            for reactor in &reactors_clone {
                if let Some(view) = load_reactor_view(&root, reactor) {
                    reactors.push(view);
                }
            }
            let mut backgrounds = Vec::new();
            let mut waters = Vec::new();
            for background in &backgrounds_clone {
                if let Some(water) = load_water_layer(&root, background) {
                    waters.push(water);
                } else if let Some(layer) = load_background_layer(&root, background) {
                    backgrounds.push(layer);
                }
            }
            let mut particles = Vec::new();
            for particle in &particles_clone {
                let Some(desc_node) = find_particle_desc_node(&root, &particle.name) else {
                    continue;
                };
                let desc = wz_db::particle::parse_particle_desc(&desc_node);
                let Some(outlink) = desc.texture.outlink.clone() else {
                    continue;
                };
                let Some(texture) = load_particle_texture(&root, &outlink) else {
                    continue;
                };
                particles.push(crate::particles::MapParticleLayer {
                    origin: desc.texture.origin.unwrap_or((0, 0)),
                    desc,
                    texture,
                    points: particle.points.clone(),
                    z: particle.z,
                    rx: particle.rx,
                    ry: particle.ry,
                });
            }
            let mut lifes = Vec::new();
            for life in &life_clone {
                if let Some(view) = load_life_view(&root, life) {
                    lifes.push(view);
                }
            }
            let mut portals = Vec::new();
            if let Some((helper, helper_source)) = find_map_helper(&root) {
                for portal in &portals_clone {
                    if let Some(view) = load_portal_view(&root, &helper, &helper_source, portal) {
                        portals.push(view);
                    }
                }
            }
            let mut illuminants = Vec::new();
            if let Some((sellas, sellas_source)) = find_obj_image(&root, "sellas.img") {
                for cluster in &clusters_clone {
                    if let Some(view) =
                        load_illuminant_view(&root, &sellas, &sellas_source, cluster)
                    {
                        illuminants.push(view);
                    }
                }
            }
            let _ = tx.send(crate::state::MapImages {
                trouble,
                layers,
                reactors,
                backgrounds,
                waters,
                particles,
                lifes,
                portals,
                illuminants,
            });
        });
    }

    state.map_background_time = 0.0;
    state.map_background_last = 0.0;
    state.map_particle_layers.clear();
    state.map_particle_sims.clear();
    state.map_particle_time = 0.0;
    state.map_particle_last = 0.0;
    state.map_status = format!(
        "map_id={:?} bgm={:?} town={} fh={} portals={} life={} back={} obj={} tile={} reactor={} particle={} (back_img={})",
        map.info.map_id, map.info.bgm, map.info.town,
        map.footholds.len(), map.portals.len(), map.life.len(),
        map.backgrounds.len(), map.objects.len(), map.tiles.len(),
        map.reactors.len(), map.particles.len(),
        state.map_back_image.is_some()
    );
    state.current_map = Some(map);
    state.viewport_dirty = true;
    state.viewport_map_dirty = true;
}

pub fn load_map_from_selection(state: &mut AppState) {
    let Some(sel) = state.selected.clone() else {
        return;
    };
    let Some(tree) = &state.tree else {
        return;
    };
    let Some(archive) = state.shared_archive.lock().unwrap().clone() else {
        return;
    };
    let name = sel.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
    let Some(e) = tree
        .root
        .entries
        .iter()
        .find(|e| e.name.as_deref() == Some(name))
    else {
        state.map_status = format!("엔트리 없음: {name}");
        return;
    };
    let Some(off) = e.offset else {
        state.map_status = "오프셋 없음".into();
        return;
    };
    let Ok(node) = archive.parse_image_at(off) else {
        state.map_status = "이미지 파싱 실패".into();
        return;
    };
    let mut map = MapData::parse_from_node(&node);
    if map.info.map_id.is_none() {
        map.info.map_id = name.trim_end_matches(".img").parse::<i32>().ok();
    }
    state.map_status = format!(
        "map_id={:?} bgm={:?} town={} fh={} portals={} life={}",
        map.info.map_id,
        map.info.bgm,
        map.info.town,
        map.footholds.len(),
        map.portals.len(),
        map.life.len()
    );
    // map_path 를 갱신하고 load_map_by_path 로 이미지 로딩을 위임한다.
    state.map_path = name.to_string();
    state.current_map = Some(map);
    // 이미지 로딩은 load_map_by_path 의 워커가 처리한다.
    // (map_path 가 설정되어 있으므로 그대로 호출)
    load_map_by_path(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 이어진 그림은 데이터 폴더 안에서만 찾는다.
    #[test]
    fn outlinks_stay_inside_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        let path = "Mob/0100100.img/stand/0";
        assert!(decode_outlink_canvas(&root, path, 0).is_some());
        let inner = root.join("Npc");
        assert!(decode_outlink_canvas(&inner, &format!("../{path}"), 0).is_none());
        // 이름이 빈 이미지는 데이터 폴더의 위 폴더를 가리키게 된다.
        let body = corpus_builder::canvas_img_body();
        let wz = corpus_builder::pkg1_with_images(&[(".img", &body)]);
        std::fs::write(dir.path().join("outside.wz"), wz).unwrap();
        assert!(decode_outlink_canvas(&root, ".img/canvas", 0).is_none());
    }

    /// `hit/0` 처럼 여러 마디로 된 동작도 읽는다.
    #[test]
    fn nested_skill_motions_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        let frames = |ani: &str| load_skill_view(&root, 1_001_005, ani).map(|v| v.frames.len());
        assert_eq!(frames("effect"), Some(6));
        assert_eq!(frames("hit/0"), Some(3));
        assert_eq!(frames("hit/9"), None);
    }

    /// 앞 맵의 그림이 늦게 와도, 그사이 고른 맵을 열지 못한 까닭은 남는다.
    #[test]
    fn late_layers_keep_the_newer_failure() {
        use crate::state::{MapImages, MapTrouble};
        let ctx = egui::Context::default();
        let mut state = AppState::default();
        let (tx, rx) = crossbeam_channel::unbounded();
        let arrive = |state: &mut AppState, trouble: Option<MapTrouble>| {
            state.map_images_rx = Some(rx.clone());
            state.map_trouble = trouble;
            let images = MapImages {
                trouble: Some("타일".into()),
                ..MapImages::default()
            };
            tx.send(images).unwrap();
            crate::async_io::poll_map_images(state, &ctx);
        };
        arrive(&mut state, Some(MapTrouble::Map("맵".into())));
        assert!(matches!(&state.map_trouble, Some(MapTrouble::Map(why)) if why == "맵"));
        arrive(&mut state, None);
        assert!(matches!(&state.map_trouble, Some(MapTrouble::Layers(why)) if why == "타일"));
    }

    #[test]
    fn loads_real_map_tooltips() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let path = root
            .join("Map")
            .join("Map")
            .join("Map0")
            .join("Map0_000.wz");
        if !path.exists() {
            return;
        }
        let archive = wz_core::WzArchive::open(&path).unwrap();
        let tree = archive.read_tree().unwrap();
        let entry = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some("000050000.img"))
            .expect("000050000.img");
        let node = archive.parse_image_at(entry.offset.unwrap()).unwrap();
        let map = wz_db::MapData::parse_from_node(&node);
        assert_eq!(map.tooltips.len(), 1);
        let views = load_map_tooltips(&root, Some(50000), &map.tooltips);
        assert_eq!(views.len(), 1);
        assert!(
            views
                .iter()
                .any(|v| v.title.as_deref().is_some_and(|t| !t.is_empty())),
            "{views:?}"
        );
    }

    fn node_from_fixture(value: &serde_json::Value) -> wz_core::image::Node {
        let mut node =
            wz_core::image::Node::new(value.get("name").and_then(|v| v.as_str()).unwrap_or(""));
        if let Some(value) = value.get("value") {
            node.value = Some(if let Some(v) = value.get("Str").and_then(|v| v.as_str()) {
                wz_core::image::ImageValue::Str(v.into())
            } else if let Some(v) = value.get("Int").and_then(|v| v.as_i64()) {
                wz_core::image::ImageValue::Int(v as i32)
            } else if let Some(v) = value.get("Float").and_then(|v| v.as_f64()) {
                wz_core::image::ImageValue::Float(v as f32)
            } else if let Some(v) = value.get("Vector").and_then(|v| v.as_array()) {
                wz_core::image::ImageValue::Vector(wz_core::image::Vec2 {
                    x: v.first().and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                    y: v.get(1).and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                })
            } else {
                wz_core::image::ImageValue::Null
            });
        }
        if let Some(children) = value.get("children").and_then(|v| v.as_array()) {
            for child in children {
                node.children.push(node_from_fixture(child));
            }
        }
        node
    }

    #[test]
    fn worldmap_quest_fog_fixture_matches_uiworldmap_behavior() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let fixture: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(base.join("worldmap_quest_fog.json")).unwrap(),
        )
        .unwrap();
        let expected: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(base.join("worldmap_quest_fog.expected.json")).unwrap(),
        )
        .unwrap();
        let node = node_from_fixture(&fixture);
        let source: std::sync::Arc<dyn wz_pool::ByteSource> =
            std::sync::Arc::new(wz_pool::MemorySource::new(vec![0u8; 4]));
        let view =
            parse_worldmap_node(std::path::Path::new("."), "WorldMapFixture", &node, &source);
        let actual = serde_json::json!({
            "display_name": view.display_name,
            "quests": view.quests.iter().map(|q| serde_json::json!({
                "name": q.name,
                "open_maps": q.open_maps,
                "close_maps": q.close_maps,
                "is_default": q.is_default,
                "quest": q.quest,
                "state": q.state,
            })).collect::<Vec<_>>(),
            "fogs": view.fogs.iter().map(|f| serde_json::json!({
                "name": f.name,
                "quest": f.quest,
                "state": f.state,
            })).collect::<Vec<_>>(),
            "spots": view.spots.iter().map(|s| serde_json::json!({
                "x": s.x,
                "y": s.y,
                "type": s.spot_type,
                "map_nos": s.map_nos,
            })).collect::<Vec<_>>(),
        });
        assert_eq!(actual, expected);
        assert_eq!(
            view.quests[0].selector_label(),
            "default (open 2, close 1, q123/s2, default true)"
        );
        assert_eq!(view.fogs[0].selector_label(), "0 (q77/s1)");
    }

    #[test]
    fn real_worldmap_has_no_quest_or_fog_nodes() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let dir = root.join("Map").join("WorldMap");
        if !dir.exists() {
            return;
        }
        let mut images = 0;
        let mut quest_nodes = 0;
        let mut fog_nodes = 0;
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("wz") {
                continue;
            }
            let Ok(archive) = wz_core::WzArchive::open(&path) else {
                continue;
            };
            let Ok(tree) = archive.read_tree() else {
                continue;
            };
            for image in &tree.root.entries {
                if image.node_type != 4 {
                    continue;
                }
                let Some(offset) = image.offset else {
                    continue;
                };
                let Ok(node) = archive.parse_image_at(offset) else {
                    continue;
                };
                images += 1;
                let mut stack = vec![&node];
                while let Some(current) = stack.pop() {
                    for child in current.object_children() {
                        match child.name.as_ref() {
                            "QuestLimit" => quest_nodes += 1,
                            "Fog" => fog_nodes += 1,
                            _ => {}
                        }
                        stack.push(child);
                    }
                }
            }
        }
        assert!(images >= 80, "worldmap images: {images}");
        assert_eq!(quest_nodes, 0, "client unexpectedly has QuestLimit");
        assert_eq!(fog_nodes, 0, "client unexpectedly has Fog");
    }

    #[test]
    fn parses_synthetic_worldmap_quest_and_fog() {
        let mut root = wz_core::image::Node::new("Synthetic.img");
        let mut info = wz_core::image::Node::new("info");
        let mut world_name = wz_core::image::Node::new("WorldMap");
        world_name.value = Some(wz_core::image::ImageValue::Str("Synthetic".into()));
        info.children.push(world_name);
        root.children.push(info);

        let mut qroot = wz_core::image::Node::new("QuestLimit");
        let mut quest = wz_core::image::Node::new("default");
        for (key, value) in [("quest", 123), ("state", 2), ("default", 1)] {
            let mut n = wz_core::image::Node::new(key);
            n.value = Some(wz_core::image::ImageValue::Int(value));
            quest.children.push(n);
        }
        let mut open = wz_core::image::Node::new("openMap");
        for value in [3, 5] {
            let mut n = wz_core::image::Node::new(value.to_string());
            n.value = Some(wz_core::image::ImageValue::Int(value));
            open.children.push(n);
        }
        let mut close = wz_core::image::Node::new("closeMap");
        let mut n = wz_core::image::Node::new("0");
        n.value = Some(wz_core::image::ImageValue::Int(9));
        close.children.push(n);
        quest.children.push(open);
        quest.children.push(close);
        qroot.children.push(quest);
        root.children.push(qroot);

        let mut froot = wz_core::image::Node::new("Fog");
        let mut fog = wz_core::image::Node::new("0");
        for (key, value) in [("quest", 77), ("qState", 1)] {
            let mut n = wz_core::image::Node::new(key);
            n.value = Some(wz_core::image::ImageValue::Int(value));
            fog.children.push(n);
        }
        froot.children.push(fog);
        root.children.push(froot);

        let mut mlist = wz_core::image::Node::new("MapList");
        let mut spot = wz_core::image::Node::new("0");
        let mut pos = wz_core::image::Node::new("spot");
        pos.value = Some(wz_core::image::ImageValue::Vector(wz_core::image::Vec2 {
            x: 11,
            y: 22,
        }));
        spot.children.push(pos);
        let mut map_no = wz_core::image::Node::new("mapNo");
        let mut no = wz_core::image::Node::new("0");
        no.value = Some(wz_core::image::ImageValue::Int(100000000));
        map_no.children.push(no);
        spot.children.push(map_no);
        mlist.children.push(spot);
        root.children.push(mlist);

        let source: std::sync::Arc<dyn wz_pool::ByteSource> =
            std::sync::Arc::new(wz_pool::MemorySource::new(vec![0u8; 4]));
        let view = parse_worldmap_node(std::path::Path::new("."), "Synthetic", &root, &source);
        assert_eq!(view.display_name, "Synthetic");
        assert_eq!(view.quests.len(), 1);
        assert_eq!(view.quests[0].open_maps, vec![3, 5]);
        assert_eq!(view.quests[0].close_maps, vec![9]);
        assert_eq!(view.quests[0].quest, 123);
        assert!(view.quests[0].is_default);
        assert_eq!(view.fogs.len(), 1);
        assert_eq!(view.fogs[0].quest, 77);
        assert_eq!(view.fogs[0].state, 1);
        assert_eq!(view.spots.len(), 1);
        assert_eq!(view.spots[0].map_nos, vec![100_000_000]);
    }

    #[test]
    fn loads_real_worldmap() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let names = crate::worldmap::list_worldmaps(&root);
        assert!(names.iter().any(|n| n == "WorldMap000"), "{names:?}");
        let view = load_worldmap_view(&root, "WorldMap000").expect("worldmap view");
        assert_eq!(view.display_name, "WorldMap000");
        assert!(view.base.is_some());
        assert_eq!(view.spots.len(), 7);
        assert!(!view.spots[0].map_nos.is_empty());
    }

    #[test]
    fn loads_real_worldmap_resources_links_and_names() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let view = load_worldmap_view(&root, "WorldMap000").expect("WorldMap000");
        let base = view.base.as_ref().expect("base");
        assert!(base.width > 100 && base.height > 100, "{base:?}");
        assert_eq!(base.origin, (320, 235));
        // WorldMap000 은 MapList 인덱스가 0,1,3,4,5,6,7 (KMST 1125 비연속).
        assert_eq!(view.spots.len(), 7);
        assert!(view.cur_pos.is_some(), "curPos resource");
        // `Map/MapHelper.img/worldMap/mapImage` 50종.
        assert!(view.map_images.len() >= 40, "{}", view.map_images.len());
        assert!(view.map_images[&0].width > 1);

        // WorldMap010 은 MapLink 를 가진다 (링크 이미지/대상 포함).
        let view = load_worldmap_view(&root, "WorldMap010").expect("WorldMap010");
        assert!(!view.links.is_empty(), "WorldMap010 links");
        assert!(
            view.links
                .iter()
                .any(|link| link.link_map.is_some() && link.link_img.is_some()),
            "link with image"
        );
        let link = view
            .links
            .iter()
            .find(|link| link.link_map.is_some())
            .expect("link map");
        assert!(view
            .links
            .iter()
            .any(|candidate| candidate.link_map == link.link_map));

        // `UIWindow2.img/WorldMap/combo:*` 표시 이름 사전.
        let resources = load_worldmap_resources(&root);
        assert!(
            resources.display_names.len() >= 20,
            "display names: {}",
            resources.display_names.len()
        );
        assert_eq!(
            resources
                .display_names
                .get("WorldMap082")
                .map(String::as_str),
            Some("아케인리버")
        );
    }

    #[test]
    fn finds_worldmap_containing_real_map() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        // 100000000 은 WorldMap000 MapList 에 있다.
        let name = find_worldmap_for_map(&root, 100_000_000);
        assert!(name.is_some(), "100000000 worldmap");
        // 존재하지 않는 맵 ID 는 어느 월드맵에도 없다.
        assert_eq!(find_worldmap_for_map(&root, 123_456_789), None);
    }

    #[test]
    fn builds_real_minimap_markers() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let dir = root.join("Map").join("Map").join("Map0");
        let Some((node, _)) = find_image_in_dir(&dir, "000030001.img") else {
            return;
        };
        let map = MapData::parse_from_node(&node);
        let markers = build_minimap_markers(&root, &map);
        assert!(!markers.is_empty(), "markers");
        // 포탈 아이콘 (마을 입구).
        assert!(
            markers.iter().any(|marker| matches!(
                marker.kind,
                crate::minimap::MinimapIconKind::Portal
                    | crate::minimap::MinimapIconKind::EnchantPortal
                    | crate::minimap::MinimapIconKind::ArrowUp
                    | crate::minimap::MinimapIconKind::HiddenPortal
            )),
            "{markers:?}"
        );
        // NPC 아이콘 (`Npc/0002001.img/info` 에 hide 가 없다).
        assert!(
            markers.iter().any(|marker| matches!(
                marker.kind,
                crate::minimap::MinimapIconKind::Npc
                    | crate::minimap::MinimapIconKind::Shop
                    | crate::minimap::MinimapIconKind::EventNpc
                    | crate::minimap::MinimapIconKind::Trunk
                    | crate::minimap::MinimapIconKind::Transport
            )),
            "{markers:?}"
        );
        // 좌표는 맵 데이터의 포탈/NPC 좌표 그대로다.
        for marker in &markers {
            assert!(marker.x.abs() < 1_000_000 && marker.y.abs() < 1_000_000);
        }
    }

    #[test]
    fn loads_real_skill_animation() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let view = load_skill_view(&root, 1_001_005, "effect").expect("skill effect");
        assert_eq!(view.id, 1_001_005);
        assert!(!view.frames.is_empty());
        assert!(view.frames[0].width > 1);
        assert!(view
            .frames
            .iter()
            .any(|f| f.rgba.chunks(4).any(|p| p[3] != 0)));
    }

    #[test]
    fn loads_real_ambient_mob_attack_and_fly() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let mob = wz_db::MapLife {
            index: 0,
            id: "9833307".into(),
            life_type: "m".into(),
            x: 0,
            y: 0,
            ..Default::default()
        };
        let Some(view) = load_life_view(&root, &mob) else {
            return;
        };
        assert!(!view.attacks.is_empty(), "attack animations");
        assert!(!view.fly.frames.is_empty(), "fly animation");
        assert!(view.has_fly);
        assert!(!view.animation.frames.is_empty() || !view.walk.frames.is_empty());
    }

    #[test]
    fn loads_real_water_back_front_layers() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let path = root
            .join("Map")
            .join("Map")
            .join("Map9")
            .join("Map9_001.wz");
        if !path.exists() {
            return;
        }
        let archive = wz_core::WzArchive::open(&path).unwrap();
        let tree = archive.read_tree().unwrap();
        let entry = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some("993258900.img"))
            .expect("993258900.img");
        let node = archive.parse_image_at(entry.offset.unwrap()).unwrap();
        let map = wz_db::MapData::parse_from_node(&node);
        let back = map
            .backgrounds
            .iter()
            .find(|b| b.b_s == "2024BlueholeExploration" && b.no == "14")
            .expect("waterBack bg");
        let front = map
            .backgrounds
            .iter()
            .find(|b| b.b_s == "2024BlueholeExploration" && b.no == "15")
            .expect("waterFront bg");

        let back_layer = load_water_layer(&root, back).expect("waterBack layer");
        assert_eq!(back_layer.kind, crate::water::WaterKind::Back);
        let bp = back_layer
            .back_params
            .as_ref()
            .expect("waterBack constants");
        assert_eq!((bp.min_y, bp.max_y), (4500.0, 19500.0));
        assert_eq!(bp.bands[0][0..3], [1.0, 1.0, 1.0]);
        assert_eq!(bp.bands[9][3], 1.0001);
        assert!(!back_layer.frames.is_empty());
        assert!(back_layer.frames[0].textures[0].0 > 1);

        let front_layer = load_water_layer(&root, front).expect("waterFront layer");
        assert_eq!(front_layer.kind, crate::water::WaterKind::Front);
        let fp = front_layer
            .front_params
            .as_ref()
            .expect("waterFront constants");
        assert!((fp.aberration - 0.005).abs() < 1e-6);
        assert_eq!(fp.godray_max_y, 5248.0);
        assert_eq!(fp.godray_min_y, 4754.0);
        assert_eq!(fp.diffuse, [1.0, 1.0, 1.0]);
        assert!(!front_layer.frames.is_empty());
        assert!(front_layer.frames[0].textures[0].0 > 1);
        assert_ne!(front_layer.tint(0.0), front_layer.tint(700.0));

        // 실제 waterFront 텍스처로 WGSL 파이프라인 픽셀 출력 검증.
        if let Ok(mut rc) = wz_render::RenderContext::new_headless() {
            let frame = &front_layer.frames[0];
            let mut keys = Vec::new();
            for (i, (w, h, rgba)) in frame.textures.iter().enumerate() {
                let key = wz_render::GpuKey(900 + i as u32);
                rc.create_texture(key, *w, *h, rgba).unwrap();
                keys.push(key);
            }
            let camera = wz_render::Camera2D::new(64.0, 64.0);
            let uniforms = camera.build_uniforms(0.0, 0.0);
            let params = wz_render::WaterFrontParams {
                vp: uniforms.vp,
                vp_inv: uniforms.vp_inv,
                resolution_time: [64.0, 64.0, 0.5, 0.02],
                ..Default::default()
            };
            let front_pixels = rc
                .render_water_to_rgba(
                    64,
                    64,
                    wz_render::shader::MaplePixelShader::WaterFront,
                    &params.to_bytes(),
                    &keys,
                    [0.0, 0.0, 64.0, 64.0],
                    &uniforms,
                )
                .expect("waterFront render");
            assert!(front_pixels.chunks(4).any(|p| p[3] != 0));

            let back_params = wz_render::WaterBackParams {
                min_y: 0.0,
                max_y: 64.0,
                ..Default::default()
            };
            let back_pixels = rc
                .render_water_to_rgba(
                    64,
                    64,
                    wz_render::shader::MaplePixelShader::WaterBack,
                    &back_params.to_bytes(),
                    &[],
                    [0.0, 0.0, 64.0, 64.0],
                    &uniforms,
                )
                .expect("waterBack render");
            assert!(back_pixels.chunks(4).any(|p| p[3] != 0));

            // 993258900: waterBack은 scene 뒤, waterFront는 scene 앞.
            let scene: Vec<u8> = (0..64 * 64).flat_map(|_| [40u8, 50, 60, 128]).collect();
            let behind = crate::compose::compose(&scene, Some(&back_pixels), None);
            let both = crate::compose::compose(&scene, Some(&back_pixels), Some(&front_pixels));
            assert_ne!(behind, both, "waterFront must be in front of the scene");
            assert_ne!(behind, scene, "waterBack must be behind the scene");
        }
    }

    #[test]
    fn loads_real_illuminant_cluster_sprites() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let Some((sellas, source)) = find_obj_image(&root, "sellas.img") else {
            return;
        };
        let cluster = wz_db::IlluminantCluster {
            name: "test".into(),
            start: (10, 20),
            end: (100, 200),
            size: 24,
            start_point: 0,
            end_point: 0,
            ..Default::default()
        };
        let view =
            load_illuminant_view(&root, &sellas, &source, &cluster).expect("illuminant view");
        assert!(!view.start_anim.frames.is_empty());
        assert!(!view.end_anim.frames.is_empty());
        assert!(view
            .start_anim
            .frames
            .iter()
            .any(|f| f.rgba.chunks(4).any(|p| p[3] != 0)));
    }

    #[test]
    fn loads_real_portal_and_minimap_icons() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let Some((helper, source)) = find_map_helper(&root) else {
            return;
        };
        let portal = wz_db::MapPortal {
            id: 3,
            p_name: "out00".into(),
            p_type: 2,
            x: 544,
            y: 423,
            ..Default::default()
        };
        let view = load_portal_view(&root, &helper, &source, &portal).expect("portal view");
        assert!(!view.animation.frames.is_empty());
        assert!(view.animation.frames[0].width > 1);
        assert!(view
            .animation
            .frames
            .iter()
            .any(|f| f.rgba.chunks(4).any(|p| p[3] != 0)));

        let icons = load_minimap_icons(&root, &helper, &source).expect("icons");
        for (name, icon) in [
            ("portal", &icons.portal),
            ("npc", &icons.npc),
            ("hidden", &icons.hidden_portal),
            ("transport", &icons.transport),
            ("shop", &icons.shop),
            ("trunk", &icons.trunk),
            ("arrowup", &icons.arrow_up),
            ("enchantportal", &icons.enchant_portal),
            ("eventnpc", &icons.event_npc),
        ] {
            let (w, h, rgba) = icon.as_ref().unwrap_or_else(|| panic!("{name} icon"));
            assert!(*w > 1 && *h > 1, "{name}: {w}x{h}");
            assert_eq!(rgba.len(), (*w * *h * 4) as usize);
        }
        // 몹 아이콘은 `minimap/mob/<type>` 13종.
        assert!(icons.mob.len() >= 10, "mob icons: {}", icons.mob.len());
        let (w, h, rgba) = icons.mob[1].as_ref().expect("mob icon 1");
        assert!(*w > 1 && *h > 1, "mob icon 1: {w}x{h}");
        assert_eq!(rgba.len(), (*w * *h * 4) as usize);
    }

    #[test]
    fn loads_real_npc_and_mob_frames() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let npc = wz_db::MapLife {
            index: 0,
            id: "1541000".into(),
            life_type: "n".into(),
            x: -590,
            y: 230,
            flip: true,
            ..Default::default()
        };
        let Some(view) = load_life_view(&root, &npc) else {
            return;
        };
        assert!(view.npc);
        assert!(view.flip);
        assert!(!view.animation.frames.is_empty());
        assert!(view.animation.frames[0].width > 1);
        assert!(view
            .animation
            .frames
            .iter()
            .any(|f| f.rgba.chunks(4).any(|p| p[3] != 0)));

        let mob = wz_db::MapLife {
            index: 1,
            id: "100100".into(),
            life_type: "m".into(),
            x: 0,
            y: 0,
            ..Default::default()
        };
        if let Some(view) = load_life_view(&root, &mob) {
            assert!(!view.npc);
            assert!(!view.animation.frames.is_empty());
            assert!(!view.walk.frames.is_empty(), "mob move frames");
            assert!(!view.hit.frames.is_empty(), "mob hit frames");
            assert!(!view.die.frames.is_empty(), "mob die frames");
        }

        // 실제 맵 발판 + 실제 몹 프레임으로 AI 이동 검증.
        let map_path = root
            .join("Map")
            .join("Map")
            .join("Map0")
            .join("Map0_000.wz");
        if map_path.exists() {
            let archive = wz_core::WzArchive::open(&map_path).unwrap();
            let tree = archive.read_tree().unwrap();
            if let Some(entry) = tree
                .root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some("000020000.img"))
            {
                let node = archive.parse_image_at(entry.offset.unwrap()).unwrap();
                let map = wz_db::MapData::parse_from_node(&node);
                let real = map
                    .life
                    .iter()
                    .find(|l| l.life_type == "m")
                    .expect("mob life");
                let mut patrol = wz_db::MapLife {
                    id: "100100".into(),
                    life_type: "m".into(),
                    x: real.x,
                    y: real.y,
                    fh: real.fh,
                    rx0: Some(real.x - 50),
                    rx1: Some(real.x + 50),
                    ..Default::default()
                };
                let mut view = load_life_view(&root, &patrol).expect("mob view");
                let before = view.position_x;
                view.tick(1.0, 0.0, &map.footholds_by_id, [9999.0, 9999.0]);
                assert!((view.position_x - before).abs() > 1.0);
                assert!(view.moving);
                // 발판이 있으면 y가 발판 위로 보정된다.
                if map.footholds_by_id.contains_key(&patrol.fh) {
                    assert!((view.position_y - real.y as f32).abs() < 200.0);
                }
                patrol.rx0 = None;
                patrol.rx1 = None;
            }
        }
    }

    #[test]
    fn loads_real_minimap_canvas() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let path = root
            .join("Map")
            .join("Map")
            .join("Map0")
            .join("Map0_000.wz");
        if !path.exists() {
            return;
        }
        let archive = wz_core::WzArchive::open(&path).unwrap();
        let tree = archive.read_tree().unwrap();
        let entry = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some("000010000.img"))
            .expect("000010000.img");
        let node = archive.parse_image_at(entry.offset.unwrap()).unwrap();
        let map = wz_db::MapData::parse_from_node(&node);
        let info = map.mini_map.expect("miniMap info");
        assert_eq!(info.width, 2313);
        assert_eq!(info.height, 1592);
        assert_eq!(info.center_x, 1338);
        assert_eq!(info.mag, 4);
        let (w, h, rgba) = load_minimap_canvas(&root, &node).expect("minimap canvas");
        assert!(w > 1 && h > 1);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert!(rgba.chunks(4).any(|p| p[3] != 0));
    }

    #[test]
    fn loads_background_frames_with_no_and_tile_mode() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let path = root
            .join("Map")
            .join("Map")
            .join("Map0")
            .join("Map0_000.wz");
        if !path.exists() {
            return;
        }
        let archive = wz_core::WzArchive::open(&path).unwrap();
        let tree = archive.read_tree().unwrap();
        let entry = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some("000010000.img"))
            .expect("000010000.img");
        let node = archive.parse_image_at(entry.offset.unwrap()).unwrap();
        let map = wz_db::MapData::parse_from_node(&node);

        let layer = load_background_layer(&root, &map.backgrounds[1]).expect("tile background");
        assert_eq!(layer.cx, 0);
        // WZ type 4 → Horizontal | ScrollHorizontal (5).
        assert_eq!(layer.tile_mode, 5);
        assert_eq!(layer.rx, -1);
        assert!(!layer.frames.is_empty());
        assert!(layer.width() > 0 && layer.height() > 0);

        let tiled = load_background_layer(&root, &map.backgrounds[7]).expect("cx background");
        assert_eq!(tiled.cx, 1200);
        assert_eq!(tiled.tile_mode, 1);
    }

    #[test]
    fn loads_particle_desc_and_texture() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let name = "adventure2022_tree_burn_00_Fog2";
        let Some(node) = find_particle_desc_node(&root, name) else {
            return;
        };
        let desc = wz_db::particle::parse_particle_desc(&node);
        assert_eq!(desc.total_particle, 10);
        assert_eq!(desc.life, 2.0);
        let outlink = desc.texture.outlink.clone().expect("outlink");
        let Some((w, h, rgba)) = load_particle_texture(&root, &outlink) else {
            return;
        };
        assert!(w > 1 && h > 1);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        let layer = crate::particles::MapParticleLayer {
            desc,
            texture: (w, h, rgba),
            origin: (0, 0),
            points: vec![(-825, -167)],
            z: 0,
            rx: -100,
            ry: -100,
        };
        let sprites = crate::particles::sample_layer(&layer, 0.5, [0.0, 0.0]);
        assert_eq!(sprites.len(), 10);
    }

    #[test]
    fn loads_reactor_stages_and_hit() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let reactor = wz_db::MapReactor {
            index: 0,
            id: 1002009,
            x: -302,
            y: 253,
            ..Default::default()
        };
        let Some(view) = load_reactor_view(&root, &reactor) else {
            return;
        };
        assert_eq!(view.id, 1002009);
        // 이 리액터는 stage 0/3 이 hit 프레임만 가진다.
        assert!(view.hits.contains_key(&0));
        let hit = &view.hits[&0];
        assert_eq!(hit.frames.len(), 2);
        assert_eq!((hit.frames[0].width, hit.frames[0].height), (64, 45));
        assert!(hit.frames[0].rgba.chunks(4).any(|p| p[3] != 0));

        let visible = wz_db::MapReactor {
            index: 1,
            id: 100000,
            x: 0,
            y: 0,
            ..Default::default()
        };
        if let Some(view) = load_reactor_view(&root, &visible) {
            let stage0 = view.stages.get(&0).expect("stage 0");
            assert_eq!((stage0.frames[0].width, stage0.frames[0].height), (29, 35));
        }
    }
}
