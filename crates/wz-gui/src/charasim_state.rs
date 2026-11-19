//! Headless state management for the CharaSim avatar simulator and tooltip viewer.
//!
//! Fully decoupled from egui for comprehensive unit and integration testing.

use std::collections::HashMap;

use wz_charasim::{
    derive_color_variant_id, AssembledFrame, AvatarAssembler, AvatarCompositor, AvatarFrameData,
    AvatarPart, AvatarPartKind, CharacterAction, CharacterModel, CompositedImage,
    EarType, Expression, GearTooltipBuilder, MixDyeConfig, TooltipData,
    TooltipRenderedImage, TooltipVisualRenderer, WeaponActionMapper, WeaponType, WzCatalog,
    ZMapRegistry,
};
use wz_core::tree::Tree;
use wz_model::equip::{Equip, EquipCategory, EquipStats};
use wz_model::string_table::StringTable;

/// Preset avatar configurations for instant preview and headless verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvatarPreset {
    ClassicHero,
    Archmage,
    NightLord,
    Bowmaster,
}

impl AvatarPreset {
    pub fn all() -> &'static [AvatarPreset] {
        &[
            AvatarPreset::ClassicHero,
            AvatarPreset::Archmage,
            AvatarPreset::NightLord,
            AvatarPreset::Bowmaster,
        ]
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            AvatarPreset::ClassicHero => "⚔️ Classic Hero (Warrior)",
            AvatarPreset::Archmage => "🔮 Archmage (Magician)",
            AvatarPreset::NightLord => "🗡️ Night Lord (Thief)",
            AvatarPreset::Bowmaster => "🏹 Bowmaster (Archer)",
        }
    }
}

/// Headless state container for the CharaSim tab.
pub struct CharasimState {
    /// Active character model definition.
    pub model: CharacterModel,
    /// Active mix dye configuration, if enabled.
    pub mix_dye_enabled: bool,
    pub mix_base_color: String,
    pub mix_target_color: String,
    pub mix_ratio: u32,
    /// Z-Map layering registry.
    pub zmap: ZMapRegistry,
    /// Cached assembled frame and composited RGBA pixel buffer.
    pub assembled_frame: Option<AssembledFrame>,
    pub composited_image: Option<CompositedImage>,
    /// Animation playback state.
    pub is_playing: bool,
    pub animation_speed: f32,
    pub frame_timer: f32,
    /// Active tooltip data for the inspected equipment or item.
    pub selected_tooltip: Option<TooltipData>,
    pub active_preset: AvatarPreset,
    /// Zoom level in the avatar viewport (1.0 ..= 4.0).
    pub zoom: f32,
    /// Whether to display origin/navel alignment guides.
    pub show_guides: bool,
    /// WZ data catalog index for Character and Item assets.
    pub catalog: WzCatalog,
    /// Active catalog search filter query.
    pub search_query: String,
    /// Optional avatar category filter in search pane.
    pub search_kind_filter: Option<AvatarPartKind>,
    /// Currently classified weapon type.
    pub current_weapon_type: WeaponType,
    /// List of compatible actions for current weapon.
    pub available_actions: Vec<CharacterAction>,
    /// High-definition 9-slice in-game visual rendered tooltip bitmap.
    pub rendered_tooltip_image: Option<TooltipRenderedImage>,
}

impl std::fmt::Debug for CharasimState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CharasimState")
            .field("action", &self.model.action)
            .field("frame", &self.model.frame)
            .field("expression", &self.model.expression)
            .field("mix_dye_enabled", &self.mix_dye_enabled)
            .field("equips_count", &self.model.equips.len())
            .field("is_playing", &self.is_playing)
            .field("active_preset", &self.active_preset)
            .finish()
    }
}

impl Default for CharasimState {
    fn default() -> Self {
        let mut state = Self {
            model: CharacterModel::new(),
            mix_dye_enabled: false,
            mix_base_color: "black".to_string(),
            mix_target_color: "brown".to_string(),
            mix_ratio: 50,
            zmap: ZMapRegistry::with_defaults(),
            assembled_frame: None,
            composited_image: None,
            is_playing: false,
            animation_speed: 1.0,
            frame_timer: 0.0,
            selected_tooltip: None,
            active_preset: AvatarPreset::ClassicHero,
            zoom: 2.0,
            show_guides: false,
            catalog: WzCatalog::new(),
            search_query: String::new(),
            search_kind_filter: None,
            current_weapon_type: WeaponType::OneHandedSword,
            available_actions: WeaponActionMapper::available_actions(WeaponType::OneHandedSword),
            rendered_tooltip_image: None,
        };
        state.load_preset(AvatarPreset::ClassicHero);
        state
    }
}

impl CharasimState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Load one of the canonical built-in character presets with demo parts.
    pub fn load_preset(&mut self, preset: AvatarPreset) {
        self.active_preset = preset;
        self.model.equips.clear();

        match preset {
            AvatarPreset::ClassicHero => {
                self.model.skin_id = 2000;
                self.model.head_id = 12000;
                self.model.hair_id = 30000;
                self.model.face_id = 20000;

                self.model.equips.push(create_sample_part(
                    2000,
                    AvatarPartKind::Body,
                    "body",
                    (10, 15),
                    24,
                    32,
                    [255, 218, 185, 255],
                    Some((10, 15)),
                    Some((10, 4)),
                ));
                self.model.equips.push(create_sample_part(
                    12000,
                    AvatarPartKind::Head,
                    "head",
                    (12, 16),
                    24,
                    24,
                    [255, 218, 185, 255],
                    None,
                    Some((12, 16)),
                ));
                self.model.equips.push(create_sample_part(
                    30000,
                    AvatarPartKind::Hair,
                    "hairOverHead",
                    (13, 22),
                    26,
                    20,
                    [60, 40, 20, 255],
                    None,
                    None,
                ));
                self.model.equips.push(create_sample_part(
                    1050001,
                    AvatarPartKind::Longcoat,
                    "mail",
                    (11, 14),
                    22,
                    20,
                    [180, 50, 50, 255],
                    Some((11, 14)),
                    None,
                ));
                self.model.equips.push(create_sample_part(
                    1302000,
                    AvatarPartKind::Weapon,
                    "weapon",
                    (4, 25),
                    12,
                    32,
                    [190, 190, 200, 255],
                    None,
                    None,
                ));

                self.selected_tooltip = Some(
                    GearTooltipBuilder::new(create_sample_equip(
                        1302000,
                        EquipCategory::Weapon,
                        "Gladius",
                        30,
                        45,
                        0,
                        "A well-balanced double-edged steel sword.",
                    ))
                    .build(),
                );
            }
            AvatarPreset::Archmage => {
                self.model.skin_id = 2001;
                self.model.head_id = 12001;
                self.model.hair_id = 30020;
                self.model.face_id = 20001;

                self.model.equips.push(create_sample_part(
                    2001,
                    AvatarPartKind::Body,
                    "body",
                    (10, 15),
                    24,
                    32,
                    [255, 228, 205, 255],
                    Some((10, 15)),
                    Some((10, 4)),
                ));
                self.model.equips.push(create_sample_part(
                    12001,
                    AvatarPartKind::Head,
                    "head",
                    (12, 16),
                    24,
                    24,
                    [255, 228, 205, 255],
                    None,
                    Some((12, 16)),
                ));
                self.model.equips.push(create_sample_part(
                    30020,
                    AvatarPartKind::Hair,
                    "hairOverHead",
                    (13, 24),
                    28,
                    24,
                    [80, 60, 140, 255],
                    None,
                    None,
                ));
                self.model.equips.push(create_sample_part(
                    1050015,
                    AvatarPartKind::Longcoat,
                    "mail",
                    (11, 14),
                    22,
                    22,
                    [40, 70, 140, 255],
                    Some((11, 14)),
                    None,
                ));
                self.model.equips.push(create_sample_part(
                    1382000,
                    AvatarPartKind::Weapon,
                    "weapon",
                    (6, 28),
                    14,
                    36,
                    [200, 170, 80, 255],
                    None,
                    None,
                ));

                self.selected_tooltip = Some(
                    GearTooltipBuilder::new(create_sample_equip(
                        1382000,
                        EquipCategory::Weapon,
                        "Wizard Staff",
                        48,
                        40,
                        68,
                        "An ornate staff infused with concentrated mana.",
                    ))
                    .build(),
                );
            }
            AvatarPreset::NightLord => {
                self.model.skin_id = 2002;
                self.model.head_id = 12002;
                self.model.hair_id = 30030;
                self.model.face_id = 20002;

                self.model.equips.push(create_sample_part(
                    2002,
                    AvatarPartKind::Body,
                    "body",
                    (10, 15),
                    24,
                    32,
                    [245, 210, 175, 255],
                    Some((10, 15)),
                    Some((10, 4)),
                ));
                self.model.equips.push(create_sample_part(
                    12002,
                    AvatarPartKind::Head,
                    "head",
                    (12, 16),
                    24,
                    24,
                    [245, 210, 175, 255],
                    None,
                    Some((12, 16)),
                ));
                self.model.equips.push(create_sample_part(
                    30030,
                    AvatarPartKind::Hair,
                    "hairOverHead",
                    (14, 22),
                    26,
                    22,
                    [35, 35, 40, 255],
                    None,
                    None,
                ));
                self.model.equips.push(create_sample_part(
                    1050030,
                    AvatarPartKind::Longcoat,
                    "mail",
                    (11, 14),
                    22,
                    20,
                    [30, 30, 35, 255],
                    Some((11, 14)),
                    None,
                ));
                self.model.equips.push(create_sample_part(
                    1472000,
                    AvatarPartKind::Weapon,
                    "weapon",
                    (8, 12),
                    18,
                    18,
                    [160, 40, 40, 255],
                    None,
                    None,
                ));

                self.selected_tooltip = Some(
                    GearTooltipBuilder::new(create_sample_equip(
                        1472000,
                        EquipCategory::Weapon,
                        "Garnier",
                        15,
                        12,
                        0,
                        "Lightweight throwing claw made for quick strikes.",
                    ))
                    .build(),
                );
            }
            AvatarPreset::Bowmaster => {
                self.model.skin_id = 2000;
                self.model.head_id = 12000;
                self.model.hair_id = 30040;
                self.model.face_id = 20003;

                self.model.equips.push(create_sample_part(
                    2000,
                    AvatarPartKind::Body,
                    "body",
                    (10, 15),
                    24,
                    32,
                    [255, 218, 185, 255],
                    Some((10, 15)),
                    Some((10, 4)),
                ));
                self.model.equips.push(create_sample_part(
                    12000,
                    AvatarPartKind::Head,
                    "head",
                    (12, 16),
                    24,
                    24,
                    [255, 218, 185, 255],
                    None,
                    Some((12, 16)),
                ));
                self.model.equips.push(create_sample_part(
                    30040,
                    AvatarPartKind::Hair,
                    "hairOverHead",
                    (13, 22),
                    26,
                    22,
                    [170, 130, 50, 255],
                    None,
                    None,
                ));
                self.model.equips.push(create_sample_part(
                    1050040,
                    AvatarPartKind::Longcoat,
                    "mail",
                    (11, 14),
                    22,
                    20,
                    [45, 95, 45, 255],
                    Some((11, 14)),
                    None,
                ));
                self.model.equips.push(create_sample_part(
                    1452000,
                    AvatarPartKind::Weapon,
                    "weapon",
                    (6, 22),
                    14,
                    30,
                    [120, 70, 30, 255],
                    None,
                    None,
                ));

                self.selected_tooltip = Some(
                    GearTooltipBuilder::new(create_sample_equip(
                        1452000,
                        EquipCategory::Weapon,
                        "Hunter Bow",
                        25,
                        35,
                        0,
                        "A well-crafted composite bow favored by wilderness hunters.",
                    ))
                    .build(),
                );
            }
        }

        self.update_weapon_and_actions();
        self.rebuild_tooltip_rendered_image();
        self.rebuild_frame();
    }

    /// Rebuilds the assembled frame using `AvatarAssembler` and rasterizes it with `AvatarCompositor`.
    pub fn rebuild_frame(&mut self) {
        if self.mix_dye_enabled {
            let target_color_idx = color_to_index(&self.mix_target_color);
            let target_hair_id = derive_color_variant_id(self.model.hair_id, target_color_idx);
            let ratio_f32 = (self.mix_ratio as f32) / 100.0;
            self.model.hair_mix = Some(MixDyeConfig::new(
                self.model.hair_id,
                target_hair_id,
                ratio_f32,
            ));
        } else {
            self.model.hair_mix = None;
        }

        let assembler = AvatarAssembler::new(&self.zmap);
        let parts_ref: Vec<&AvatarPart> = self.model.equips.iter().collect();
        let action_str = self.model.action.as_str();

        let frame = assembler.assemble(&self.model, &parts_ref, action_str, self.model.frame);
        let composited = AvatarCompositor::composite(&frame);

        self.composited_image = Some(composited);
        self.assembled_frame = Some(frame);
    }

    /// Advance animation playback by `delta_sec`.
    pub fn step_animation(&mut self, delta_sec: f32) {
        if !self.is_playing {
            return;
        }

        self.frame_timer += delta_sec * self.animation_speed;
        let frame_duration = 0.25; // 250ms per frame default
        if self.frame_timer >= frame_duration {
            self.frame_timer = 0.0;
            self.model.frame = (self.model.frame + 1) % 4; // 0..=3 frames loop
            self.rebuild_frame();
        }
    }

    /// Switch action and rebuild frame.
    pub fn set_action(&mut self, action: CharacterAction) {
        self.model.action = action;
        self.model.frame = 0;
        self.update_weapon_and_actions();
        self.rebuild_tooltip_rendered_image();
        self.rebuild_frame();
    }

    /// Switch expression and rebuild frame.
    pub fn set_expression(&mut self, expr: Expression) {
        self.model.expression = expr;
        self.update_weapon_and_actions();
        self.rebuild_tooltip_rendered_image();
        self.rebuild_frame();
    }

    /// Switch ear type and rebuild frame.
    pub fn set_ear_type(&mut self, ear: EarType) {
        self.model.ear_type = ear;
        self.update_weapon_and_actions();
        self.rebuild_tooltip_rendered_image();
        self.rebuild_frame();
    }

    /// Update mix dye parameters and rebuild frame.
    pub fn update_mix_dye(&mut self, enabled: bool, base: &str, target: &str, ratio: u32) {
        self.mix_dye_enabled = enabled;
        self.mix_base_color = base.to_string();
        self.mix_target_color = target.to_string();
        self.mix_ratio = ratio.clamp(1, 99);
        self.update_weapon_and_actions();
        self.rebuild_tooltip_rendered_image();
        self.rebuild_frame();
    }

    /// Selects a part to inspect its tooltip.
    pub fn inspect_part_tooltip(&mut self, part_id: u32) {
        if let Some(part) = self.model.equips.iter().find(|p| p.id == part_id) {
            let cat = EquipCategory::from_id(part.id);
            self.selected_tooltip = Some(
                GearTooltipBuilder::new(create_sample_equip(
                    part.id,
                    cat,
                    &format!("Equipped Part ({})", part.id),
                    30,
                    20,
                    0,
                    "An avatar equipment item currently fitted on the character.",
                ))
                .build(),
            );
            self.rebuild_tooltip_rendered_image();
        }
    }
    /// Re-render the in-game 9-slice graphical visual tooltip image.
    pub fn rebuild_tooltip_rendered_image(&mut self) {
        if let Some(ref tooltip) = self.selected_tooltip {
            let renderer = TooltipVisualRenderer::new();
            self.rendered_tooltip_image = renderer.render(tooltip).ok();
        } else {
            self.rendered_tooltip_image = None;
        }
    }

    /// Update classified weapon type and filter available actions.
    pub fn update_weapon_and_actions(&mut self) {
        let weapon_part = self
            .model
            .equips
            .iter()
            .find(|p| p.kind == AvatarPartKind::Weapon);

        let weapon_type = match weapon_part {
            Some(w) => WeaponType::from_id(w.id),
            None => WeaponType::BareHand,
        };

        self.current_weapon_type = weapon_type;
        self.available_actions = WeaponActionMapper::available_actions(weapon_type);

        // If active action is not supported by weapon, auto-switch to default stand action
        if !self.available_actions.contains(&self.model.action) {
            self.model.action = WeaponActionMapper::default_stand_action(weapon_type);
        }
    }

    /// Equip an avatar part directly from the indexed catalog.
    pub fn equip_from_catalog(&mut self, tree: &Tree, id: u32) -> Result<(), String> {
        let part = self
            .catalog
            .load_part(tree, id)
            .map_err(|e| format!("Failed to load part from catalog: {}", e))?;

        // Replace any existing equipped part of the same category
        self.model.equips.retain(|p| p.kind != part.kind);
        self.model.equips.push(part);

        if AvatarPartKind::from_id(id) == AvatarPartKind::Weapon {
            self.update_weapon_and_actions();
        }

        self.inspect_part_tooltip(id);
        self.rebuild_frame();
        Ok(())
    }

    /// Dynamically bind zmap layering priorities from an active WZ tree.
    pub fn bind_zmap_from_tree(&mut self, tree: &Tree) -> bool {
        let bound = self.zmap.bind_from_tree(tree);
        if bound {
            self.rebuild_frame();
        }
        bound
    }

    /// Inspect tooltip using live WZ tree data and string table if indexed.
    pub fn inspect_part_tooltip_with_catalog(
        &mut self,
        tree: &Tree,
        id: u32,
        string_table: Option<&StringTable>,
    ) {
        if let Ok(tooltip) = self.catalog.load_gear_tooltip(tree, id, string_table) {
            self.selected_tooltip = Some(tooltip);
            self.rebuild_tooltip_rendered_image();
        } else {
            self.inspect_part_tooltip(id);
        }
    }

    /// Copy rendered in-game 9-slice tooltip image to OS system clipboard.
    pub fn copy_rendered_tooltip_image(&self) -> Result<(), String> {
        if let Some(ref img) = self.rendered_tooltip_image {
            img.copy_to_clipboard()
                .map_err(|e| format!("Clipboard error: {}", e))
        } else {
            Err("No rendered tooltip image available to copy".to_string())
        }
    }

    /// Copy active composited avatar sprite to OS system clipboard.
    pub fn copy_avatar_image(&self) -> Result<(), String> {
        if let Some(ref img) = self.composited_image {
            img.copy_to_clipboard()
                .map_err(|e| format!("Clipboard error: {}", e))
        } else {
            Err("No composited avatar image available to copy".to_string())
        }
    }

}

/// Helper function to convert color name to standard color variant index (0..7).
fn color_to_index(color: &str) -> u32 {
    match color.to_lowercase().as_str() {
        "black" => 0,
        "red" => 1,
        "orange" => 2,
        "yellow" => 3,
        "green" => 4,
        "blue" => 5,
        "purple" => 6,
        "brown" => 7,
        _ => 0,
    }
}

/// Helper function to create a synthetic colored pixel bitmap for sample avatar parts.
#[allow(clippy::too_many_arguments)]
fn create_sample_part(
    id: u32,
    kind: AvatarPartKind,
    z_layer: &str,
    origin: (i32, i32),
    width: u32,
    height: u32,
    base_rgba: [u8; 4],
    navel: Option<(i32, i32)>,
    neck: Option<(i32, i32)>,
) -> AvatarPart {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) * 4) as usize;
            let shade = if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
                0.8
            } else {
                1.0
            };
            rgba[idx] = (base_rgba[0] as f32 * shade) as u8;
            rgba[idx + 1] = (base_rgba[1] as f32 * shade) as u8;
            rgba[idx + 2] = (base_rgba[2] as f32 * shade) as u8;
            rgba[idx + 3] = base_rgba[3];
        }
    }

    let mut part = AvatarPart::new(id, kind);
    let mut frame_data = AvatarFrameData {
        layer: z_layer.to_string(),
        origin,
        map_points: HashMap::new(),
        delay: 250,
        width,
        height,
        rgba_data: Some(rgba),
        canvas_node: None,
    };
    if let Some(n) = navel {
        frame_data.map_points.insert("navel".to_string(), n);
    }
    if let Some(nk) = neck {
        frame_data.map_points.insert("neck".to_string(), nk);
    }

    // Insert for canonical actions
    for action in &[
        "stand1", "stand2", "walk1", "walk2", "alert", "jump", "swingO1", "stabO1",
    ] {
        part.actions
            .insert(action.to_string(), vec![frame_data.clone()]);
    }

    part
}

/// Helper function to create a synthetic Equip domain model for tooltip generation.
fn create_sample_equip(
    id: u32,
    category: EquipCategory,
    name: &str,
    level: u16,
    pad: i32,
    mad: i32,
    desc: &str,
) -> Equip {
    Equip {
        id,
        category,
        name: Some(name.to_string()),
        desc: Some(desc.to_string()),
        stats: EquipStats {
            inc_pad: pad,
            inc_mad: mad,
            req_level: level,
            req_job: 0,
            req_str: 0,
            req_dex: 0,
            req_int: 0,
            req_luk: 0,
            req_pop: 0,
            inc_str: 5,
            inc_dex: 5,
            inc_int: 5,
            inc_luk: 5,
            tuc: 7,
            attack_speed: Some(6),
            ..Default::default()
        },
        is_cash: false,
        is_boss_reward: false,
        is_superior: false,
        is_trade_block: false,
        icon: None,
        icon_raw: None,
    }
}
