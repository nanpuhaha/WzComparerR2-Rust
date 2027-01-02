//! 내장 연산.
//!
//! 새 연산은 여기 [`ALL`] 에 넣는다. 링크 타임 수집 대신 명시적 목록이라 리뷰에서 보이고
//! 결정적이다(ADR-0007).

mod archive;
mod archive_models;
mod balloon;
mod canvas;
mod character;
mod diff;
mod easy;
mod easy_tooltip_images;
mod easy_tooltips;
mod engine;
mod export;
mod map;
mod minimap;
mod model;
mod node;
mod overlay;
mod query;
mod render;
mod spine;
mod string;
mod tooltip;
mod tooltip_image;
mod unity;
mod unity_easy;
pub(crate) mod unity_ws;

pub use archive::{
    detect_file, tree_file, ArchiveDetect, ArchiveTree, DetectInput, DetectOutput, EntryType,
    TreeEntry, TreeInput, TreeOutput,
};
pub use archive_models::{
    archive_models, ArchiveModels, ArchiveModelsInput, ArchiveModelsOutput, ModelKind,
};
pub use balloon::{
    chat_balloon_ring, check_canvas as check_balloon_canvas, encode_frames, merge_ring,
    multi_frames, placements, ChatBalloonRing, ChatBalloonRingInput, ChatBalloonRingOutput,
    MergeError, MAX_PIXELS as BALLOON_MAX_PIXELS, MAX_SIDE as BALLOON_MAX_SIDE, REQUIRED_PARTS,
};
pub use canvas::{
    anim_frames, anim_frames_in, clip_frames, encode_anim, export_anim, export_png, export_png_in,
    parse_anim_background, AnimClipInput, AnimExport, AnimFormat, AnimImage, CanvasExportAnim,
    CanvasExportPng, CanvasPixels, ExportAnimInput, ExportAnimOutput, PngImage,
};
pub use character::{
    character_stats_json, parse_formula_version, simulate_character, CharacterRequest,
    CharacterStats, CharacterStatsInput, CharacterStatsOutput, SimulatedCharacter, MAX_EQUIPS,
};
pub use diff::{diff_items, ArchiveDiff, DiffEntry, DiffFiles, PngMode};
pub use easy::{
    easy_compare, tooltip_roots, ArchiveEasyCompare, AssetLimits, EasyAssetCounts, EasyAssetWriter,
    EasyCompareFile, EasyCompareInput, EasyCompareOutput, EasyComparePage, EasyImageOptions,
    EasySummary,
};
pub use easy_tooltip_images::{
    save_tooltip_images, EasyTooltipFailure, EasyTooltipImages, TooltipBudget, TooltipRoots,
    TooltipSides,
};
pub use easy_tooltips::{tooltip_kinds, EasyTooltipIds, TooltipKindName};
pub use engine::EngineStatsOp;
pub use export::{export_sound, export_xml, NodeExportXml, SoundExport, SoundFile, SoundFormat};
pub use map::{
    map_layers, render_map, MapLayer, MapRect, MapRender, MapRenderCounts, MapRenderInput,
    MapRenderOutput, RenderedMap,
};
pub use minimap::{
    render_minimap, MapMinimap, MinimapArea, MinimapRenderInput, MinimapRenderOutput,
    RenderedMinimap,
};
pub use model::{
    chara_data_root, gear_model, image_model, item_data_root, item_models, read_image,
    skill_models, GearContext, GearModel, ImageModel, ItemModel, MapModel, MobModel, NpcModel,
    SkillModel,
};
pub use node::{list_children, NodeGet, NodeList, NodeSearch};
pub use overlay::{
    build_scene, build_scene_items, build_scene_rooted, encode_overlay, merge_overlay_down,
    render_overlay, render_overlay_items, render_overlay_rooted, AnimOverlay, AnimOverlayInput,
    AnimOverlayOutput, HitboxInput, OverlayLayerInput, OverlayLayerSummary, OverlayResult,
    OverlaySpec, SceneItem, SpineLayerInput, APNG_MAX_DELAY_MS as OVERLAY_APNG_MAX_DELAY_MS,
    DEFAULT_FRAME_DELAY as OVERLAY_DEFAULT_FRAME_DELAY,
    DEFAULT_HITBOX_ALPHA as OVERLAY_DEFAULT_HITBOX_ALPHA,
    DEFAULT_HITBOX_COLOR as OVERLAY_DEFAULT_HITBOX_COLOR,
    GIF_MAX_DELAY_MS as OVERLAY_GIF_MAX_DELAY_MS, MAX_LAYERS as OVERLAY_MAX_LAYERS,
};
pub use query::{
    infer_value_type, parse_prop_filter, query_nodes, NodeQuery, NodeQueryInput, NodeQueryOutput,
    QueryMatch, QueryOutcome,
};
pub use render::{
    item_tooltip_image, item_tooltip_text, render_avatar, unpremultiply, AvatarItem, AvatarRender,
    AvatarRenderInput, AvatarRenderOutput, AvatarRenderPart, ItemTooltipImage,
    ItemTooltipImageInput, ItemTooltipImageOutput, ItemTooltipText, RenderedAvatar,
    RenderedItemTooltip,
};
pub use spine::{
    atlas_pages, render_spine, spine_info, RenderedSpine, SpineAnimation, SpineInfo,
    SpineInfoInput, SpineInfoOutput, SpinePage, SpineRender, SpineRenderInput, SpineRenderOutput,
    SpineSource,
};
pub use string::StringLookup;
pub use tooltip::{
    map_tooltip_json, mob_tooltip_json, quest_tooltip_json, skill_tooltip_json, ImageTooltipInput,
    ImageTooltipOutput, ItemTooltip, MapTooltip, MobTooltip, QuestTooltip, QuestTooltipInput,
    SkillTooltip, SkillTooltipInput,
};
pub use tooltip_image::{
    tooltip_images, RenderedTooltip, TooltipImage, TooltipImageError, TooltipImageInput,
    TooltipImageItem, TooltipImageOutput, TooltipKind, TooltipResult, MAX_TOOLTIP_PATHS,
};

pub use unity::{
    list_items as unity_list_items, unity_catalog_paths, unity_client_info, unity_compare,
    unity_info, unity_list, unity_ogg, unity_png, unity_regions, unity_rgba, UnityCompare,
    UnityCompareInput, UnityCompareOptions, UnityCompareOutput, UnityDump, UnityDumpInput,
    UnityDumpOutput, UnityImage, UnityImageChange, UnityImageInput, UnityImageOutput, UnityInfo,
    UnityInfoOutput, UnityList, UnityListInput, UnityListItem, UnityListOutput, UnityNode,
    UnityNodeChange, UnityOgg, UnityRootInput, UnitySound, UnitySoundInput, UnitySoundOutput,
    UnitySource, MAX_COMPARE_IMAGES, MAX_DUMP_DEPTH, MAX_DUMP_NODES,
};
pub use unity_easy::{
    unity_easy_compare, UnityEasyCompare, UnityEasyCompareInput, UnityEasyCompareOutput,
    UnityEasyOptions, UnityEasySummary,
};

use crate::OpEntry;

/// 내장 연산 전부. 순서는 `wz ops` 출력 순서다.
pub static ALL: &[OpEntry] = &[
    OpEntry::of::<ArchiveDetect>(),
    OpEntry::of::<ArchiveTree>(),
    OpEntry::of::<NodeList>(),
    OpEntry::of::<NodeGet>(),
    OpEntry::of::<NodeSearch>(),
    OpEntry::of::<NodeQuery>(),
    OpEntry::of::<StringLookup>(),
    OpEntry::of::<CanvasExportPng>(),
    OpEntry::of::<CanvasExportAnim>(),
    OpEntry::of::<NodeExportXml>(),
    OpEntry::of::<SoundExport>(),
    OpEntry::of::<MobModel>(),
    OpEntry::of::<NpcModel>(),
    OpEntry::of::<MapModel>(),
    OpEntry::of::<SkillModel>(),
    OpEntry::of::<ItemModel>(),
    OpEntry::of::<GearModel>(),
    OpEntry::of::<ArchiveModels>(),
    OpEntry::of::<ItemTooltip>(),
    OpEntry::of::<MobTooltip>(),
    OpEntry::of::<MapTooltip>(),
    OpEntry::of::<SkillTooltip>(),
    OpEntry::of::<QuestTooltip>(),
    OpEntry::of::<ItemTooltipImage>(),
    OpEntry::of::<TooltipImage>(),
    OpEntry::of::<AvatarRender>(),
    OpEntry::of::<MapRender>(),
    OpEntry::of::<MapMinimap>(),
    OpEntry::of::<SpineInfo>(),
    OpEntry::of::<SpineRender>(),
    OpEntry::of::<ChatBalloonRing>(),
    OpEntry::of::<AnimOverlay>(),
    OpEntry::of::<CharacterStats>(),
    OpEntry::of::<ArchiveDiff>(),
    OpEntry::of::<ArchiveEasyCompare>(),
    OpEntry::of::<UnityInfo>(),
    OpEntry::of::<UnityList>(),
    OpEntry::of::<UnityDump>(),
    OpEntry::of::<UnityImage>(),
    OpEntry::of::<UnityCompare>(),
    OpEntry::of::<UnityEasyCompare>(),
    OpEntry::of::<UnitySound>(),
    OpEntry::of::<EngineStatsOp>(),
];
