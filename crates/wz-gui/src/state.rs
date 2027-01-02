// wz-gui — application state (single source of truth).
//
// `docs/gui-architecture.md` §6.1: 모든 패널이 공유하는 `AppState`.
// UI 스레드는 이 구조체를 직접 읽고 쓰지만, 블로킹 I/O 는 하지 않는다
// (async_io.rs 의 워커 스레드가 결과를 채널로 보낸다).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use egui::TextureHandle;
use wz_core::dirtree::DirTree;
use wz_core::WzArchive;
use wz_db::MapData;
use wz_render::camera::Camera2D;
use wz_render::GpuKey;

/// [`AppState::inner_save`]: 이미지 안에서 고른 노드의 저장 대상을 고른 경로·아카이브별로 한 번만 만든다.
#[derive(Debug)]
pub struct InnerSaveCache {
    /// 고른 트리 경로.
    pub sel: String,
    /// 그때의 아카이브. 닫히면 다시 만든다.
    pub archive: std::sync::Weak<WzArchive>,
    /// 저장 대상(찾지 못했으면 `None`).
    pub target: Option<Arc<crate::panels::inspector::InnerTarget>>,
}

/// 맵 이미지 로딩 결과 (워커 스레드 → UI 스레드).
/// 맵 툴팁 영역 + String/ToolTipHelp 설명.
#[derive(Debug, Clone, Default)]
pub struct MapTooltipView {
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub title: Option<String>,
    pub desc: Option<String>,
}

/// 미니맵 아이콘 egui 텍스처.
#[derive(Default, Clone)]
pub struct MinimapIconTextures {
    pub portal: Option<egui::TextureHandle>,
    pub enchant_portal: Option<egui::TextureHandle>,
    pub hidden_portal: Option<egui::TextureHandle>,
    pub transport: Option<egui::TextureHandle>,
    pub npc: Option<egui::TextureHandle>,
    pub event_npc: Option<egui::TextureHandle>,
    pub shop: Option<egui::TextureHandle>,
    pub trunk: Option<egui::TextureHandle>,
    pub arrow_up: Option<egui::TextureHandle>,
    pub another: Option<egui::TextureHandle>,
    /// 몹 아이콘 타입별 텍스처 (인덱스 = `info/minimap`).
    pub mob: Vec<Option<egui::TextureHandle>>,
}

impl MinimapIconTextures {
    pub fn for_kind(&self, kind: crate::minimap::MinimapIconKind) -> Option<&egui::TextureHandle> {
        match kind {
            crate::minimap::MinimapIconKind::Portal => self.portal.as_ref(),
            crate::minimap::MinimapIconKind::EnchantPortal => self.enchant_portal.as_ref(),
            crate::minimap::MinimapIconKind::HiddenPortal => self.hidden_portal.as_ref(),
            crate::minimap::MinimapIconKind::Transport => self.transport.as_ref(),
            crate::minimap::MinimapIconKind::Npc => self.npc.as_ref(),
            crate::minimap::MinimapIconKind::EventNpc => self.event_npc.as_ref(),
            crate::minimap::MinimapIconKind::Shop => self.shop.as_ref(),
            crate::minimap::MinimapIconKind::Trunk => self.trunk.as_ref(),
            crate::minimap::MinimapIconKind::ArrowUp => self.arrow_up.as_ref(),
            crate::minimap::MinimapIconKind::Another => self.another.as_ref(),
            crate::minimap::MinimapIconKind::Mob(icon_type) => self
                .mob
                .get(icon_type.max(0) as usize)
                .and_then(|slot| slot.as_ref()),
        }
    }
}

/// 미니맵 아이콘 원본 캔버스.
#[derive(Debug, Clone, Default)]
pub struct MinimapIcons {
    pub portal: Option<(u32, u32, Vec<u8>)>,
    pub enchant_portal: Option<(u32, u32, Vec<u8>)>,
    pub hidden_portal: Option<(u32, u32, Vec<u8>)>,
    pub transport: Option<(u32, u32, Vec<u8>)>,
    pub npc: Option<(u32, u32, Vec<u8>)>,
    pub event_npc: Option<(u32, u32, Vec<u8>)>,
    pub shop: Option<(u32, u32, Vec<u8>)>,
    pub trunk: Option<(u32, u32, Vec<u8>)>,
    pub arrow_up: Option<(u32, u32, Vec<u8>)>,
    pub another: Option<(u32, u32, Vec<u8>)>,
    /// 몹 아이콘 타입별 원본 캔버스.
    pub mob: Vec<Option<(u32, u32, Vec<u8>)>>,
}

/// 원본 캔버스(너비, 높이, straight alpha RGBA8).
pub type RawCanvas = (u32, u32, Vec<u8>);

/// 미니맵 창 프레임(`UI/UIWindow2.img/MiniMap/MaxMap`)과 지도 마크 원본 캔버스(#114).
///
/// `nw` 는 원본처럼 지도 마크가 있으면 `nw`, 없으면 `nw2` 를 담는다. `c` 는 원본도 읽지 않는다.
#[derive(Debug, Clone, Default)]
pub struct MinimapFrame {
    pub parts: Vec<(wz_db::map_ui::NinePart, RawCanvas)>,
    pub mark: Option<RawCanvas>,
}

/// [`MinimapFrame`] 의 egui 텍스처.
#[derive(Clone)]
pub struct MinimapFrameTextures {
    pub parts: Vec<(wz_db::map_ui::NinePart, egui::TextureHandle)>,
    pub sizes: wz_db::map_ui::NinePatchSizes,
    pub mark: Option<egui::TextureHandle>,
}

/// 월드맵 표시용 egui 텍스처 캐시.
#[derive(Default)]
pub struct WorldMapTextures {
    pub base: Option<egui::TextureHandle>,
    pub map_images: std::collections::HashMap<i32, egui::TextureHandle>,
    pub links: Vec<Option<egui::TextureHandle>>,
    pub paths: Vec<Option<egui::TextureHandle>>,
    pub cur_pos: Option<egui::TextureHandle>,
    /// 창 배경(`WorldMap/Border/0`).
    pub border: Option<egui::TextureHandle>,
    pub quest_bases: Vec<Option<egui::TextureHandle>>,
    pub fogs: Vec<Option<egui::TextureHandle>>,
}

/// 맵 레이어의 오브젝트·타일 이미지 한 장.
pub struct MapLayerImage {
    /// 타일이면 참, 오브젝트면 거짓.
    pub tile: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// 여는 중인 맵의 결과.
pub type MapOpening =
    crossbeam_channel::Receiver<Result<crate::async_io::map_loader::MapHead, String>>;

#[derive(Default)]
pub struct MapImages {
    /// 오브젝트·타일을 읽지 못한 까닭.
    pub trouble: Option<String>,
    /// 오브젝트·타일을 그리는 순서(`wz_app::ops::map_layers`)로.
    pub layers: Vec<MapLayerImage>,
    pub reactors: Vec<crate::reactor::ReactorView>,
    pub backgrounds: Vec<crate::background::BackgroundLayer>,
    pub waters: Vec<crate::water::WaterLayer>,
    pub particles: Vec<crate::particles::MapParticleLayer>,
    pub lifes: Vec<crate::life::LifeView>,
    pub portals: Vec<crate::portal::PortalView>,
    pub illuminants: Vec<crate::illuminant::IlluminantView>,
}

/// 맵을 여는 일이 잘되지 않은 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapTrouble {
    /// 맵을 열지 못했다. [`AppState::current_map`] 은 부탁한 맵이 아니다.
    Map(String),
    /// 맵은 열었지만 타일과 오브젝트를 읽지 못했다.
    Layers(String),
}

// ── 로딩 메시지 ───────────────────────────────────────────────────────

pub enum LoadMsg {
    /// `packs`: 이어서 열 파일(KMST1125 `Base.wz` 옆 `Packs`). 폴더 읽기도 워커에서 한다.
    Loaded {
        tree: DirTree,
        packs: Vec<std::path::PathBuf>,
    },
    Failed(String),
}

// ── 트리 행 ───────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct TreeRow {
    pub depth: usize,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub expandable: bool,
    pub expanded: bool,
}

// ── 앱 상태 ───────────────────────────────────────────────────────────

/// GUI 렌더용 아바타 파트 (로더의 `AvatarPart` + 최종 좌표/z).
#[derive(Clone, Default)]
pub struct AvatarPartData {
    pub slot: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub position: (i32, i32),
    pub z_index: i32,
}

/// GUI 펫 한 동작의 프레임.
#[derive(Clone, Default)]
pub struct PetActionData {
    pub frames: Vec<Vec<AvatarPartData>>,
    pub delay_ms: u32,
}

/// GUI 펫 슬롯 애니메이션 상태.
#[derive(Clone, Default)]
pub struct PetAnimationState {
    pub actions: std::collections::BTreeMap<String, PetActionData>,
    pub weights: Vec<(String, i32)>,
    pub gap_min: u32,
    pub gap_max: u32,
    pub action: String,
    pub frame: usize,
    pub last_time: f64,
    pub next_action: f64,
    pub rng: u64,
}

/// 열려 있지만 지금 트리에 보이지 않는 WZ 파일 하나(원본 `MainForm` 트리의 다른 루트).
/// 고른 노드·펼친 노드·탐색 기록을 함께 둬서 다시 고르면 보던 그대로 돌아온다.
pub struct ParkedArchive {
    pub path: std::path::PathBuf,
    pub archive: Arc<WzArchive>,
    pub tree: DirTree,
    pub dir_blocks: HashMap<String, usize>,
    pub image_children: HashMap<String, Vec<crate::app_ops::TreeChild>>,
    pub expanded: HashSet<String>,
    pub selected: Option<String>,
    pub history: wz_db::tree_nav::HistoryList<String>,
}

/// 열린 파일 하나의 트리·디렉터리 블록 표·아카이브.
pub struct FileTree<'a> {
    pub tree: &'a DirTree,
    pub dir_blocks: &'a HashMap<String, usize>,
    pub archive: &'a Arc<WzArchive>,
}

/// 정렬한 디렉터리 순서의 열쇠: (연 아카이브 하나의 주소, 디렉터리 경로, 정렬). 같은 경로를
/// 닫고 다시 열면 새 아카이브라 열쇠가 바뀐다.
pub type TreeSortKey = (usize, String, crate::panels::options::TreeSort);

pub struct AppState {
    pub archive: Option<Arc<WzArchive>>,
    pub archive_path: Option<std::path::PathBuf>,
    /// 메인 트리에 붙인 Classic World(Unity) 폴더(#172, 원본 메인 창의 `Base` 노드). 트리 줄은
    /// [`crate::async_io::UNITY_ROOT`] 아래에 있고, 자식은 가상 경로 연산으로 읽는다.
    pub unity_tree: Option<std::path::PathBuf>,
    /// 메인 트리에서 고른 Unity 마디(논리 경로). Unity 패널이 받아 미리보기·저장을 보인다.
    pub unity_reveal: Option<String>,
    /// 붙인 Classic World 폴더의 논리 경로 전부(트리 검색용, 처음 검색할 때 읽는다).
    pub unity_paths: Option<Arc<Vec<String>>>,
    pub shared_archive: Arc<Mutex<Option<Arc<WzArchive>>>>,
    pub tree: Option<DirTree>,
    /// 함께 열려 있는 다른 WZ 파일들(연 순서).
    pub parked: Vec<ParkedArchive>,
    /// 다 읽으면 이어서 열 파일들(여러 파일을 한꺼번에 골랐을 때).
    pub open_queue: std::collections::VecDeque<std::path::PathBuf>,
    /// 보이는 파일의 연 순서 자리(`parked` 사이).
    pub active_slot: usize,
    /// 새 파일을 읽는 동안 옆에 둔, 그 전에 보이던 파일. 읽기에 실패하면 이 파일로 돌아간다.
    pub return_to: Option<std::path::PathBuf>,
    /// 이미지·속성 노드 경로 → 읽은 자식들.
    pub image_children: HashMap<String, Vec<crate::app_ops::TreeChild>>,
    /// 디렉터리 경로 → `tree.blocks` 인덱스(전위 순회 순서). 트리를 받을 때 만든다.
    pub dir_blocks: HashMap<String, usize>,
    /// 트리 탐색 기록(`HistoryList`, 이동 취소·다시 이동).
    pub history: wz_db::tree_nav::HistoryList<String>,
    /// 워커가 자식 목록을 읽고 있는 트리 경로.
    pub pending_children: HashSet<String>,
    /// 자식 목록을 읽지 못한 트리 경로. 접었다 펴면 지워져 다시 읽는다(#192).
    pub failed_children: HashSet<String>,
    /// `wz-app` 연산(CLI·MCP 와 같은 코드).
    pub ops: crate::app_ops::AppOps,
    pub expanded: HashSet<String>,
    pub selected: Option<String>,
    pub image_textures: HashMap<String, TextureHandle>,
    pub current_image_path: Option<String>,
    pub current_image_info: Option<String>,
    pub map_path: String,
    pub current_map: Option<MapData>,
    pub map_back_image: Option<(u32, u32, Vec<u8>)>,
    pub map_background_images: Vec<crate::background::BackgroundLayer>,
    pub map_waters: Vec<crate::water::WaterLayer>,
    pub map_water_time: f64,
    pub map_water_last: f64,
    pub map_background_time: f64,
    pub map_background_last: f64,
    pub map_minimap: Option<(u32, u32, Vec<u8>, wz_db::MiniMapInfo)>,
    pub map_minimap_texture: Option<egui::TextureHandle>,
    pub data_root: Option<std::path::PathBuf>,
    pub string_linker: Option<wz_db::StringLinker>,
    pub string_linker_status: String,
    /// 오브젝트·타일, 그리는 순서(`map.render` 와 같은 `layer_order`).
    pub map_layer_images: Vec<MapLayerImage>,
    pub map_reactor_images: Vec<crate::reactor::ReactorView>,
    pub map_reactor_time: f64,
    pub map_reactor_last: f64,
    pub map_particle_layers: Vec<crate::particles::MapParticleLayer>,
    /// 레이어별 실제 시뮬레이션 상태(`ParticleSystem.Update`).
    pub map_particle_sims: Vec<crate::particles::MapParticleSim>,
    pub map_lifes: Vec<crate::life::LifeView>,
    pub map_life_time: f64,
    pub map_life_last: f64,
    pub map_portals: Vec<crate::portal::PortalView>,
    pub map_illuminants: Vec<crate::illuminant::IlluminantView>,
    pub map_illuminant_time: f64,
    pub map_illuminant_last: f64,
    pub map_portal_time: f64,
    pub map_portal_last: f64,
    pub map_minimap_icons: Option<MinimapIcons>,
    /// 미니맵 창 프레임·지도 마크(#114). 없으면 맵 영역만 그린다.
    pub map_minimap_frame: Option<MinimapFrame>,
    pub map_minimap_frame_textures: Option<MinimapFrameTextures>,
    /// 맵 데이터에서 분류한 미니맵 아이콘 (포탈/조명/NPC/몹).
    pub map_minimap_markers: Vec<crate::minimap::MinimapIcon>,
    /// 미니맵 캔버스 스크롤 오프셋 캐시 (`canvasPosCache`, 히스테리시스).
    pub map_minimap_canvas_offset: (f32, f32),
    /// 마지막으로 그린 맵 영역 크기 (스모크/디버그 표시용).
    pub map_minimap_area: (f32, f32),
    /// 미니맵 카메라 영역 사각형 표시 (`UIOptions.Minimap_CameraRegionVisible`).
    pub minimap_camera_region: bool,
    /// 오브젝트 표시 토글 (`PatchVisibility.cs`). 기본값은 전부 표시다.
    pub patch_visibility: wz_db::patch_visibility::PatchVisibility,
    pub map_tooltips: Vec<MapTooltipView>,
    pub worldmap_list: Vec<String>,
    pub worldmap_selected: String,
    pub worldmap_view: Option<crate::worldmap::WorldMapView>,
    /// 그 월드맵을 읽은 데이터 폴더.
    pub worldmap_root: Option<std::path::PathBuf>,
    pub worldmap_textures: Option<WorldMapTextures>,
    pub worldmap_quest_selected: i32,
    pub worldmap_fog_selected: i32,
    /// 월드맵 확대/이동 상태 (기본값 = C# 고정 뷰).
    pub worldmap_view_state: wz_db::WorldMapViewState,
    /// 마지막 월드맵 영역 크기 (줌/팬 클램프).
    pub worldmap_area: (f32, f32),
    pub worldmap_status: String,
    /// 현재 맵 ID (월드맵 `curPos` 마커).
    pub worldmap_current_map: Option<i32>,
    pub camera_key_velocity: glam::Vec2,
    /// 키보드 팬 키(A·D·W·S·←·→·↑·↓) 중, 다른 위젯이 쓰는 동안 눌렸던 키. 뗄 때까지 팬에 쓰지 않는다.
    pub camera_key_held_elsewhere: [bool; 8],
    /// 지난 프레임 끝의 팬 키 눌림. 이번 프레임의 이벤트를 차례로 볼 때 시작 상태로 쓴다.
    pub camera_keys_down_last: [bool; 8],
    pub map_minimap_icon_textures: Option<MinimapIconTextures>,
    pub skill_view: Option<crate::skill::SkillView>,
    pub skill_time: f64,
    pub skill_last: f64,
    pub skill_id_input: String,
    pub skill_ani_input: String,
    pub skill_x: i32,
    pub skill_y: i32,
    pub skill_flip: bool,
    pub map_particle_time: f64,
    pub map_particle_last: f64,
    pub sound_path: String,
    pub sound_status: String,
    pub sound_child: Option<std::process::Child>,
    pub map_status: String,
    /// 맵 위에 발판과 이동 경로 선을 그릴지.
    pub map_lines: bool,
    pub map_images_rx: Option<crossbeam_channel::Receiver<MapImages>>,
    /// 데이터 폴더에서 여는 중인 맵과 그 결과([`crate::async_io::open_map`]).
    pub map_opening: Option<(std::path::PathBuf, i32, MapOpening)>,
    /// 부탁한 맵이나 그 그림을 읽지 못한 까닭. 무대가 보인다.
    pub map_trouble: Option<MapTrouble>,
    /// 지금 맵을 읽은 데이터 폴더.
    pub map_root: Option<std::path::PathBuf>,
    /// 맵을 올린 횟수. 새로 올린 것인지 가른다.
    pub map_shown: u64,
    /// 여는 중인 맵([`Self::map_opening`])을 무대가 고른 대상에 맞춰 부탁했는지.
    pub map_opening_followed: bool,
    /// 그렇게 올린 마지막 맵의 [`Self::map_shown`]. 다르면 다른 기능으로 직접 올린 맵이다.
    pub map_followed: u64,
    /// 여는 중인 파일은 원본 마디를 보려는 것이라, 맵 파일이어도 첫 맵을 올리지 않는다.
    pub open_to_look: bool,
    pub avatar_image: Option<(u32, u32, Vec<u8>)>,
    /// 입힌 것을 읽은 데이터 폴더.
    pub avatar_root: Option<std::path::PathBuf>,
    pub avatar_status: String,
    pub avatar_rendered: Option<(u32, u32, Vec<u8>)>,
    pub avatar_selected_slots: std::collections::HashSet<usize>,
    pub avatar_slot_selection: [usize; 29],
    pub avatar_loaded_parts: Vec<AvatarPartData>,
    pub avatar_equipment_input: String,
    /// 옵션 창의 넥슨 OpenAPI 키(`Setting.config`).
    pub open_api_key: String,
    pub openapi_name: String,
    pub openapi_region: String,
    pub openapi_mode: crate::async_io::openapi::OpenApiMode,
    pub openapi_status: String,
    /// 아이템 ID(머리는 `120xx`) → 프리즘. OpenAPI 불러오기가 채운다(원본 `AvatarPart.PrismData`).
    pub avatar_part_prisms: std::collections::BTreeMap<i32, wz_avatar::PrismData>,
    /// 마지막으로 받은 `LoadCode` 코드.
    pub openapi_codes: Vec<String>,
    pub openapi_rx: Option<
        crossbeam_channel::Receiver<Result<crate::async_io::openapi::OpenApiFetched, String>>,
    >,
    pub avatar_body_skin: i32,
    pub body_action: String,
    pub body_frame: usize,
    pub android_item: String,
    pub action_frames: Vec<Vec<AvatarPartData>>,
    pub action_delays: Vec<u32>,
    pub action_frame: usize,
    pub action_auto_play: bool,
    pub action_last_time: f64,
    pub body_frame_slots: Vec<String>,
    pub chara_stats: Option<wz_avatar::CharacterStats>,
    pub chara_potentials_input: String,
    pub tooltip_for: Option<String>,
    /// 마지막으로 저장한 폴더. 저장 대화상자를 여기서 연다(없으면 홈 폴더, #195).
    pub last_save_dir: Mutex<Option<std::path::PathBuf>>,
    /// 이미지 안에서 고른 노드의 저장 대상. 고른 노드나 파일이 바뀔 때만 이미지를 다시 파싱한다(#195).
    pub inner_save: Option<InnerSaveCache>,
    pub tooltip_bitmap: Option<(u32, u32, Vec<u8>)>,
    pub tooltip_texture: Option<egui::TextureHandle>,
    pub db2_rows: Vec<wz_db::Db2Row>,
    pub db2_filter: String,
    pub db2_status: String,
    pub db2_icons: Vec<(String, egui::TextureHandle)>,
    pub db2_item_rows: Vec<wz_db::Db2ItemRow>,
    pub db2_item_tab_rows: Vec<wz_db::Db2ItemTabRow>,
    pub db2_item_tab: String,
    pub db2_map_rows: Vec<wz_db::Db2MapRow>,
    pub db2_mob_rows: Vec<wz_db::Db2MobRow>,
    pub db2_skill_rows: Vec<wz_db::Db2SkillRow>,
    pub db2_npc_rows: Vec<wz_db::Db2NpcRow>,
    pub db2_reactor_rows: Vec<wz_db::Db2ReactorRow>,
    pub db2_music_rows: Vec<wz_db::Db2MusicRow>,
    pub db2_damage_skin_rows: Vec<wz_db::Db2DamageSkinRow>,
    pub db2_viewer_open: bool,
    pub db2_viewer_texture: Option<egui::TextureHandle>,
    pub db2_viewer_label: String,
    pub db2_viewer_zoom: f32,
    pub db2_morph_rows: Vec<wz_db::Db2MorphRow>,
    pub db2_taming_mob_rows: Vec<wz_db::Db2TamingMobRow>,
    pub db2_character_rows: Vec<wz_db::Db2CharacterRow>,
    /// 프리즘 (C# `PrismData`) — 호출자/UI 공급. WZ에는 저장되지 않는다.
    pub prism_enabled: bool,
    pub prism_color_type: i32,
    pub prism_hue: i32,
    pub prism_saturation: i32,
    pub prism_brightness: i32,
    pub prism_convert_pure_black: bool,
    /// Hair/Face 믹스 컬러 (C# `MixColor`/`MixOpacity`).
    pub hair_mix_enabled: bool,
    pub hair_mix_color: i32,
    pub hair_mix_opacity: i32,
    pub face_mix_enabled: bool,
    pub face_mix_color: i32,
    pub face_mix_opacity: i32,
    /// Effect 슬롯의 정적 프레임 인덱스.
    pub effect_frame: usize,
    /// `name:x,y;...` 형식의 커스텀 오리진 오버라이드.
    pub custom_origin_input: String,
    /// Effect 전체 프레임과 delay (자동 재생).
    pub effect_frames: Vec<(u32, u32, Vec<u8>)>,
    pub effect_delays: Vec<u32>,
    /// 프레임별 origin (`effect_frames` 와 같은 순서).
    pub effect_origins: Vec<(i32, i32)>,
    /// 현재 프레임의 origin — 렌더 시 effect 쿼드 위치에 반영한다.
    pub effect_origin: (i32, i32),
    pub effect_auto_play: bool,
    pub effect_last_time: f64,
    /// 체어 애니메이션 (rollingHouseChair 등).
    pub chair_frames: Vec<Vec<AvatarPartData>>,
    pub chair_delays: Vec<u32>,
    pub chair_frame: usize,
    pub chair_auto_play: bool,
    pub chair_last_time: f64,
    /// 체어 customChair 타입/이벤트 메타데이터 표시용.
    pub chair_type: Option<String>,
    pub chair_event_point: Option<(i32, i32, i32)>,
    /// `customChair` 의 평탄화된 메타데이터 (모든 UI 타입 표시용).
    pub chair_custom_fields: Vec<(String, String)>,
    /// identityChair 레벨 / scoreChair 점수 (장비 로드 시 적용).
    pub chair_level: i32,
    pub chair_score: i32,
    pub chair_vote: i64,
    pub chair_bgm: String,
    pub chair_pop: i64,
    pub chair_time: i64,
    pub chair_showcase_input: String,
    pub chair_pet_input: String,
    pub chair_pet_equip_input: String,
    pub pet_animations: Vec<PetAnimationState>,
    pub pet_auto_play: bool,
    pub ring_frames: Vec<Vec<AvatarPartData>>,
    pub ring_delays: Vec<u32>,
    pub ring_frame: usize,
    pub ring_auto_play: bool,
    pub ring_last_time: f64,
    pub chair_name: String,
    pub chair_job: String,
    pub chair_gender: String,
    pub chair_guild: String,
    pub camera: Camera2D,
    pub viewport_texture: Option<TextureHandle>,
    /// 이 상태를 가리키는 번호. 프로세스에 하나뿐인 맵 렌더 장치(`render_bridge`)에 지금 올라 있는
    /// 그림이 이 상태의 것인지 가릴 때 쓴다.
    pub viewport_owner: u64,
    /// 맵 그림을 갈아 끼울 때마다 하나씩 올린다(`invalidate_viewport_assets`). 맵 그림을 다시
    /// 살피게 하는 신호다(스킬 그림은 `viewport_skill_generation`).
    pub viewport_assets_generation: u64,
    /// 스킬 미리보기를 갈아 끼울 때마다 하나씩 올린다(`invalidate_viewport_skill`).
    pub viewport_skill_generation: u64,
    /// 렌더 장치를 잃어 한 번 다시 그리기를 요청했다. 다시 그리기가 성공하면 내린다. 장치를 계속 만들
    /// 수 없을 때 프레임마다 다시 시도하지 않게 한다.
    pub viewport_recovering: bool,
    /// 복구하려고 다시 그렸는데도 실패했으면, 이 시각(`egui` 의 입력 시각, 초)까지 렌더 장치를 다시
    /// 만들지 않는다. 움직이는 맵이 실패한 장치를 프레임마다 다시 만들고 그림을 다시 올리지 않게 한다.
    /// 맵이나 스킬 그림이 바뀌면 지운다.
    pub viewport_retry_at: Option<f64>,
    /// 복구 뒤 짧게 기다려 다시 시도한 횟수. `VIEWPORT_RETRIES` 번 실패하면 그 뒤로는 길게
    /// (`VIEWPORT_PARK_SECONDS`) 기다린다. 그리기에 성공하거나 맵·스킬 그림이 바뀌면 0 으로 돌아간다.
    pub viewport_retries: u32,
    /// 시험에서 다음 한 번의 읽어 오기를 실패시킨다(장치를 잃은 경우 흉내).
    #[cfg(test)]
    pub viewport_fail_next_readback: bool,
    pub viewport_dirty: bool,
    /// 맵 데이터가 바뀌었을 때만 true. 카메라만 바뀔 때는 false.
    pub viewport_map_dirty: bool,
    /// 캐시된 레이어 쿼드 (key, [x,y,w,h], z). 맵 데이터가 바뀔 때만 재구축.
    pub viewport_cached_layers: Vec<(GpuKey, [f32; 4], f32)>,
    pub viewport_cached_has_back: bool,
    pub viewport_size: (u32, u32),
    pub viewport_dragging: bool,
    pub viewport_last_pos: Option<egui::Pos2>,
    pub loading: bool,
    pub load_rx: Option<crossbeam_channel::Receiver<LoadMsg>>,
    pub status: String,
    pub search: String,
    /// 트리 디렉터리 정렬(옵션 창의 열 때 정렬·이미지 번호 정렬). 없으면 파일 순서.
    pub tree_sort: Option<crate::panels::options::TreeSort>,
    /// 정렬한 디렉터리 순서: (파일, 디렉터리 경로, 정렬) → (항목 수, 순서). 매 화면마다 다시
    /// 정렬하지 않도록 둔다. 항목 수가 바뀌면 다시 만든다.
    pub tree_sort_cache: HashMap<TreeSortKey, (usize, Arc<Vec<usize>>)>,
}

/// 아무것도 열지 않았을 때의 안내.
pub const OPEN_A_FILE: &str = "WZ 파일을 열어 주세요";

impl Default for AppState {
    fn default() -> Self {
        Self {
            archive: None,
            archive_path: None,
            unity_tree: None,
            unity_reveal: None,
            unity_paths: None,
            shared_archive: Arc::new(Mutex::new(None)),
            tree: None,
            parked: Vec::new(),
            open_queue: std::collections::VecDeque::new(),
            active_slot: 0,
            return_to: None,
            image_children: HashMap::new(),
            dir_blocks: HashMap::new(),
            history: wz_db::tree_nav::HistoryList::new(),
            pending_children: HashSet::new(),
            failed_children: HashSet::new(),
            ops: crate::app_ops::AppOps::default(),
            expanded: HashSet::new(),
            selected: None,
            image_textures: HashMap::new(),
            current_image_path: None,
            current_image_info: None,
            map_path: "Map0/000010000".into(),
            current_map: None,
            map_back_image: None,
            map_background_images: Vec::new(),
            map_waters: Vec::new(),
            map_water_time: 0.0,
            map_water_last: 0.0,
            map_background_time: 0.0,
            map_background_last: 0.0,
            map_minimap: None,
            map_minimap_texture: None,
            data_root: None,
            string_linker: None,
            string_linker_status: "StringLinker 미로드".into(),
            map_layer_images: Vec::new(),
            map_reactor_images: Vec::new(),
            map_reactor_time: 0.0,
            map_reactor_last: 0.0,
            map_particle_layers: Vec::new(),
            map_particle_sims: Vec::new(),
            map_lifes: Vec::new(),
            map_life_time: 0.0,
            map_life_last: 0.0,
            map_portals: Vec::new(),
            map_illuminants: Vec::new(),
            map_illuminant_time: 0.0,
            map_illuminant_last: 0.0,
            map_portal_time: 0.0,
            map_portal_last: 0.0,
            map_minimap_icons: None,
            map_minimap_frame: None,
            map_minimap_frame_textures: None,
            map_minimap_markers: Vec::new(),
            map_minimap_canvas_offset: (0.0, 0.0),
            map_minimap_area: (0.0, 0.0),
            minimap_camera_region: true,
            patch_visibility: wz_db::patch_visibility::PatchVisibility::new(),
            map_tooltips: Vec::new(),
            worldmap_list: Vec::new(),
            worldmap_selected: String::new(),
            worldmap_view: None,
            worldmap_root: None,
            worldmap_textures: None,
            worldmap_quest_selected: -1,
            worldmap_fog_selected: -1,
            worldmap_view_state: wz_db::WorldMapViewState::default(),
            worldmap_area: (640.0, 480.0),
            worldmap_status: "월드맵을 불러오세요".into(),
            worldmap_current_map: None,
            camera_key_velocity: glam::Vec2::ZERO,
            camera_key_held_elsewhere: [false; 8],
            camera_keys_down_last: [false; 8],
            map_minimap_icon_textures: None,
            skill_view: None,
            skill_time: 0.0,
            skill_last: 0.0,
            skill_id_input: "1001005".into(),
            skill_ani_input: "effect".into(),
            skill_x: 0,
            skill_y: 0,
            skill_flip: false,
            map_particle_time: 0.0,
            map_particle_last: 0.0,
            sound_path: String::new(),
            sound_status: "Sound 미재생".into(),
            sound_child: None,
            map_status: "맵 ID 를 입력하고 'Load Map'".into(),
            map_lines: true,
            map_images_rx: None,
            map_opening: None,
            map_trouble: None,
            map_root: None,
            map_shown: 0,
            map_opening_followed: false,
            map_followed: 0,
            open_to_look: false,
            avatar_image: None,
            avatar_root: None,
            avatar_status: "Body 이미지를 로드하세요".into(),
            avatar_rendered: None,
            avatar_selected_slots: std::collections::HashSet::new(),
            avatar_slot_selection: [usize::MAX; 29],
            avatar_loaded_parts: Vec::new(),
            avatar_equipment_input: String::new(),
            open_api_key: String::new(),
            openapi_name: String::new(),
            openapi_region: "KMS".into(),
            openapi_mode: crate::async_io::openapi::OpenApiMode::default(),
            openapi_status: String::new(),
            openapi_codes: Vec::new(),
            avatar_part_prisms: Default::default(),
            openapi_rx: None,
            avatar_body_skin: 2000,
            body_action: "stand1".into(),
            body_frame: 0,
            android_item: String::new(),
            action_frames: Vec::new(),
            action_delays: Vec::new(),
            action_frame: 0,
            action_auto_play: false,
            action_last_time: 0.0,
            body_frame_slots: Vec::new(),
            chara_stats: None,
            chara_potentials_input: String::new(),
            tooltip_for: None,
            last_save_dir: Mutex::new(None),
            inner_save: None,
            tooltip_bitmap: None,
            tooltip_texture: None,
            db2_rows: Vec::new(),
            db2_filter: String::new(),
            db2_status: "DB2 미로드".into(),
            db2_icons: Vec::new(),
            db2_item_rows: Vec::new(),
            db2_item_tab_rows: Vec::new(),
            db2_item_tab: String::new(),
            db2_map_rows: Vec::new(),
            db2_mob_rows: Vec::new(),
            db2_skill_rows: Vec::new(),
            db2_npc_rows: Vec::new(),
            db2_reactor_rows: Vec::new(),
            db2_music_rows: Vec::new(),
            db2_damage_skin_rows: Vec::new(),
            db2_viewer_open: false,
            db2_viewer_texture: None,
            db2_viewer_label: String::new(),
            db2_viewer_zoom: 1.0,
            db2_morph_rows: Vec::new(),
            db2_taming_mob_rows: Vec::new(),
            db2_character_rows: Vec::new(),
            prism_enabled: false,
            prism_color_type: 0,
            prism_hue: 0,
            prism_saturation: 100,
            prism_brightness: 100,
            prism_convert_pure_black: false,
            hair_mix_enabled: false,
            hair_mix_color: 0,
            hair_mix_opacity: 100,
            face_mix_enabled: false,
            face_mix_color: 0,
            face_mix_opacity: 100,
            effect_frame: 0,
            custom_origin_input: String::new(),
            effect_frames: Vec::new(),
            effect_delays: Vec::new(),
            effect_origins: Vec::new(),
            effect_origin: (0, 0),
            effect_auto_play: false,
            effect_last_time: 0.0,
            chair_frames: Vec::new(),
            chair_delays: Vec::new(),
            chair_frame: 0,
            chair_auto_play: false,
            chair_last_time: 0.0,
            chair_type: None,
            chair_event_point: None,
            chair_custom_fields: Vec::new(),
            chair_level: 200,
            chair_score: 0,
            chair_vote: 0,
            chair_bgm: String::new(),
            chair_pop: 0,
            chair_time: 0,
            chair_showcase_input: String::new(),
            chair_pet_input: String::new(),
            chair_pet_equip_input: String::new(),
            pet_animations: Vec::new(),
            pet_auto_play: false,
            ring_frames: Vec::new(),
            ring_delays: Vec::new(),
            ring_frame: 0,
            ring_auto_play: false,
            ring_last_time: 0.0,
            chair_name: String::new(),
            chair_job: String::new(),
            chair_gender: String::new(),
            chair_guild: String::new(),
            camera: Camera2D::new(512.0, 512.0),
            viewport_texture: None,
            viewport_owner: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
            viewport_assets_generation: 0,
            viewport_skill_generation: 0,
            viewport_recovering: false,
            viewport_retry_at: None,
            viewport_retries: 0,
            #[cfg(test)]
            viewport_fail_next_readback: false,
            viewport_dirty: true,
            viewport_map_dirty: true,
            viewport_cached_layers: Vec::new(),
            viewport_cached_has_back: false,
            viewport_size: (512, 512),
            viewport_dragging: false,
            viewport_last_pos: None,
            loading: false,
            load_rx: None,
            status: OPEN_A_FILE.into(),
            search: String::new(),
            tree_sort: None,
            tree_sort_cache: HashMap::new(),
        }
    }
}

impl AppState {
    /// 맵 그림의 크기(픽셀). 칸에 맞춰 바꾸며, 카메라가 보던 가운데는 그대로다.
    pub fn set_viewport_size(&mut self, size: (u32, u32)) {
        if self.viewport_size != size {
            self.viewport_size = size;
            self.camera.viewport_size = glam::vec2(size.0 as f32, size.1 as f32);
            self.viewport_dirty = true;
        }
    }

    /// 맵 그림(타일·오브젝트·배경·몹 등)을 갈아 끼운 뒤 부른다. 맵 렌더 장치가 맵 그림을 다시 살펴
    /// 크기나 픽셀이 바뀐 것만 올린다. 그림 버퍼를 제자리에서 고치지 말고 갈아 끼운 뒤 이것을 부른다.
    pub fn invalidate_viewport_assets(&mut self) {
        self.viewport_assets_generation += 1;
        self.reset_viewport_recovery();
    }

    /// 새 그림이 왔으니 렌더 장치 복구를 처음부터 다시 시도하게 한다.
    fn reset_viewport_recovery(&mut self) {
        self.viewport_recovering = false;
        self.viewport_retry_at = None;
        self.viewport_retries = 0;
    }

    /// 스킬 미리보기(`skill_view`)를 갈아 끼운 뒤 부른다. 스킬 그림만 다시 살핀다.
    pub fn invalidate_viewport_skill(&mut self) {
        self.viewport_skill_generation += 1;
        self.reset_viewport_recovery();
    }

    /// 다른 파일을 열거나 닫을 때 트리 보기 상태를 비운다.
    pub fn reset_tree_view(&mut self) {
        self.image_children.clear();
        self.pending_children.clear();
        self.failed_children.clear();
        self.expanded.clear();
        self.selected = None;
        self.dir_blocks.clear();
        self.history.clear();
    }

    /// 노드를 고르고 탐색 기록에 넣는다(`advTree3_AfterNodeSelect`).
    /// 지금 보이는 파일을 `parked` 로 옮기고 화면 상태를 비운다. 보이는 파일이 없으면 아무것도
    /// 하지 않는다. 옮긴 파일의 자리(연 순서)는 `at` 이다.
    fn park_active(&mut self, at: usize) {
        let (Some(path), Some(archive), Some(tree)) = (
            self.archive_path.take(),
            self.archive.take(),
            self.tree.take(),
        ) else {
            self.clear_active();
            return;
        };
        let parked = ParkedArchive {
            path,
            archive,
            tree,
            dir_blocks: std::mem::take(&mut self.dir_blocks),
            image_children: std::mem::take(&mut self.image_children),
            expanded: std::mem::take(&mut self.expanded),
            selected: self.selected.take(),
            history: std::mem::take(&mut self.history),
        };
        self.parked.insert(at.min(self.parked.len()), parked);
        self.clear_active();
    }

    /// 보이는 파일과 그 화면 상태를 비운다(`parked` 는 그대로).
    fn clear_active(&mut self) {
        self.tree = None;
        self.archive = None;
        self.archive_path = None;
        *self.shared_archive.lock().unwrap() = None;
        self.reset_tree_view();
        self.image_textures.clear();
        self.current_image_path = None;
        self.current_image_info = None;
    }

    /// 열린 파일들(연 순서). 보이는 파일은 `true`.
    pub fn open_files(&self) -> Vec<(std::path::PathBuf, bool)> {
        let mut files: Vec<(std::path::PathBuf, bool)> = self
            .parked
            .iter()
            .map(|p| (p.path.clone(), false))
            .collect();
        if let Some(path) = &self.archive_path {
            if self.tree.is_some() {
                files.insert(self.active_slot.min(files.len()), (path.clone(), true));
            }
        }
        files
    }

    /// 열린 파일의 트리와 디렉터리 블록 표(보이는 파일이든 옆에 둔 파일이든).
    pub fn file_tree(&self, path: &std::path::Path) -> Option<FileTree<'_>> {
        if self.archive_path.as_deref() == Some(path) {
            return Some(FileTree {
                tree: self.tree.as_ref()?,
                dir_blocks: &self.dir_blocks,
                archive: self.archive.as_ref()?,
            });
        }
        self.parked
            .iter()
            .find(|p| p.path == path)
            .map(|p| FileTree {
                tree: &p.tree,
                dir_blocks: &p.dir_blocks,
                archive: &p.archive,
            })
    }

    /// 보이거나 옆에 둔 파일로 열려 있는지.
    #[must_use]
    pub fn is_open(&self, path: &std::path::Path) -> bool {
        let shown = self.tree.is_some() && self.archive_path.as_deref() == Some(path);
        shown || self.parked.iter().any(|p| p.path == path)
    }

    /// 이미 열린 파일이면 그 파일을 보이게 하고 `true`.
    pub fn activate_path(&mut self, path: &std::path::Path) -> bool {
        if self.archive_path.as_deref() == Some(path) && self.tree.is_some() {
            return true;
        }
        let Some(i) = self.parked.iter().position(|p| p.path == path) else {
            return false;
        };
        if self.tree.is_none() {
            let target = self.parked.remove(i);
            self.clear_active();
            self.restore(target, i);
            return true;
        }
        // 연 순서 목록에서 고른 파일의 자리. 보이던 파일은 제 자리로 돌아간다.
        let slot = self.active_slot;
        let at = if i < slot { i } else { i + 1 };
        let target = self.parked.remove(i);
        self.park_active(if at < slot { slot - 1 } else { slot });
        self.restore(target, at);
        true
    }

    fn restore(&mut self, p: ParkedArchive, slot: usize) {
        *self.shared_archive.lock().unwrap() = Some(Arc::clone(&p.archive));
        self.archive = Some(p.archive);
        self.archive_path = Some(p.path);
        self.tree = Some(p.tree);
        self.dir_blocks = p.dir_blocks;
        self.image_children = p.image_children;
        self.expanded = p.expanded;
        self.selected = p.selected;
        self.history = p.history;
        self.active_slot = slot;
    }

    /// 새 파일을 열기 전에 보이던 파일을 옆으로 둔다. 새 파일은 맨 뒤 자리다.
    pub fn park_for_new_file(&mut self) {
        let slot = self.active_slot;
        self.return_to = self.tree.as_ref().and(self.archive_path.clone());
        self.park_active(slot);
        self.active_slot = self.parked.len();
    }

    /// 새 파일을 읽지 못했다: 그 자리를 치우고 그 전에 보이던 파일로 돌아간다.
    pub fn fail_new_file(&mut self) {
        self.clear_active();
        self.active_slot = 0;
        if let Some(prev) = self.return_to.take() {
            if let Some(i) = self.parked.iter().position(|p| p.path == prev) {
                let p = self.parked.remove(i);
                self.restore(p, i);
            }
        }
    }

    /// 새 파일을 다 읽었다.
    pub fn finish_new_file(&mut self) {
        self.return_to = None;
    }

    /// 보이는 파일을 닫고, 남은 파일이 있으면 그 자리의 파일을 보인다.
    pub fn close_active(&mut self) {
        // 닫는 아카이브의 정렬 순서는 다시 쓰지 않는다.
        if let Some(archive) = &self.archive {
            let id = Arc::as_ptr(archive) as usize;
            self.tree_sort_cache.retain(|key, _| key.0 != id);
        }
        let slot = self.active_slot;
        self.clear_active();
        if !self.parked.is_empty() {
            let i = slot.min(self.parked.len() - 1);
            let next = self.parked.remove(i);
            self.restore(next, i);
        } else {
            self.active_slot = 0;
        }
    }

    /// 열린 파일을 모두 닫는다(원본 `모두 닫기`).
    pub fn close_all(&mut self) {
        self.parked.clear();
        self.open_queue.clear();
        self.tree_sort_cache.clear();
        self.clear_active();
        self.active_slot = 0;
    }

    /// 트리 행과 같은 `/A/B` 꼴로 맞추고, 보이도록 상위 노드를 펼친다.
    /// Classic World 폴더를 메인 트리에 붙인다(이미 붙어 있던 것은 갈아 끼운다). 읽어 둔 Unity 줄은
    /// 버리고 맨 위 줄을 펼친다.
    pub fn open_unity_tree(&mut self, root: std::path::PathBuf) {
        self.forget_unity_rows();
        self.expanded.insert(crate::async_io::UNITY_ROOT.to_owned());
        self.unity_tree = Some(root);
    }

    /// 메인 트리에서 Classic World 폴더를 뗀다.
    pub fn close_unity_tree(&mut self) {
        self.forget_unity_rows();
        self.unity_tree = None;
        self.unity_reveal = None;
    }

    /// 읽어 둔 Unity 줄·펼침·고름을 버린다. 보이는 파일뿐 아니라 옆에 둔 파일의 화면 상태에도
    /// Unity 줄이 함께 들어가므로(`park_active`), 폴더를 갈아 끼우면 거기서도 지운다. 그러지
    /// 않으면 그 파일로 돌아갔을 때 옛 폴더의 자식이 새 폴더 밑에 되살아난다.
    fn forget_unity_rows(&mut self) {
        let prefix = crate::async_io::UNITY_ROOT;
        let stale = |path: &String| path == prefix || path.starts_with(&format!("{prefix}/"));
        self.image_children.retain(|path, _| !stale(path));
        self.pending_children.retain(|path| !stale(path));
        // 옛 폴더에서 읽지 못한 줄도 버린다. 남으면 새 폴더의 같은 줄을 읽지 않는다(#198).
        self.failed_children.retain(|path| !stale(path));
        self.expanded.retain(|path| !stale(path));
        if self.selected.as_ref().is_some_and(stale) {
            self.selected = None;
        }
        // 탐색 기록의 Unity 줄도 옛 폴더를 가리키므로 뺀다(WZ 기록은 그대로).
        self.history.retain(|path| !stale(path));
        self.unity_reveal = None;
        self.unity_paths = None;
        for parked in &mut self.parked {
            parked.image_children.retain(|path, _| !stale(path));
            parked.expanded.retain(|path| !stale(path));
            if parked.selected.as_ref().is_some_and(stale) {
                parked.selected = None;
            }
            parked.history.retain(|path| !stale(path));
        }
    }

    pub fn select_path(&mut self, path: String) {
        let path = if path.starts_with('/') {
            path
        } else {
            format!("/{path}")
        };
        for a in crate::async_io::ancestors(&path) {
            self.expanded.insert(a);
        }
        self.history.record(path.clone());
        self.selected = Some(path);
    }

    /// 저장 대화상자를 열 폴더: 마지막으로 저장한 폴더, 없으면 홈 폴더(#195). 지정하지 않으면
    /// 운영체제가 마지막에 파일을 연 폴더(게임 데이터 폴더일 수 있다)를 기본으로 잡는다.
    pub fn save_dir(&self) -> Option<std::path::PathBuf> {
        let last = self
            .last_save_dir
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        last.filter(|dir| dir.is_dir()).or_else(std::env::home_dir)
    }

    /// 저장한 파일의 폴더를 다음 저장 대화상자의 시작 폴더로 기억한다.
    pub fn remember_save_dir(&self, saved: &std::path::Path) {
        if let Some(dir) = saved.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            *self
                .last_save_dir
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(dir.to_path_buf());
        }
    }
}

#[cfg(test)]
mod open_files_tests {
    use super::*;

    /// `park_for_new_file` → 워커 → `poll_load_result` 를 흉내 낸다.
    fn load(state: &mut AppState, path: &std::path::Path) {
        let archive = Arc::new(WzArchive::open(path).unwrap());
        state.park_for_new_file();
        state.finish_new_file();
        state.tree = Some(archive.read_tree().unwrap());
        *state.shared_archive.lock().unwrap() = Some(Arc::clone(&archive));
        state.archive = Some(archive);
        state.archive_path = Some(path.to_path_buf());
    }

    fn names(state: &AppState) -> Vec<(String, bool)> {
        state
            .open_files()
            .into_iter()
            .map(|(p, active)| {
                (
                    p.file_name().unwrap().to_string_lossy().into_owned(),
                    active,
                )
            })
            .collect()
    }

    #[test]
    fn switching_keeps_order_and_each_files_view() {
        let dir = tempfile::tempdir().unwrap();
        let body = corpus_builder::canvas_img_body();
        let paths: Vec<_> = ["a.wz", "b.wz", "c.wz"]
            .iter()
            .map(|n| {
                let p = dir.path().join(n);
                std::fs::write(&p, corpus_builder::pkg1_with_images(&[("x.img", &body)])).unwrap();
                p
            })
            .collect();
        let mut state = AppState::default();
        for p in &paths {
            load(&mut state, p);
            state.select_path(format!(
                "/x.img/{}",
                p.file_name().unwrap().to_string_lossy()
            ));
        }
        let all = |active: usize| -> Vec<(String, bool)> {
            ["a.wz", "b.wz", "c.wz"]
                .iter()
                .enumerate()
                .map(|(i, n)| ((*n).to_owned(), i == active))
                .collect()
        };
        assert_eq!(names(&state), all(2));

        // 앞 파일을 고르면 보던 노드와 기록이 그대로 돌아온다.
        assert!(state.activate_path(&paths[0]));
        assert_eq!(names(&state), all(0));
        assert_eq!(state.selected.as_deref(), Some("/x.img/a.wz"));
        assert!(state.expanded.contains("/x.img"));
        assert_eq!(state.archive_path.as_deref(), Some(paths[0].as_path()));
        assert!(Arc::ptr_eq(
            state.archive.as_ref().unwrap(),
            state.shared_archive.lock().unwrap().as_ref().unwrap()
        ));
        assert!(state.activate_path(&paths[1]));
        assert_eq!(names(&state), all(1));
        assert_eq!(state.selected.as_deref(), Some("/x.img/b.wz"));
        assert!(state.activate_path(&paths[1]));
        assert!(!state.activate_path(&dir.path().join("none.wz")));

        // 새 파일을 읽지 못하면 그 전에 보던 파일로 돌아간다(옆 파일이 아니다).
        assert!(state.activate_path(&paths[0]));
        state.park_for_new_file();
        state.archive_path = Some(dir.path().join("broken.wz"));
        state.fail_new_file();
        assert_eq!(names(&state), all(0));
        assert_eq!(state.selected.as_deref(), Some("/x.img/a.wz"));
        assert!(state.activate_path(&paths[1]));

        // 닫으면 그 자리의 파일이 보인다.
        state.close_active();
        assert_eq!(
            names(&state),
            vec![("a.wz".into(), false), ("c.wz".into(), true)]
        );
        assert_eq!(state.selected.as_deref(), Some("/x.img/c.wz"));
        state.close_all();
        assert!(state.open_files().is_empty());
        assert!(state.tree.is_none() && state.shared_archive.lock().unwrap().is_none());
    }

    #[test]
    fn replacing_the_unity_folder_forgets_rows_kept_with_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let body = corpus_builder::canvas_img_body();
        let paths: Vec<_> = ["a.wz", "b.wz"]
            .iter()
            .map(|n| {
                let p = dir.path().join(n);
                std::fs::write(&p, corpus_builder::pkg1_with_images(&[("x.img", &body)])).unwrap();
                p
            })
            .collect();
        let mut state = AppState::default();
        load(&mut state, &paths[0]);
        // 파일 a 를 보는 동안 옛 폴더의 Unity 줄을 읽고 골랐다.
        state.open_unity_tree(dir.path().join("old"));
        let row = format!("{}/Character", crate::async_io::UNITY_ROOT);
        state.image_children.insert(row.clone(), Vec::new());
        state.expanded.insert(row.clone());
        state.select_path(row.clone());
        // 파일 b 로 옮긴 뒤(a 의 화면 상태는 옆에 둔다) 다른 폴더를 붙이고 a 로 돌아온다.
        load(&mut state, &paths[1]);
        state.open_unity_tree(dir.path().join("new"));
        assert!(state.activate_path(&paths[0]));
        assert!(!state.image_children.contains_key(&row));
        assert!(!state.expanded.contains(&row));
        assert_eq!(state.selected, None);
        // a 의 탐색 기록에서도 옛 폴더 줄은 빠지고, WZ 기록은 남는다.
        assert!(!state.history.items().iter().any(|p| **p == row));
        state.select_path("/x.img".into());
        assert!(state.history.items().iter().any(|p| *p == "/x.img"));
    }

    /// 옛 폴더의 맨 위 목록을 읽지 못한 뒤 폴더를 바꾸면 새 폴더는 다시 읽는다(#198). WZ 줄의
    /// 실패는 그대로 둔다.
    #[test]
    fn replacing_the_unity_folder_forgets_failed_rows() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState::default();
        state.open_unity_tree(dir.path().join("broken"));
        let top = crate::async_io::UNITY_ROOT.to_owned();
        let child = format!("{top}/Character");
        state.failed_children.insert(top.clone());
        state.failed_children.insert(child.clone());
        state.failed_children.insert("/x.img".into());
        state.open_unity_tree(dir.path().join("good"));
        assert!(!state.failed_children.contains(&top));
        assert!(!state.failed_children.contains(&child));
        assert!(state.failed_children.contains("/x.img"));
    }
}
