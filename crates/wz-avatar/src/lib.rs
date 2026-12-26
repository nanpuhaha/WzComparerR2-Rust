//! WzComparerR2 Avatar Rendering & Assembly Engine.
//!
//! Provides MapleStory 29-slot avatar management, bone hierarchy construction,
//! relative anchor (`navel`, `brow`, `neck`, etc.) positioning, and Z-Map layer sorting.

#![recursion_limit = "256"]

use std::sync::Arc;

pub mod addition;
pub mod astra_job_req;
pub mod chara_equip;
pub mod chara_load;
pub mod chara_loader;
pub mod chara_node;
pub mod character;
pub mod character_status;
mod compose;
pub mod familiar;
pub mod familiar_tooltip;
pub mod frame;
pub mod frame_bake;
mod frame_layers;
pub mod gear;
pub mod gear_level_info;
pub mod gear_sealed_info;
pub mod gear_tooltip;
pub mod item;
pub mod item_tooltip_canvas;
pub mod job_name;
mod loader;
pub mod map_model;
pub mod mix;
pub mod mob;
pub mod mob_tooltip;
pub mod morph;
pub mod morph_tooltip;
pub mod npc;
pub mod prism;
pub mod quest;
pub mod recipe;
pub mod recipe_tooltip;
pub mod scene;
pub mod set_item;
pub mod set_item_tooltip;
pub mod skill;
pub mod skill_force;
mod stats;
pub mod tooltip_renderers;
pub mod zmap;
pub use addition::{
    get_personality_level, get_week_day_string, parse_addition_node, parse_additions_from_info,
    parse_day_of_week, sort_additions, Addition, AdditionType,
};
pub use astra_job_req::{
    extra_job_req_string_for_gear, get_astra_extra_job_req_string, AstraSubWeaponInfo,
};
pub use chara_equip::{
    AddGearOutcome, CharaEquip, RemovedGear, PENDANT_COUNT, RING_COUNT, SLOT_COUNT,
};
pub use chara_load::{load_gear_by_id, load_gear_by_id_with, load_set_items, Cancelled};
pub use chara_loader::{
    astra_sub_weapons_from_image, destiny_weapons_from_image, CharaIndexDigests, CharaSimLoader,
    CollectionDigest,
};
pub use chara_node::{BitmapOriginRef, DataRootLookup, WzLookup};
pub use character::{
    chara_prop_json, ChangeGearError, Character, FormulaVersion, TAB_COUNT, TAB_SIZE,
};
pub use character_status::CharacterStatus;
pub use compose::{bounding_box, compose, ComposeError, ComposedFrame, LayerSource};
pub use familiar::Familiar;
pub use familiar_tooltip::{
    familiar_tooltip, CropGeometry, FamiliarModelSummary, FamiliarTooltip, FamiliarTooltipInput,
    TextPlacement,
};
pub use frame::FrameTiming;
pub use frame_bake::{apply_flip, apply_rotation, BakedFrame};
pub use frame_layers::{
    avatar_z_priority, collect_frame_assembly, collect_frame_layers, decode_canvas_pixels,
    resolve_outlink, split_outlink, FrameAssembly, FrameLayer, ResolvedCanvas,
};
pub use gear::{
    can_custom_illust, can_enhance_bonus_stat, can_prism, combine_properties,
    combine_properties_object, combine_properties_v2, combine_properties_v2_object, gear_compare,
    gear_diff, gear_model_json, get_astra_index, get_prop_type_weight, is_accessory, is_armor,
    is_cash_weapon, is_cosmetic, is_dragon_gear, is_emblem, is_enhanceable, is_epic_prop_type,
    is_face, is_hair, is_mechanic_gear, is_taming_mob, is_v5_support_prop_type,
    load_astra_sub_weapons, load_destiny_weapons, parse_gear_id, special_can_potential, AlienStone,
    AlienStoneGrade, CombinePropertiesError, CombinedPropValue, Gear, GearDeps, GearGrade,
    GearLimitedLabel, GearState, PropValue, ASTRA_SUBWEAPON_TABLE, STAR_DATA,
};
pub use gear_level_info::{
    gear_level_json, level_fix_flag, parse_level_node, GearLevelInfo, GearLevelRange,
};
pub use gear_sealed_info::{parse_sealed_node, GearSealedInfo, UnknownSealedProp};
pub use gear_tooltip::{
    build_gear_tooltip, build_gear_tooltip_full, gear_body_lines, gear_max_star, gear_prop_line,
    gear_stat_lines, render_gear_tooltip, special_skill_ring, special_skill_ring_line,
    special_skill_ring_tags, tooltip_stat_line, GearTooltip, SpecialSkillRing,
};
pub use gear_tooltip::{
    gear_prop_diff_pair, gear_prop_diff_string, gear_prop_line_with_sign, gear_prop_pair,
    item_prop_string, item_top_attribute_lines,
};
pub use item::{item_base_type, item_model_json, parse_item_id, CoreSpecNode, Item, ItemBaseType};
pub use item_tooltip_canvas::{render_item_tooltip, ItemTooltipSpec};
pub use job_name::{get_fifth_job_name, get_job_name};
pub use loader::{
    draw_order, head_ids, item_id_to_slot, load_avatar_with_equipment,
    load_avatar_with_equipment_and_mix, load_body_action_frames, load_equipment_item,
    load_from_character_wz, load_from_character_wz_with_skin, load_item_action_frames,
    load_item_action_frames_mixed, mix_variant_id, render_game_label, render_tooltip_bitmap,
    slot_dir_name, AvatarPart, ChairInfo, ChairUserData, CustomChairInfo, CustomChairType,
    EffectFrames, GameLabel, ItemFrameStyle, LoadedAvatar, MixOptions,
};
pub use map_model::{map_model_json, parse_map_id, MapModel, MapTooltipText, MiniMapIcon};
pub use mix::mix_rgba8;
pub use mob::{mob_model_json, parse_mob_id, ElemResistance, Mob, MobElemAttr};
pub use mob_tooltip::{
    add_comma_separators as mob_add_comma_separators, elem_attr_string, elem_resist_string,
    mob_tooltip, MobLocationEntry, MobTooltip,
};
pub use morph::{morph_id, Morph};
pub use morph_tooltip::{morph_tooltip, MorphTooltip};
pub use npc::{npc_model_json, parse_npc_id, Npc, NpcIllustration};
pub use prism::{apply_prism_rgba8, PrismData};
pub use quest::{
    parse_quest_id, quest_from_info_node, quest_model_json, Check1Item, Quest, QuestItem,
    QuestReward, QuestSp,
};
pub use recipe::{recipe_model_json, Recipe, RecipeItemInfo, RecipePropType};
pub use recipe_tooltip::{
    item_name as recipe_item_name, recipe_object_id, recipe_tooltip_with,
    recipe_tooltip_with_linker, RecipeTooltip, RecipeTooltipLine,
};
pub use scene::{AvatarBatch, AvatarScene, AvatarVertex};
pub use set_item::{
    create_from_node as create_set_item_from_node, set_item_json, PotentialRef, SetItem,
    SetItemActiveSkill, SetItemBonusByTime, SetItemEffect, SetItemIDList, SetItemIDPart,
    SetItemOptionToMob, SetProp,
};
pub use set_item_tooltip::{
    build_set_item_tooltip, SetItemEffectSection, SetItemPartLine, SetItemTooltip,
};
pub use skill::{skill_model_json, HyperSkillType, Skill};
pub use skill_force::{
    force_con_source, force_icon_exists, force_overlay, force_overlay_outcome, ForceConSource,
    ForceOverlay, ForceOverlayKind, ForceOverlayOutcome, FORCE_ROOT, SKILL_ZERO_ROOT,
};
pub use stats::{compute_character_stats, CharacterStats, SetStatus, StatOptions};
pub use tooltip_renderers::{
    map_tooltip_lines, mob_tooltip_lines, render_familiar_tooltip, render_map_tooltip,
    render_mob_tooltip, render_morph_tooltip, render_recipe_tooltip, render_set_item_tooltip,
    render_skill_tooltip,
};
pub use wz_db::{get_cosmetic_gender, get_gear_type, get_gender, is_sub_weapon};

/// 29 predefined avatar equipment and component slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AvatarSlot {
    Body = 0,
    Head = 1,
    Face = 2,
    Hair = 3,
    Cap = 4,
    Coat = 5,
    Longcoat = 6,
    Pants = 7,
    Shoes = 8,
    Glove = 9,
    SubWeapon = 10,
    Cape = 11,
    Weapon = 12,
    Earrings = 13,
    FaceAccessory = 14,
    EyeAccessory = 15,
    Taming = 16,
    Saddle = 17,
    Chair = 18,
    Effect = 19,
    Pendant = 20,
    Belt = 21,
    ShoulderPad = 22,
    Pocket = 23,
    Emblem = 24,
    Ring1 = 25,
    Ring2 = 26,
    Ring3 = 27,
    Ring4 = 28,
}

impl AvatarSlot {
    pub const TOTAL_SLOTS: usize = 29;

    pub fn index(&self) -> usize {
        *self as usize
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::Body),
            1 => Some(Self::Head),
            2 => Some(Self::Face),
            3 => Some(Self::Hair),
            4 => Some(Self::Cap),
            5 => Some(Self::Coat),
            6 => Some(Self::Longcoat),
            7 => Some(Self::Pants),
            8 => Some(Self::Shoes),
            9 => Some(Self::Glove),
            10 => Some(Self::SubWeapon),
            11 => Some(Self::Cape),
            12 => Some(Self::Weapon),
            13 => Some(Self::Earrings),
            14 => Some(Self::FaceAccessory),
            15 => Some(Self::EyeAccessory),
            16 => Some(Self::Taming),
            17 => Some(Self::Saddle),
            18 => Some(Self::Chair),
            19 => Some(Self::Effect),
            20 => Some(Self::Pendant),
            21 => Some(Self::Belt),
            22 => Some(Self::ShoulderPad),
            23 => Some(Self::Pocket),
            24 => Some(Self::Emblem),
            25 => Some(Self::Ring1),
            26 => Some(Self::Ring2),
            27 => Some(Self::Ring3),
            28 => Some(Self::Ring4),
            _ => None,
        }
    }
}

/// 2D integer coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0, y: 0 };

    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn offset(&mut self, dx: i32, dy: i32) {
        self.x += dx;
        self.y += dy;
    }
}

impl From<wz_core::image::Vec2> for Point {
    #[inline]
    fn from(v: wz_core::image::Vec2) -> Self {
        Self { x: v.x, y: v.y }
    }
}

impl From<Point> for wz_core::image::Vec2 {
    #[inline]
    fn from(p: Point) -> Self {
        Self { x: p.x, y: p.y }
    }
}

/// Bone group classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoneGroup {
    #[default]
    Unknown = 0,
    Character,
    Taming,
}

/// A visual skin layer attached to a bone.
#[derive(Debug, Clone)]
pub struct SkinLayer {
    pub name: String,
    pub offset: Point,
    pub z: String,
    pub z_index: i32,
    pub origin: Point,
    pub width: u32,
    pub height: u32,
}

impl SkinLayer {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            offset: Point::ZERO,
            z: String::new(),
            z_index: -2,
            origin: Point::ZERO,
            width: 0,
            height: 0,
        }
    }
}

/// Hierarchical bone element for relative positioning.
#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    pub position: Point,
    pub children: Vec<Bone>,
    pub skins: Vec<SkinLayer>,
    pub group: BoneGroup,
}

impl Bone {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            position: Point::ZERO,
            children: Vec::new(),
            skins: Vec::new(),
            group: BoneGroup::Unknown,
        }
    }

    pub fn find_child(&self, name: &str) -> Option<&Bone> {
        for child in &self.children {
            if child.name == name {
                return Some(child);
            }
            if let Some(found) = child.find_child(name) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_child_mut(&mut self, name: &str) -> Option<&mut Bone> {
        for child in &mut self.children {
            if child.name == name {
                return Some(child);
            }
            if let Some(found) = child.find_child_mut(name) {
                return Some(found);
            }
        }
        None
    }

    /// Appends an anchor bone or joint bone to the tree based on MapleStory anchor logic.
    pub fn append_bone(&mut self, skin: SkinLayer, map_name: &str, map_origin: Point) {
        if let Some(existing) = self.find_child_mut(map_name) {
            // Joint bone under existing bone
            let joint_name = format!("@{}_{}", existing.name, skin.name);
            let mut joint_bone = Bone::new(joint_name);
            joint_bone.position = Point::new(-map_origin.x, -map_origin.y);
            let mut s = skin;
            s.offset = Point::ZERO;
            joint_bone.skins.push(s);
            existing.children.push(joint_bone);
        } else {
            // New root child bone
            let mut new_bone = Bone::new(map_name);
            new_bone.position = map_origin;
            let mut s = skin;
            s.offset = Point::new(-map_origin.x, -map_origin.y);
            new_bone.skins.push(s);
            self.children.push(new_bone);
        }
    }
}

/// Z-Map ordering table loaded from `Base/zmap.img`.
#[derive(Debug, Clone, Default)]
pub struct ZMap {
    order: Vec<String>,
}

impl ZMap {
    pub fn new(order: Vec<String>) -> Self {
        Self { order }
    }

    /// Looks up the z index for a given layer tag.
    pub fn index_of(&self, z: &str) -> Option<usize> {
        self.order.iter().position(|name| name == z)
    }

    /// zmap 항목 수.
    #[must_use]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// zmap 이 비었는지.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Computes the sort priority. Higher value draws on top (ascending order in 2D painter's algorithm).
    pub fn compute_priority(&self, z: &str, raw_z_index: i32) -> i32 {
        if !z.is_empty() {
            if let Some(idx) = self.index_of(z) {
                idx as i32
            } else if z.eq_ignore_ascii_case("default") {
                0
            } else {
                self.order.len() as i32
            }
        } else if raw_z_index >= 0 {
            // When z is empty, positive raw_z_index draws in front of default zmap entries
            self.order.len() as i32 + raw_z_index
        } else {
            // Negative raw_z_index draws behind zmap entries
            raw_z_index
        }
    }
}

/// A flattened rendering layer ready for sorting and quad generation.
#[derive(Debug, Clone)]
pub struct RenderLayer {
    pub name: String,
    pub position: Point,
    pub z_index: i32,
    pub origin: Point,
    pub width: u32,
    pub height: u32,
}

impl RenderLayer {
    /// Convert layer bounds to an `AvatarQuad` for CPU layout.
    pub fn to_quad(&self, z_order: f32) -> AvatarQuad {
        AvatarQuad {
            x: self.position.x as f32,
            y: self.position.y as f32,
            width: self.width as f32,
            height: self.height as f32,
            z_order,
        }
    }

    /// Generate 4 quad vertices (TL, TR, BR, BL) for GPU rendering.
    pub fn to_quad_vertices(
        &self,
        z_order: f32,
        uv_rect: [f32; 4],
        color: [f32; 4],
    ) -> [AvatarVertex; 4] {
        let x0 = self.position.x as f32;
        let y0 = self.position.y as f32;
        let x1 = x0 + self.width as f32;
        let y1 = y0 + self.height as f32;
        let [u0, v0, u1, v1] = uv_rect;

        [
            AvatarVertex {
                position: [x0, y0, z_order],
                uv: [u0, v0],
                color,
            },
            AvatarVertex {
                position: [x1, y0, z_order],
                uv: [u1, v0],
                color,
            },
            AvatarVertex {
                position: [x1, y1, z_order],
                uv: [u1, v1],
                color,
            },
            AvatarVertex {
                position: [x0, y1, z_order],
                uv: [u0, v1],
                color,
            },
        ]
    }
}

/// 2D Quad vertex coordinates and texture mapping for GPU rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AvatarQuad {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub z_order: f32,
}

/// Avatar Canvas manager.
pub struct AvatarCanvas {
    pub zmap: Arc<ZMap>,
    pub slots: [Option<String>; AvatarSlot::TOTAL_SLOTS],
}

impl AvatarCanvas {
    pub fn new(zmap: Arc<ZMap>) -> Self {
        Self {
            zmap,
            slots: Default::default(),
        }
    }

    pub fn set_slot(&mut self, slot: AvatarSlot, item_desc: Option<String>) {
        self.slots[slot.index()] = item_desc;
    }

    /// Flattens the bone hierarchy into a list of positioned `RenderLayer`s.
    ///
    /// Layers are sorted in ascending order (background to foreground) according to
    /// the 2D painter's algorithm for alpha blending.
    pub fn generate_layers(&self, root_bone: &Bone) -> Vec<RenderLayer> {
        let mut layers = Vec::new();
        Self::collect_layers_recursive(root_bone, Point::ZERO, &self.zmap, &mut layers);

        // Sort ascending by z_index for 2D painter's algorithm (background drawn first)
        layers.sort_by_key(|a| a.z_index);
        layers
    }

    fn collect_layers_recursive(
        bone: &Bone,
        accum_pos: Point,
        zmap: &ZMap,
        out: &mut Vec<RenderLayer>,
    ) {
        let cur_pos = Point::new(accum_pos.x + bone.position.x, accum_pos.y + bone.position.y);

        for skin in &bone.skins {
            let pos = Point::new(
                cur_pos.x + skin.offset.x - skin.origin.x,
                cur_pos.y + skin.offset.y - skin.origin.y,
            );
            let prio = zmap.compute_priority(&skin.z, skin.z_index);

            out.push(RenderLayer {
                name: skin.name.clone(),
                position: pos,
                z_index: prio,
                origin: skin.origin,
                width: skin.width,
                height: skin.height,
            });
        }

        for child in &bone.children {
            Self::collect_layers_recursive(child, cur_pos, zmap, out);
        }
    }

    /// Converts sorted layers into rendering quads.
    pub fn build_quads(&self, layers: &[RenderLayer]) -> Vec<AvatarQuad> {
        layers
            .iter()
            .enumerate()
            .map(|(idx, layer)| layer.to_quad(idx as f32 * 0.001))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_avatar_slots() {
        assert_eq!(AvatarSlot::Body.index(), 0);
        assert_eq!(AvatarSlot::Ring4.index(), 28);
        assert_eq!(AvatarSlot::from_index(0), Some(AvatarSlot::Body));
        assert_eq!(AvatarSlot::from_index(28), Some(AvatarSlot::Ring4));
        assert_eq!(AvatarSlot::from_index(29), None);
    }

    #[test]
    fn test_bone_and_zmap_sorting() {
        let zmap_order = vec![
            "backHair".into(),
            "body".into(),
            "arm".into(),
            "head".into(),
            "hair".into(),
        ];
        let zmap = Arc::new(ZMap::new(zmap_order));

        let mut root = Bone::new("@root");

        // Body skin
        let mut body_skin = SkinLayer::new("body");
        body_skin.z = "body".into();
        body_skin.width = 30;
        body_skin.height = 30;
        root.append_bone(body_skin, "navel", Point::new(10, 20));

        // Head skin linked to navel
        let mut head_skin = SkinLayer::new("head");
        head_skin.z = "head".into();
        head_skin.width = 40;
        head_skin.height = 40;
        root.append_bone(head_skin, "navel", Point::new(0, 10));

        let canvas = AvatarCanvas::new(zmap);
        let layers = canvas.generate_layers(&root);

        assert_eq!(layers.len(), 2);
        // In 2D painter's algorithm (ascending order): Body (z="body", idx=1) is drawn
        // before Head (z="head", idx=3) so Head is drawn over Body.
        assert_eq!(layers[0].name, "body");
        assert_eq!(layers[1].name, "head");

        let quads = canvas.build_quads(&layers);
        assert_eq!(quads.len(), 2);
        assert_eq!(quads[0].width, 30.0);
        assert_eq!(quads[1].width, 40.0);

        let verts = layers[0].to_quad_vertices(0.0, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
        assert_eq!(verts.len(), 4);
        assert_eq!(verts[0].position[2], 0.0);
    }

    #[test]
    fn test_compute_priority_raw_z_index() {
        let zmap = ZMap::new(vec!["body".into(), "head".into()]);
        // zmap order len = 2.
        // With z tag
        assert_eq!(zmap.compute_priority("body", 0), 0);
        assert_eq!(zmap.compute_priority("head", 0), 1);
        assert_eq!(zmap.compute_priority("default", 0), 0);
        assert_eq!(zmap.compute_priority("unknown", 0), 2);

        // When z tag is empty:
        // Positive raw_z_index should draw in front (order.len() + raw_z_index)
        assert_eq!(zmap.compute_priority("", 0), 2);
        assert_eq!(zmap.compute_priority("", 5), 7);
        // Negative raw_z_index should draw in background (lower than 0)
        assert_eq!(zmap.compute_priority("", -1), -1);
        assert_eq!(zmap.compute_priority("", -5), -5);

        // Order consistency: -5 < -1 < body(0) < head(1) < raw(0) < raw(5)
        assert!(zmap.compute_priority("", -5) < zmap.compute_priority("", -1));
        assert!(zmap.compute_priority("", -1) < zmap.compute_priority("body", 0));
        assert!(zmap.compute_priority("body", 0) < zmap.compute_priority("head", 0));
        assert!(zmap.compute_priority("head", 0) < zmap.compute_priority("", 0));
        assert!(zmap.compute_priority("", 0) < zmap.compute_priority("", 5));
    }

    #[test]
    fn test_prism_hsv_shift_and_16bit_quantization() {
        // 16비트 스프라이트(17의 배수): 순수 빨강(255, 0, 0, 255) -> Hue +120도 회전 -> 순수 초록(0, 255, 0, 255)
        let mut rgba = vec![
            255, 0, 0, 255, // 빨강 (변환 대상)
            0, 0, 0, 255, // 순수 검정 (convert_pure_black=false 이므로 보존)
            255, 255, 255, 255, // 순수 흰색 (보존)
        ];
        let prism = PrismData::new(0, 120, 100, 100);
        assert!(prism.is_valid());
        apply_prism_rgba8(&mut rgba, &prism, false);
        assert_eq!(&rgba[0..4], &[0, 255, 0, 255]);
        assert_eq!(&rgba[4..8], &[0, 0, 0, 255]);
        assert_eq!(&rgba[8..12], &[255, 255, 255, 255]);

        // 색상 계열 필터: type=5 (파란색 계열 210..=270) 일 때 빨강(hue=0)은 변환되지 않아야 함
        let mut red_px = vec![255, 0, 0, 255];
        let blue_only_prism = PrismData::new(5, 120, 100, 100);
        apply_prism_rgba8(&mut red_px, &blue_only_prism, false);
        assert_eq!(red_px, vec![255, 0, 0, 255]);
    }

    #[test]
    fn test_frame_timing_delay_and_alpha_interpolation() {
        // delay=0 -> 120ms 기본값, 음수 delay -> 양수 abs 정규화
        let f_zero = FrameTiming::from_raw(Some(0), None, None);
        assert_eq!(f_zero.delay_ms, 120);
        assert_eq!(f_zero.alpha_at(60), 255);

        let f_neg = FrameTiming::from_raw(Some(-200), Some(0), Some(200));
        assert_eq!(f_neg.delay_ms, 200);
        assert_eq!(f_neg.alpha_at(0), 0);
        assert_eq!(f_neg.alpha_at(100), 100);
        assert_eq!(f_neg.alpha_at(200), 200);
    }
}
