//! 월드맵 (`Map/WorldMap/<name>.img`) 파싱/표시 모델.
//!
//! 원본 `UIWorldMap` 의 데이터 모델(`WorldMapInfo`, `MapSpot`, `MapLink`,
//! `QuestLimitInfo`, `FogInfo`, `TextureItem`)을 옮긴다. WinForms/EmptyKeys
//! 컨트롤은 포팅 대상이 아니므로 여기서는 **데이터**만 다룬다.
//!
//! 좌표 계산은 [`wz_db::map_ui`] 의 순수 함수가 맡는다.

use std::collections::BTreeMap;

/// `TextureItem` — 텍스처 + 원점 + z.
#[derive(Debug, Clone, Default)]
pub struct WorldMapTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// `origin` 벡터 (없으면 0,0).
    pub origin: (i32, i32),
    /// `z` (정렬용).
    pub z: i32,
}

impl WorldMapTexture {
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// `MapList` 의 스팟 하나.
#[derive(Debug, Clone, Default)]
pub struct WorldMapSpot {
    pub x: f32,
    pub y: f32,
    /// `spot` 벡터가 없고 `x`/`y` 로 저장된 pre-BB 포맷.
    pub is_prebb: bool,
    pub spot_type: i32,
    pub title: Option<String>,
    pub desc: Option<String>,
    /// `noToolTip` 이 설정된 스팟은 툴팁을 띄우지 않는다.
    pub no_tooltip: bool,
    pub map_nos: Vec<i32>,
    /// 마우스를 올리면 그리는 경로 이미지.
    pub path: Option<WorldMapTexture>,
}

/// `MapLink` — 다른 월드맵으로 이동하는 링크.
#[derive(Debug, Clone, Default)]
pub struct WorldMapLink {
    #[allow(dead_code)]
    pub index: i32,
    pub tooltip: Option<String>,
    pub desc: Option<String>,
    pub link_map: Option<String>,
    pub link_img: Option<WorldMapTexture>,
}

/// `QuestLimitInfo`.
#[derive(Debug, Clone, Default)]
pub struct WorldMapQuest {
    pub name: String,
    pub base: Option<WorldMapTexture>,
    pub open_maps: Vec<i32>,
    pub close_maps: Vec<i32>,
    pub is_default: bool,
    pub quest: i32,
    pub state: i32,
    /// 닫힌 스팟에 쓸 이미지 타입 (`closeMapImageType`).
    pub close_map_image_type: Option<i32>,
}

/// `FogInfo`.
#[derive(Debug, Clone, Default)]
pub struct WorldMapFog {
    pub name: String,
    /// `origin.Y -= 20`, `z = 255` 를 적용한 이미지.
    pub image: Option<WorldMapTexture>,
    pub quest: i32,
    pub state: i32,
}

impl WorldMapQuest {
    /// GUI 선택 항목 라벨 (C# ComboBox 표시와 동일한 필드 구성).
    pub fn selector_label(&self) -> String {
        format!(
            "{} (open {}, close {}, q{}/s{}, default {})",
            self.name,
            self.open_maps.len(),
            self.close_maps.len(),
            self.quest,
            self.state,
            self.is_default
        )
    }
}

impl WorldMapFog {
    pub fn selector_label(&self) -> String {
        format!("{} (q{}/s{})", self.name, self.quest, self.state)
    }
}

/// 월드맵 하나의 표시 데이터.
#[derive(Debug, Clone, Default)]
pub struct WorldMapView {
    pub name: String,
    pub display_name: String,
    /// `info/parentMap` — 뒤로 가기/중첩 깊이 계산에 쓴다.
    pub parent_map: Option<String>,
    pub base: Option<WorldMapTexture>,
    pub spots: Vec<WorldMapSpot>,
    pub links: Vec<WorldMapLink>,
    pub quests: Vec<WorldMapQuest>,
    pub fogs: Vec<WorldMapFog>,
    /// `Map/MapHelper.img/worldMap/mapImage/<type>` — 스팟 타입별 아이콘.
    pub map_images: BTreeMap<i32, WorldMapTexture>,
    /// `Map/MapHelper.img/worldMap/curPos/0` — 현재 위치 마커.
    pub cur_pos: Option<WorldMapTexture>,
    /// `UI/UIWindow2.img/WorldMap/Border/0` — 창 배경(#114). 맵 영역은 그 안 `(7, 44)`.
    pub border: Option<WorldMapTexture>,
}

impl WorldMapView {
    /// `QuestLimit` 을 순수 상태 계산용 규칙으로 변환한다.
    pub fn quest_rules(&self) -> Vec<wz_db::QuestLimitRule> {
        self.quests
            .iter()
            .map(|quest| wz_db::QuestLimitRule {
                open_maps: quest
                    .open_maps
                    .iter()
                    .filter_map(|index| usize::try_from(*index).ok())
                    .collect(),
                close_maps: quest
                    .close_maps
                    .iter()
                    .filter_map(|index| usize::try_from(*index).ok())
                    .collect(),
                is_default: quest.is_default,
                close_map_image_type: quest.close_map_image_type,
                has_base_img: quest.base.is_some(),
            })
            .collect()
    }

    pub fn spot_map_nos(&self) -> Vec<Vec<i32>> {
        self.spots.iter().map(|spot| spot.map_nos.clone()).collect()
    }
}

/// `WorldMap` 디렉터리의 이미지 이름 목록.
pub fn list_worldmaps(root: &std::path::Path) -> Vec<String> {
    let base = root.join("Map").join("WorldMap");
    let mut names = Vec::new();
    for entry in std::fs::read_dir(base).ok().into_iter().flatten().flatten() {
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
        for entry in &tree.root.entries {
            if entry.node_type == 4 {
                if let Some(name) = &entry.name {
                    if let Some(name) = name.strip_suffix(".img") {
                        // `BaseImg` 이 없는 이미지(예: `SearchExcept.img`)는
                        // UIWorldMap 이 `continue` 로 건너뛴다.
                        if name == "SearchExcept" {
                            continue;
                        }
                        names.push(name.to_string());
                    }
                }
            }
        }
    }
    names.sort();
    names.dedup();
    names
}
