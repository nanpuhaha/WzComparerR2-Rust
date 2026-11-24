use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::Structure;

use crate::model::PortalType;

/// Decoded 2D sprite with origin vector and dimensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSprite {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub origin_x: i32,
    pub origin_y: i32,
}

impl MapSprite {
    pub fn new(rgba: Vec<u8>, width: u32, height: u32, origin_x: i32, origin_y: i32) -> Self {
        Self {
            rgba,
            width,
            height,
            origin_x,
            origin_y,
        }
    }

    /// Create a fallback solid colored rectangle sprite with center origin.
    pub fn create_colored_rect(width: u32, height: u32, r: u8, g: u8, b: u8, a: u8) -> Self {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            rgba.push(r);
            rgba.push(g);
            rgba.push(b);
            rgba.push(a);
        }
        Self {
            rgba,
            width,
            height,
            origin_x: (width / 2) as i32,
            origin_y: (height / 2) as i32,
        }
    }
}

/// In-memory asset loader and cache for map tiles, objects, and backgrounds.
#[derive(Debug, Clone, Default)]
pub struct MapAssetLoader {
    cache: HashMap<String, Option<MapSprite>>,
}

impl MapAssetLoader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear all cached textures.
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// Load or retrieve cached tile sprite (`Map/Tile/{tS}.img/{u}/{no}`).
    pub fn get_tile_sprite(
        &mut self,
        st: &mut Structure,
        tile_set: &str,
        u: &str,
        no: i32,
    ) -> Option<&MapSprite> {
        let key = format!("tile:{tile_set}:{u}:{no}");
        if !self.cache.contains_key(&key) {
            let sprite = self.load_tile_sprite_internal(st, tile_set, u, no);
            self.cache.insert(key.clone(), sprite);
        }
        self.cache.get(&key)?.as_ref()
    }

    /// Load or retrieve cached object sprite (`Map/Obj/{oS}.img/{l0}/{l1}/{l2}/{frame}`).
    pub fn get_obj_sprite(
        &mut self,
        st: &mut Structure,
        o_s: &str,
        l0: &str,
        l1: &str,
        l2: &str,
        frame: usize,
    ) -> Option<&MapSprite> {
        let key = format!("obj:{o_s}:{l0}:{l1}:{l2}:{frame}");
        if !self.cache.contains_key(&key) {
            let sprite = self.load_obj_sprite_internal(st, o_s, l0, l1, l2, frame);
            self.cache.insert(key.clone(), sprite);
        }
        self.cache.get(&key)?.as_ref()
    }

    /// Load or retrieve cached background sprite (`Map/Back/{bS}.img/back/{no}` or `ani/{no}`).
    pub fn get_back_sprite(
        &mut self,
        st: &mut Structure,
        b_s: &str,
        no: i32,
        ani: bool,
        frame: usize,
    ) -> Option<&MapSprite> {
        let key = format!("back:{b_s}:{no}:{ani}:{frame}");
        if !self.cache.contains_key(&key) {
            let sprite = self.load_back_sprite_internal(st, b_s, no, ani, frame);
            self.cache.insert(key.clone(), sprite);
        }
        self.cache.get(&key)?.as_ref()
    }

    /// Load or retrieve portal icon sprite.
    pub fn get_portal_sprite(
        &mut self,
        st: &mut Structure,
        portal_type: PortalType,
    ) -> Option<&MapSprite> {
        let key = format!("portal:{:?}", portal_type);
        if !self.cache.contains_key(&key) {
            let sprite = self.load_portal_sprite_internal(st, portal_type);
            self.cache.insert(key.clone(), sprite);
        }
        self.cache.get(&key)?.as_ref()
    }

    fn decode_canvas_node(&self, st: &mut Structure, canvas_node: NodeId) -> Option<MapSprite> {
        let img_id = st.tree.image_of(canvas_node)?;
        let (width, height, rgba) = st.canvas_rgba8(img_id, canvas_node, 0).ok()?;

        let mut origin_x = 0;
        let mut origin_y = 0;
        if let Some(orig_id) = st.tree.child(canvas_node, "origin") {
            if let Some(Value::Vector(v)) = st.tree.get(orig_id).value.as_ref() {
                origin_x = v.x;
                origin_y = v.y;
            }
        }

        Some(MapSprite::new(rgba, width, height, origin_x, origin_y))
    }

    fn find_sub_canvas(&self, st: &Structure, root_path: &str, sub_path: &str) -> Option<NodeId> {
        let tree = &st.tree;
        let candidates = [
            format!("{root_path}/{sub_path}"),
            format!("Map/{root_path}/{sub_path}"),
            format!("Map.wz/{root_path}/{sub_path}"),
        ];

        for path in &candidates {
            if let Some(node) = tree.find_path(st.root, path) {
                if matches!(tree.get(node).value, Some(Value::Canvas(_))) {
                    return Some(node);
                }
            }
        }
        None
    }

    fn load_tile_sprite_internal(
        &self,
        st: &mut Structure,
        tile_set: &str,
        u: &str,
        no: i32,
    ) -> Option<MapSprite> {
        let root = format!("Tile/{tile_set}.img");
        let sub = format!("{u}/{no}");
        let node = self.find_sub_canvas(st, &root, &sub)?;
        self.decode_canvas_node(st, node)
    }

    fn load_obj_sprite_internal(
        &self,
        st: &mut Structure,
        o_s: &str,
        l0: &str,
        l1: &str,
        l2: &str,
        frame: usize,
    ) -> Option<MapSprite> {
        let root = format!("Obj/{o_s}.img");
        let sub_with_frame = format!("{l0}/{l1}/{l2}/{frame}");
        if let Some(node) = self.find_sub_canvas(st, &root, &sub_with_frame) {
            return self.decode_canvas_node(st, node);
        }

        let sub_direct = format!("{l0}/{l1}/{l2}");
        if let Some(node) = self.find_sub_canvas(st, &root, &sub_direct) {
            return self.decode_canvas_node(st, node);
        }

        None
    }

    fn load_back_sprite_internal(
        &self,
        st: &mut Structure,
        b_s: &str,
        no: i32,
        ani: bool,
        frame: usize,
    ) -> Option<MapSprite> {
        let root = format!("Back/{b_s}.img");
        let sub = if ani {
            format!("ani/{no}/{frame}")
        } else {
            format!("back/{no}")
        };

        let node = self.find_sub_canvas(st, &root, &sub)?;
        self.decode_canvas_node(st, node)
    }

    fn load_portal_sprite_internal(
        &self,
        st: &mut Structure,
        portal_type: PortalType,
    ) -> Option<MapSprite> {
        let prefix = match portal_type {
            PortalType::StartPoint => "sp",
            PortalType::Invisible => "pi",
            PortalType::Visible => "pv",
            PortalType::Collision => "pc",
            PortalType::Hidden => "ph",
            PortalType::Touch => "tp",
            PortalType::Script => "ps",
            PortalType::Other(_) => "pv",
        };

        let helper_path = format!("MapHelper.img/portal/editor/{prefix}");
        if let Some(node) =
            self.find_sub_canvas(st, "MapHelper.img", &format!("portal/editor/{prefix}"))
        {
            return self.decode_canvas_node(st, node);
        }
        if let Some(node) = st.tree.find_path(st.root, &helper_path) {
            return self.decode_canvas_node(st, node);
        }

        let (r, g, b) = match portal_type {
            PortalType::StartPoint => (50, 220, 50),
            PortalType::Invisible | PortalType::Hidden => (240, 220, 40),
            PortalType::Visible => (40, 180, 255),
            PortalType::Collision | PortalType::Touch => (255, 120, 40),
            PortalType::Script => (220, 50, 220),
            PortalType::Other(_) => (180, 180, 180),
        };
        Some(MapSprite::create_colored_rect(24, 24, r, g, b, 200))
    }
}
