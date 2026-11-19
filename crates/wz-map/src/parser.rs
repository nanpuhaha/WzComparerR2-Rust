use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;
use wz_core::Structure;

use crate::error::Result;
use crate::model::{
    BackItem, BackType, Foothold, LadderRopeItem, LifeItem, LifeType, MapData, MapInfo,
    MiniMapInfo, ObjItem, PortalItem, PortalType, Rect, TileItem,
};

/// Extract an integer from a node's value.
pub fn node_int(tree: &Tree, node: NodeId, default: i32) -> i32 {
    match tree.get(node).value.as_ref() {
        Some(Value::Int(v)) => *v,
        Some(Value::Short(v)) => *v as i32,
        Some(Value::Long(v)) => *v as i32,
        Some(Value::Float(v)) => *v as i32,
        Some(Value::Double(v)) => *v as i32,
        Some(Value::Text(s)) => s.parse::<i32>().unwrap_or(default),
        _ => default,
    }
}

/// Helper to read an integer property from a named child node.
pub fn get_int(tree: &Tree, parent: NodeId, name: &str, default: i32) -> i32 {
    if let Some(child_id) = tree.child(parent, name) {
        node_int(tree, child_id, default)
    } else {
        default
    }
}

/// Extract a string from a node's value.
pub fn node_string(tree: &Tree, node: NodeId) -> Option<String> {
    match tree.get(node).value.as_ref() {
        Some(Value::Text(s)) => Some(s.clone()),
        Some(Value::Int(v)) => Some(v.to_string()),
        Some(Value::Short(v)) => Some(v.to_string()),
        Some(Value::Long(v)) => Some(v.to_string()),
        _ => None,
    }
}

/// Helper to read a string property from a named child node.
pub fn get_string(tree: &Tree, parent: NodeId, name: &str) -> Option<String> {
    let child_id = tree.child(parent, name)?;
    node_string(tree, child_id)
}

/// Extract a boolean from a node's value.
pub fn node_bool(tree: &Tree, node: NodeId, default: bool) -> bool {
    match tree.get(node).value.as_ref() {
        Some(Value::Int(v)) => *v != 0,
        Some(Value::Short(v)) => *v != 0,
        Some(Value::Text(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
        _ => default,
    }
}

/// Helper to read a boolean property from a named child node.
pub fn get_bool(tree: &Tree, parent: NodeId, name: &str, default: bool) -> bool {
    if let Some(child_id) = tree.child(parent, name) {
        node_bool(tree, child_id, default)
    } else {
        default
    }
}

/// Parse a Map `.img` node into a complete `MapData` domain structure.
pub fn parse_map(st: &mut Structure, map_img_node: NodeId, map_id: &str) -> Result<MapData> {
    let mut map = MapData::new(map_id);

    // 1. Parse `info` node
    if let Some(info_id) = st.tree.child(map_img_node, "info") {
        map.info = parse_map_info(&st.tree, info_id);
    }

    // 2. Parse `back` node
    if let Some(back_id) = st.tree.child(map_img_node, "back") {
        map.backs = parse_backs(&st.tree, back_id);
    }

    // 3. Parse layers 0..=7 (tiles and objects)
    for layer_idx in 0..8 {
        let layer_name = layer_idx.to_string();
        if let Some(layer_node) = st.tree.child(map_img_node, &layer_name) {
            let (tiles, objs) = parse_layer(&st.tree, layer_node, layer_idx);
            map.layers[layer_idx].tiles = tiles;
            map.layers[layer_idx].objs = objs;
        }
    }

    // 4. Parse `foothold` node
    if let Some(fh_id) = st.tree.child(map_img_node, "foothold") {
        map.footholds = parse_footholds(&st.tree, fh_id);
    }

    // 5. Parse `portal` node
    if let Some(portal_id) = st.tree.child(map_img_node, "portal") {
        map.portals = parse_portals(&st.tree, portal_id);
    }

    // 6. Parse `ladderRope` node
    if let Some(lr_id) = st.tree.child(map_img_node, "ladderRope") {
        map.ladder_ropes = parse_ladder_ropes(&st.tree, lr_id);
    }

    // 7. Parse `life` node
    if let Some(life_id) = st.tree.child(map_img_node, "life") {
        map.life = parse_life(&st.tree, life_id);
    }

    // 8. Parse `miniMap` node
    if let Some(mm_id) = st.tree.child(map_img_node, "miniMap") {
        map.mini_map = parse_mini_map(st, mm_id);
    }

    Ok(map)
}

fn parse_map_info(tree: &Tree, info_id: NodeId) -> MapInfo {
    let bgm = get_string(tree, info_id, "bgm").unwrap_or_default();
    let map_mark = get_string(tree, info_id, "mapMark").unwrap_or_default();

    let vr_rect = match (
        tree.child(info_id, "VRLeft"),
        tree.child(info_id, "VRTop"),
        tree.child(info_id, "VRRight"),
        tree.child(info_id, "VRBottom"),
    ) {
        (Some(l), Some(t), Some(r), Some(b)) => Some(Rect::new(
            node_int(tree, l, 0),
            node_int(tree, t, 0),
            node_int(tree, r, 0),
            node_int(tree, b, 0),
        )),
        _ => None,
    };

    let cloud = get_bool(tree, info_id, "cloud", false);
    let swim = get_bool(tree, info_id, "swim", false);
    let town = get_bool(tree, info_id, "town", false);
    let return_map = tree
        .child(info_id, "returnMap")
        .map(|id| node_int(tree, id, 0));
    let forced_return = tree
        .child(info_id, "forcedReturn")
        .map(|id| node_int(tree, id, 0));
    let map_desc = get_string(tree, info_id, "mapDesc");
    let street_name = get_string(tree, info_id, "streetName");
    let map_name = get_string(tree, info_id, "mapName");

    MapInfo {
        bgm,
        map_mark,
        vr_rect,
        cloud,
        swim,
        town,
        return_map,
        forced_return,
        map_desc,
        street_name,
        map_name,
    }
}

fn parse_backs(tree: &Tree, back_node: NodeId) -> Vec<BackItem> {
    let mut backs = Vec::new();
    let back_data = tree.get(back_node);

    for (idx, &child_id) in back_data.children.iter().enumerate() {
        let b_s = get_string(tree, child_id, "bS").unwrap_or_default();
        let no = get_int(tree, child_id, "no", 0);
        let x = get_int(tree, child_id, "x", 0);
        let y = get_int(tree, child_id, "y", 0);
        let rx = get_int(tree, child_id, "rx", -100);
        let ry = get_int(tree, child_id, "ry", -100);
        let back_type = BackType::from(get_int(tree, child_id, "type", 0));
        let cx = get_int(tree, child_id, "cx", 0);
        let cy = get_int(tree, child_id, "cy", 0);
        let alpha = get_int(tree, child_id, "a", 255).clamp(0, 255) as u8;
        let front = get_bool(tree, child_id, "front", false);
        let ani = get_bool(tree, child_id, "ani", false);
        let flip = get_bool(tree, child_id, "f", false);

        backs.push(BackItem {
            id: idx,
            b_s,
            no,
            x,
            y,
            rx,
            ry,
            back_type,
            cx,
            cy,
            alpha,
            front,
            ani,
            flip,
        });
    }

    backs
}

fn parse_layer(tree: &Tree, layer_node: NodeId, layer_idx: usize) -> (Vec<TileItem>, Vec<ObjItem>) {
    let mut tiles = Vec::new();
    let mut objs = Vec::new();

    let default_ts = if let Some(info_id) = tree.child(layer_node, "info") {
        get_string(tree, info_id, "tS").unwrap_or_default()
    } else {
        String::new()
    };

    if let Some(tile_container) = tree.child(layer_node, "tile") {
        let tile_data = tree.get(tile_container);
        for &item_id in &tile_data.children {
            let u = get_string(tree, item_id, "u").unwrap_or_default();
            let no = get_int(tree, item_id, "no", 0);
            let x = get_int(tree, item_id, "x", 0);
            let y = get_int(tree, item_id, "y", 0);
            let z = get_int(tree, item_id, "z", 0);
            let tile_set = get_string(tree, item_id, "tS").unwrap_or_else(|| default_ts.clone());

            tiles.push(TileItem {
                tile_set,
                u,
                no,
                x,
                y,
                z,
                layer: layer_idx,
            });
        }
    }

    if let Some(obj_container) = tree.child(layer_node, "obj") {
        let obj_data = tree.get(obj_container);
        for &item_id in &obj_data.children {
            let o_s = get_string(tree, item_id, "oS").unwrap_or_default();
            let l0 = get_string(tree, item_id, "l0").unwrap_or_default();
            let l1 = get_string(tree, item_id, "l1").unwrap_or_default();
            let l2 = get_string(tree, item_id, "l2").unwrap_or_default();
            let x = get_int(tree, item_id, "x", 0);
            let y = get_int(tree, item_id, "y", 0);
            let z = get_int(tree, item_id, "z", 0);
            let z_m = get_int(tree, item_id, "zM", 0);
            let flip = get_bool(tree, item_id, "f", false);
            let ani = get_bool(tree, item_id, "ani", false);

            objs.push(ObjItem {
                o_s,
                l0,
                l1,
                l2,
                x,
                y,
                z,
                z_m,
                flip,
                layer: layer_idx,
                ani,
            });
        }
    }

    (tiles, objs)
}

fn parse_footholds(tree: &Tree, fh_root: NodeId) -> Vec<Foothold> {
    let mut footholds = Vec::new();
    let fh_data = tree.get(fh_root);

    for &layer_node in &fh_data.children {
        let layer_val = tree.get(layer_node).text.parse::<usize>().unwrap_or(0);
        let layer_data = tree.get(layer_node);

        for &group_node in &layer_data.children {
            let group_val = tree.get(group_node).text.parse::<usize>().unwrap_or(0);
            let group_data = tree.get(group_node);

            for &id_node in &group_data.children {
                let id_val = tree.get(id_node).text.parse::<i32>().unwrap_or(0);
                let x1 = get_int(tree, id_node, "x1", 0);
                let y1 = get_int(tree, id_node, "y1", 0);
                let x2 = get_int(tree, id_node, "x2", 0);
                let y2 = get_int(tree, id_node, "y2", 0);
                let prev = get_int(tree, id_node, "prev", 0);
                let next = get_int(tree, id_node, "next", 0);

                footholds.push(Foothold {
                    id: id_val,
                    layer: layer_val,
                    group: group_val,
                    x1,
                    y1,
                    x2,
                    y2,
                    prev,
                    next,
                });
            }
        }
    }

    footholds
}

fn parse_portals(tree: &Tree, portal_node: NodeId) -> Vec<PortalItem> {
    let mut portals = Vec::new();
    let portal_data = tree.get(portal_node);

    for &item_id in &portal_data.children {
        let id = tree.get(item_id).text.parse::<i32>().unwrap_or(0);
        let pn = get_string(tree, item_id, "pn").unwrap_or_default();
        let pt = PortalType::from(get_int(tree, item_id, "pt", 0));
        let x = get_int(tree, item_id, "x", 0);
        let y = get_int(tree, item_id, "y", 0);
        let tm = get_int(tree, item_id, "tm", 999999999);
        let tn = get_string(tree, item_id, "tn").unwrap_or_default();
        let script = get_string(tree, item_id, "script");

        portals.push(PortalItem {
            id,
            pn,
            pt,
            x,
            y,
            tm,
            tn,
            script,
        });
    }

    portals
}

fn parse_ladder_ropes(tree: &Tree, lr_node: NodeId) -> Vec<LadderRopeItem> {
    let mut items = Vec::new();
    let lr_data = tree.get(lr_node);

    for &item_id in &lr_data.children {
        let id = tree.get(item_id).text.parse::<i32>().unwrap_or(0);
        let x = get_int(tree, item_id, "x", 0);
        let y1 = get_int(tree, item_id, "y1", 0);
        let y2 = get_int(tree, item_id, "y2", 0);
        let is_rope = get_int(tree, item_id, "l", 0) != 0;
        let uf = get_bool(tree, item_id, "uf", false);

        items.push(LadderRopeItem {
            id,
            x,
            y1,
            y2,
            is_rope,
            uf,
        });
    }

    items
}

fn parse_life(tree: &Tree, life_node: NodeId) -> Vec<LifeItem> {
    let mut life = Vec::new();
    let life_data = tree.get(life_node);

    for &item_id in &life_data.children {
        let id = get_string(tree, item_id, "id").unwrap_or_default();
        let type_str = get_string(tree, item_id, "type").unwrap_or_else(|| "n".to_string());
        let life_type = if type_str.eq_ignore_ascii_case("m") {
            LifeType::Monster
        } else {
            LifeType::Npc
        };

        let x = get_int(tree, item_id, "x", 0);
        let y = get_int(tree, item_id, "y", 0);
        let flip = get_bool(tree, item_id, "f", false);
        let rx0 = get_int(tree, item_id, "rx0", x - 50);
        let rx1 = get_int(tree, item_id, "rx1", x + 50);
        let cy = get_int(tree, item_id, "cy", y);
        let hide = get_bool(tree, item_id, "hide", false);

        life.push(LifeItem {
            id,
            life_type,
            x,
            y,
            flip,
            rx0,
            rx1,
            cy,
            hide,
        });
    }

    life
}

fn parse_mini_map(st: &mut Structure, mm_node: NodeId) -> Option<MiniMapInfo> {
    let canvas_node = st.tree.child(mm_node, "canvas")?;

    let width = get_int(&st.tree, mm_node, "width", 0).max(0) as u32;
    let height = get_int(&st.tree, mm_node, "height", 0).max(0) as u32;
    let center_x = get_int(&st.tree, mm_node, "centerX", 0);
    let center_y = get_int(&st.tree, mm_node, "centerY", 0);
    let magnification = get_int(&st.tree, mm_node, "mag", 4);

    let canvas_rgba8 = if let Some(img_id) = st.tree.image_of(canvas_node) {
        st.canvas_rgba8(img_id, canvas_node, 0)
            .ok()
            .map(|(_, _, rgba)| rgba)
    } else {
        None
    };

    Some(MiniMapInfo {
        width,
        height,
        center_x,
        center_y,
        magnification,
        canvas_rgba8,
    })
}
