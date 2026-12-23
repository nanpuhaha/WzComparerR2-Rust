//! `wz-db` — 노드 arena, UOL/링크 해석, 질의 엔진, 문자열 링커.
//!
//! # 이 crate 가 하는 일
//!
//! `wz-core` 가 "바이트 → 노드 트리" 라면, 여기는 "노드 트리 → **참조가
//! 풀린** 트리" 다. 세 가지를 맡는다.
//!
//! 1. **arena** — 노드를 평탄 저장해 부모 이동을 O(1) 로 만들고, `NodeId`
//!    핸들로 메모리를 다룬다 (ADR-2).
//! 2. **해석** — UOL(`"../Other.img/icon"`) 체인을 푼다. 원본의 해석기 두 벌
//!    (`Db2Host.GetNode` / `DB2NodeExtension.GetNode`) 을 이 한 곳으로 모은다.
//! 3. **질의 및 문자열 링커** — 문자열/숫자/벡터 매처 (`WzQueryControl.cs:761-1229`) 및
//!    아이템/장비/스킬/맵 ID별 툴팁 문자열 링커 (`StringLinker.cs`).
//!
//! # 원본에서 고치는 것
//!
//! - **UOL 무한 루프** — `Wz_Node.ResolveUol` (`Wz_Node.cs:549-558`) 에는 방문
//!   집합이 없다. 순환 링크 하나면 멈추지 않는다. [`resolve::resolve_uol`] 은
//!   방문 집합을 갖고 순환을 오류로 낸다.
//! - **해석기 2벌** — 재귀형과 반복형이 서로 다른 규칙으로 경로를 푼다.
//!   한 벌로 통합한다.

pub mod achievement;
pub mod animation;
pub mod arena;
pub mod behavior;
pub mod calc;
pub mod cash_package_tooltip;
pub mod chara_prop;
pub mod chara_tooltip;
pub mod command_parser;
pub mod commodity;
pub mod common_controls;
pub mod controls_input;
pub mod coroutine;
pub mod cosmetic_eulo;
pub mod damage_skin;
pub mod db2;
pub mod db2_bin;
pub mod db2_characters;
pub mod db2_damage_skins;
pub mod db2_familiar;
pub mod db2_item_tabs;
pub mod db2_items;
pub mod db2_maps;
pub mod db2_mobs;
pub mod db2_morphs;
pub mod db2_music;
pub mod db2_npcs;
pub mod db2_reactors;
pub mod db2_skills;
pub mod db2_taming_mobs;
pub mod dotnet_metadata;
pub mod dotnet_random;
pub mod dotnet_text;
pub mod draw_math;
pub mod format_parser;
pub mod fps_counter;
pub mod gear_prop;
pub mod gear_stats;
pub mod gear_type_names;
pub mod help_tooltip;
pub mod item_prop;
pub mod item_tooltip;
pub mod item_tooltip_extra;
pub mod item_tooltip_layout;
pub mod item_type;
pub mod linker;
pub mod main_window;
pub mod map;
pub mod map_background;
pub mod map_camera;
pub mod map_event;
pub mod map_math;
pub mod map_scene;
pub mod map_ui;
pub mod minimap_icons;
pub mod model_bound;
pub mod node;
pub mod npc_quote;
pub mod particle;
pub mod particle_sim;
pub mod patch_visibility;
pub mod pixel_ops;
pub mod plugin_events;
pub mod plugin_find;
pub mod plugin_ribbon;
pub mod potential;
pub mod query;
pub mod render_animate;
pub mod resolve;
pub mod scene_node;
pub mod skill_summary;
pub mod skill_tooltip;
pub mod sprite_compose;
pub mod summon_preset;
pub mod text_layout;
pub mod tree_nav;
pub mod updater;
pub mod world_archive;

#[cfg(test)]
mod tests;

pub use achievement::{Achievement, AchievementReward};
pub use animation::{
    arena_from_nodes, find_in_image, find_path_descending, frame_animator, frame_hitbox, ArenaFind,
    FindNodeFunction, Frame as AnimationFrame, FrameAnimationData, FrameAnimationOptions,
    FrameAnimatorState, FrameRect, MultiFrameAnimationData,
};
pub use arena::Arena;
pub use calc::{
    evaluate_expression, evaluate_expression_decimal, evaluate_expression_text, CalcError,
};
pub use cash_package_tooltip::{
    description as cash_package_description, plain_text as plain_markup_text, render_cash_package,
    top_banners as cash_package_top_banners, CashPackageTooltipError, CashPackageTooltipItem,
    CashPackageTooltipStyle, CashPackageTooltipText, CashPackageTooltipTotal, CommodityCatalog,
    ItemNameSource, ItemNames,
};
pub use chara_prop::CharaProp;
pub use chara_tooltip::{npc_lines, npc_locations, reactor_from_node, NpcTooltip, ReactorTooltip};
pub use command_parser::{
    is_command_line, split_command_line, ArgSpec, ArgType, CommandParser, ANI_SPECS, SKILL_SPECS,
    SUMMON_SPECS,
};
pub use commodity::{
    cash_packages_from_images, commodities_from_image, exclusive_equips_from_image, CashPackage,
    Commodity, CommodityPriceInfo, ExclusiveEquip,
};
pub use common_controls::{
    add_item_times, clamp_scale, create_timeline, get_process_from_timeline, gif_timeline,
    max_length, playing_indices, should_reset, update_time_offset, KeyFrame,
};
pub use controls_input::{
    drag_position, hit_items, item_rect, outside_drag_box, rect_contains, round_half_even,
    wheel_scale, HitItem,
};
pub use coroutine::{
    post, wait_frames, wait_until, CoroutineScheduler, Frame, JobId, Post, Step, WaitFrames,
    WaitUntil,
};
pub use cosmetic_eulo::{
    cosmetic_eulo_text, get_cosmetic_gender, get_gear_type, get_gender, is_sub_weapon,
    replace_cosmetic_eulo,
};
pub use damage_skin::{DamageSkin, DamageSkinSection};
pub use db2::{image_rows as db2_image_rows, Db2Row};
pub use db2_bin::{BinCell, BinError, Db2BinGrid};
pub use db2_characters::{
    character_grid_rows as db2_character_grid_rows,
    character_grid_rows_for as db2_character_grid_rows_for, Db2CharacterRow,
};
pub use db2_damage_skins::{damage_skin_rows as db2_damage_skin_rows, Db2DamageSkinRow};
pub use db2_familiar::{familiar_rows, FamiliarLookups, FamiliarRow};
pub use db2_item_tabs::{
    item_tab_rows as db2_item_tab_rows, item_tab_tooltips as db2_item_tab_tooltips,
    load_string_image as db2_item_tab_string_image, Db2ItemTabRow,
};
pub use db2_items::{item_grid_rows as db2_item_grid_rows, Db2ItemRow};
pub use db2_maps::{
    map_grid_rows as db2_map_grid_rows, map_partition_rows as db2_map_partition_rows, Db2MapRow,
    MAP_PARTITIONS,
};
pub use db2_mobs::{
    mob_grid_rows as db2_mob_grid_rows, mob_partition_accepts,
    mob_partition_rows as db2_mob_partition_rows, Db2MobRow,
};
pub use db2_morphs::{morph_grid_rows as db2_morph_grid_rows, Db2MorphRow};
pub use db2_music::{music_grid_rows as db2_music_grid_rows, Db2MusicRow};
pub use db2_npcs::{npc_grid_rows as db2_npc_grid_rows, Db2NpcRow};
pub use db2_reactors::{reactor_grid_rows as db2_reactor_grid_rows, Db2ReactorRow};
pub use db2_skills::{skill_grid_rows as db2_skill_grid_rows, Db2SkillRow};
pub use db2_taming_mobs::{taming_mob_grid_rows as db2_taming_mob_grid_rows, Db2TamingMobRow};
pub use dotnet_metadata::{
    plugin_entries, plugin_types, read_assembly, DotnetAssembly, PluginEntryInfo, PublicType,
};
pub use dotnet_text::{csharp_is_whitespace, int_try_parse, split_whitespace_csharp};
pub use draw_math::{
    border_path, flipped_origin, frame_sprite_call, gear_detail_number_glyphs, icon_border_path,
    multiply_rgb, non_premultiplied_hidef, opaque_blend, path_rects, rotation_bound,
    skill_dotline_tiles, sprite_destination, sprite_destination_scaled, src_alpha_mask,
    BlendFactor, BlendFactors, BlendFunction, GlyphDraw, SpriteCall,
};
pub use format_parser::{parse as parse_format, DocElement, Span};
pub use fps_counter::{ticks_from_millis, FpsCounter, TICKS_PER_SECOND};
pub use gear_prop::{GearPropType, ALL as GEAR_PROP_TYPES};
pub use gear_stats::extract_gear_props;
pub use gear_type_names::{gear_type_name, gear_type_string};
pub use help_tooltip::{
    format_desc as format_help_desc, help_group_at, help_groups_from_image, help_nodes_from_image,
    FormatDescError, HelpTooltipText, TooltipHelp, TooltipHelpEntry, TooltipHelpGroup,
    TooltipHelpRect,
};
pub use item_prop::{
    ItemCoreSpecType, ItemPropType, ItemSpecType, ITEM_CORE_SPEC_ALL, ITEM_CORE_SPEC_NAMES,
    ITEM_PROP_ALL, ITEM_PROP_NAMES, ITEM_SPEC_ALL, ITEM_SPEC_NAMES,
};
pub use item_tooltip::{
    build_item_tooltip, extra_job_req_string, extra_job_req_string_list, get_attack_speed_string,
    get_gear_grade_string, get_mob_category_name, get_mob_skill_name, item_attribute_lines,
    item_category_name, item_core_spec_string, skill_req_amount, to_cjk_number_expr,
    to_thousands_number_expr, ItemTooltipView,
};
pub use item_tooltip_extra::{
    cant_account_sharable_tooltip, cash_tag_lines, exp_restriction_lines, exp_to_next_level,
    expire_date_lines, incline_line, item_int_props, pet_command_lines, point_cost_line,
    replace_desc_tags, replace_desc_tags_full, trade_available_line, RecipeRequirement, RecipeSpec,
};
pub use item_tooltip_layout::{
    layout_item, line_height, wrapped_lines, ItemLayout, ItemLayoutInput,
};
pub use item_type::{item_type, ItemType};
pub use linker::{
    extract_gear_stats, LoadMode, StringDomain, StringLinker, StringResult, StringRoot, StringRoots,
};
pub use main_window::{plugin_on_load, Command, CommandRegistry, OnLoadOutcome, Tab, TabHost};
pub use map::{
    BackItem, Foothold, FootholdTree, IlluminantCluster, LadderRope, LadderRopeKind, LifeKind,
    MapData, MapEvent, MapInfo, MapLife, MapLight, MapLight2D, MapParticle, MapPortal, MapReactor,
    MapTooltip, MapVirtualRect, MiniMapInfo, ObjItem, SkyWhale, TileItem,
};
pub use map_event::{parse_map_event_type, try_parse_map_event_type, MapEventRecord, MapEventType};
pub use map_ui::{
    alpha_hit, canvas_to_view, canvas_to_world, hit_test_topmost, minimap_camera_rect,
    minimap_canvas_offset, minimap_clamp_canvas, minimap_icon_rect, minimap_layout,
    minimap_map_region, minimap_scale, view_to_canvas, view_to_canvas_clamped, view_to_world,
    world_to_canvas, worldmap_base_origin, worldmap_base_override, worldmap_current_spot,
    worldmap_draw_pos, worldmap_fog_draw_count, worldmap_item_origin, worldmap_item_rect,
    worldmap_jump_target, worldmap_resolved_spot_type, worldmap_spot_states, FrameInsets,
    MiniMapLayout, QuestLimitRule, RectF, RectI, SpotState, WorldMapViewState,
    MINIMAP_FRAME_INSETS, MINIMAP_MAX_SIZE, MINIMAP_MIN_SIZE, WORLDMAP_OVERFLOW_THRESHOLD,
};
pub use model_bound::{BoundRect, ModelBound};
pub use node::{NodeId, NodeValue, RawDataRef};
pub use npc_quote::{message as npc_quote_message, parse as npc_quote_parse, NpcQuote};
pub use particle::{parse_particle_desc, ParticleDesc, ParticleTexture};
pub use pixel_ops::{blit_opaque_argb, compose_icon_block, enlarge_2x, IconBlock};
pub use plugin_events::{EventBus, InvalidRegion, InvalidateState, PluginEvent, Rect};
pub use plugin_find::{plugin_files, FoundNode, PluginMetadata, PluginWzSet};
pub use plugin_ribbon::{RibbonBar, RibbonError, RibbonModel, RibbonPanel};
pub use potential::{
    check_option_type, convert_summary, from_node as potential_from_node, gear_type_value,
    is_double_hand_weapon, is_left_weapon, is_potential_ex, is_weapon, potential_level,
    potential_to_string, PotentialOption,
};
pub use query::{
    execute_query, execute_query_until, node_value_to_string, NumericComparisonMode,
    QueryExecutionResult, QueryResult, QueryRule, QueryRuleKind, QueryValueType,
    StringComparisonMode, ValueRule, DEFAULT_MAX_RESULTS,
};
pub use resolve::{find_path, handle_uol, resolve_uol, resolve_uol_lossy, ResolveError};
pub use scene_node::{SceneNodeId, SceneTree, SceneTreeError};
pub use skill_summary::parse_skill_summary;
pub use skill_tooltip::SkillTooltip;
pub use sprite_compose::{compose_sprite, extract_rect, ComposeError};
pub use summon_preset::{
    all_presets, map_presets, preset_by_index, referenced_mob_ids, resolve_preset_command,
    PresetCommand, SummonInfo, ALL_PRESETS, MAP_PRESETS,
};
pub use text_layout::{draw_plain_text, Align, LineRect};
pub use updater::{
    build_plan as build_updater_plan, target_sub_folder as updater_target_sub_folder,
    ArchiveEntry as UpdaterArchiveEntry, FileDigest as UpdaterFileDigest,
    PlanStep as UpdaterPlanStep, RollbackStep as UpdaterRollbackStep, UpdatePlan as UpdaterPlan,
    UpdaterError,
};
pub use world_archive::{
    mob_lines as world_archive_mob_lines, npc_lines as world_archive_npc_lines,
    split_lines as world_archive_split_lines,
};
