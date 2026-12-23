//! 원본 `Classic/*`·`Images/UnityImageIndex`: Classic World 클라이언트 폴더를 열어
//! 번들을 모으고, 에셋 경로별 위치·소리·이미지 색인을 만든다(#151).

pub mod assets;
pub mod catalog;
pub mod client_info;
pub mod compare;
pub mod image_index;
pub mod json;
pub mod prefab;
pub mod renderer;
pub mod sound;
pub mod source;
pub mod wzss;

/// 번들 안 오브젝트 하나의 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntryLocation {
    pub bundle_index: usize,
    pub node_index: usize,
    /// 노드 시작 기준 오브젝트 위치(dataOffset + byteStart).
    pub absolute_offset: u64,
    pub byte_size: u32,
    pub class_id: i32,
}

/// 원본 `UnityCanvas.PreferredRegions`: 지역판이 여럿이면 이 순서로 고른다.
pub const PREFERRED_REGIONS: [&str; 5] = ["Common", "CN", "TW", "JP", "KR"];

/// 원본 `UnityCanvas.GetRegionPriority`.
pub fn region_priority(region: &str) -> usize {
    PREFERRED_REGIONS
        .iter()
        .position(|r| r.eq_ignore_ascii_case(region))
        .unwrap_or(PREFERRED_REGIONS.len())
}

pub use catalog::{BundleMeta, Catalog, PrefabEntry};
pub use client_info::ClientInfo;
pub use image_index::{ImageIndex, SetSpriteEntry, SheetEntry};
pub use sound::{SoundGroup, SoundIndex};
pub use source::{ClassicSource, ListEntry, SoundClip};
