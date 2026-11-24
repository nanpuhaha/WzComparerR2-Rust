use serde::{Deserialize, Serialize};

/// 2D integer bounding box rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    pub fn union(&self, other: &Rect) -> Rect {
        Rect {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// MapleStory map background scroll and tiling type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackType {
    /// 0: Regular single image (no repeat, no scroll).
    #[default]
    Regular = 0,
    /// 1: Horizontal repeating tile.
    HTiled = 1,
    /// 2: Vertical repeating tile.
    VTiled = 2,
    /// 3: Both Horizontal and Vertical repeating tile.
    HVTiled = 3,
    /// 4: Horizontal scrolling animated background.
    HScroll = 4,
    /// 5: Vertical scrolling animated background.
    VScroll = 5,
    /// 6: Horizontal repeating tile + Horizontal scrolling.
    HTiledHScroll = 6,
    /// 7: Vertical repeating tile + Vertical scrolling.
    VTiledVScroll = 7,
}

impl From<i32> for BackType {
    fn from(val: i32) -> Self {
        match val {
            1 => BackType::HTiled,
            2 => BackType::VTiled,
            3 => BackType::HVTiled,
            4 => BackType::HScroll,
            5 => BackType::VScroll,
            6 => BackType::HTiledHScroll,
            7 => BackType::VTiledVScroll,
            _ => BackType::Regular,
        }
    }
}

/// Background sprite item defined in `MapID.img/back`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackItem {
    pub id: usize,
    pub b_s: String,
    pub no: i32,
    pub x: i32,
    pub y: i32,
    pub rx: i32,
    pub ry: i32,
    pub back_type: BackType,
    pub cx: i32,
    pub cy: i32,
    pub alpha: u8,
    pub front: bool,
    pub ani: bool,
    pub flip: bool,
}

/// Tile item placed on a map layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileItem {
    pub tile_set: String,
    pub u: String,
    pub no: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub layer: usize,
}

/// Object item placed on a map layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjItem {
    pub o_s: String,
    pub l0: String,
    pub l1: String,
    pub l2: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub z_m: i32,
    pub flip: bool,
    pub layer: usize,
    pub ani: bool,
}

/// Foothold line segment for physics and collision detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Foothold {
    pub id: i32,
    pub layer: usize,
    pub group: usize,
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub prev: i32,
    pub next: i32,
}

/// Portal types in MapleStory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PortalType {
    /// 0: Starting spawn point (sp).
    #[default]
    StartPoint,
    /// 1: Invisible portal (pi).
    Invisible,
    /// 2: Visible portal (pv).
    Visible,
    /// 3: Collision script portal (pc).
    Collision,
    /// 4: Hidden portal (ph).
    Hidden,
    /// 5: Touch portal (tp).
    Touch,
    /// 6: Script portal (ps).
    Script,
    /// Other portal types.
    Other(i32),
}

impl From<i32> for PortalType {
    fn from(val: i32) -> Self {
        match val {
            0 => PortalType::StartPoint,
            1 => PortalType::Invisible,
            2 => PortalType::Visible,
            3 => PortalType::Collision,
            4 => PortalType::Hidden,
            5 => PortalType::Touch,
            6 => PortalType::Script,
            other => PortalType::Other(other),
        }
    }
}

/// Portal node definition in `MapID.img/portal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalItem {
    pub id: i32,
    pub pn: String,
    pub pt: PortalType,
    pub x: i32,
    pub y: i32,
    pub tm: i32,
    pub tn: String,
    pub script: Option<String>,
}

/// Ladder or Rope vertical climbable segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LadderRopeItem {
    pub id: i32,
    pub x: i32,
    pub y1: i32,
    pub y2: i32,
    /// `false` for ladder, `true` for rope.
    pub is_rope: bool,
    pub uf: bool,
}

/// Type of life entity placed on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LifeType {
    Npc,
    Monster,
}

/// NPC or Monster spawn placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeItem {
    pub id: String,
    pub life_type: LifeType,
    pub x: i32,
    pub y: i32,
    pub flip: bool,
    pub rx0: i32,
    pub rx1: i32,
    pub cy: i32,
    pub hide: bool,
}

/// Map layer containing tiles and objects (0..=7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapLayer {
    pub index: usize,
    pub tiles: Vec<TileItem>,
    pub objs: Vec<ObjItem>,
}

/// General map metadata defined in `MapID.img/info`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapInfo {
    pub bgm: String,
    pub map_mark: String,
    pub vr_rect: Option<Rect>,
    pub cloud: bool,
    pub swim: bool,
    pub town: bool,
    pub return_map: Option<i32>,
    pub forced_return: Option<i32>,
    pub map_desc: Option<String>,
    pub street_name: Option<String>,
    pub map_name: Option<String>,
}

/// MiniMap information for in-game mini radar preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MiniMapInfo {
    pub width: u32,
    pub height: u32,
    pub center_x: i32,
    pub center_y: i32,
    pub magnification: i32,
    #[serde(skip)]
    pub canvas_rgba8: Option<Vec<u8>>,
}

/// Complete parsed MapleStory map domain model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapData {
    pub map_id: String,
    pub info: MapInfo,
    pub layers: Vec<MapLayer>,
    pub backs: Vec<BackItem>,
    pub footholds: Vec<Foothold>,
    pub portals: Vec<PortalItem>,
    pub ladder_ropes: Vec<LadderRopeItem>,
    pub life: Vec<LifeItem>,
    pub mini_map: Option<MiniMapInfo>,
}

impl MapData {
    pub fn new(map_id: impl Into<String>) -> Self {
        let mut layers = Vec::with_capacity(8);
        for i in 0..8 {
            layers.push(MapLayer {
                index: i,
                tiles: Vec::new(),
                objs: Vec::new(),
            });
        }
        Self {
            map_id: map_id.into(),
            info: MapInfo::default(),
            layers,
            backs: Vec::new(),
            footholds: Vec::new(),
            portals: Vec::new(),
            ladder_ropes: Vec::new(),
            life: Vec::new(),
            mini_map: None,
        }
    }

    /// Calculate the effective world bounding box. If VR boundaries are present
    /// in `info`, returns `vr_rect`. Otherwise, computes the axis-aligned bounding
    /// box enclosing all tiles, objects, footholds, and portals.
    pub fn calculate_bounds(&self) -> Rect {
        if let Some(vr) = self.info.vr_rect {
            return vr;
        }

        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        let mut has_points = false;

        for layer in &self.layers {
            for tile in &layer.tiles {
                min_x = min_x.min(tile.x);
                min_y = min_y.min(tile.y);
                max_x = max_x.max(tile.x + 90);
                max_y = max_y.max(tile.y + 60);
                has_points = true;
            }
            for obj in &layer.objs {
                min_x = min_x.min(obj.x - 50);
                min_y = min_y.min(obj.y - 50);
                max_x = max_x.max(obj.x + 50);
                max_y = max_y.max(obj.y + 50);
                has_points = true;
            }
        }

        for fh in &self.footholds {
            min_x = min_x.min(fh.x1.min(fh.x2));
            min_y = min_y.min(fh.y1.min(fh.y2));
            max_x = max_x.max(fh.x1.max(fh.x2));
            max_y = max_y.max(fh.y1.max(fh.y2));
            has_points = true;
        }

        for portal in &self.portals {
            min_x = min_x.min(portal.x - 20);
            min_y = min_y.min(portal.y - 20);
            max_x = max_x.max(portal.x + 20);
            max_y = max_y.max(portal.y + 20);
            has_points = true;
        }

        if !has_points {
            return Rect::new(-400, -300, 400, 300);
        }

        Rect::new(min_x - 50, min_y - 50, max_x + 50, max_y + 50)
    }
}
