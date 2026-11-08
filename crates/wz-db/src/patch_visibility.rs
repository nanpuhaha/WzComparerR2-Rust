//! `PatchVisibility.cs` + `Patches/RenderObjectType.cs` 포트.
//!
//! 원본은 "무엇을 그릴지" 토글 상태만 들고 있는 순수 컨테이너다. 렌더러/UI
//! 의존이 없어 그대로 옮길 수 있다.
//!
//! # 원본 의미론
//!
//! - [`PatchVisibility::new`] 는 **13개 오브젝트 타입을 전부 표시**로 초기화한다.
//!   `IsVisible` 은 사전에 없는 타입에 대해 `false` 지만, 생성자가 모두
//!   채우므로 실제로는 항상 존재한다.
//! - 태그는 `SortedDictionary` (정렬된 사전) 이다. 값이 없으면
//!   [`PatchVisibility::default_tag_visible`] 을 따른다 (기본 `true`).
//! - 퀘스트 표시는 `-1` = "상태 무관", 그 밖에는 **정확히 같은 상태**일 때만
//!   표시한다. 사전에 없으면 `IsQuestVisible` = `true`,
//!   `IsQuestVisibleExact` = `false` 로 **서로 다르다**.
//! - `questex` 는 `(questID, qkey)` 튜플 키를 쓴다.

use std::collections::{BTreeMap, HashMap};

/// `Patches/RenderObjectType.cs` — 값(1..13)이 원본 enum 과 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i32)]
pub enum RenderObjectType {
    Back = 1,
    Reactor = 2,
    Obj = 3,
    Tile = 4,
    Npc = 5,
    Mob = 6,
    Foothold = 7,
    LadderRope = 8,
    Portal = 9,
    Front = 10,
    NpcName = 11,
    MobName = 12,
    Effect = 13,
}

impl RenderObjectType {
    /// `Enum.GetValues` 순서 그대로.
    pub const ALL: [Self; 13] = [
        Self::Back,
        Self::Reactor,
        Self::Obj,
        Self::Tile,
        Self::Npc,
        Self::Mob,
        Self::Foothold,
        Self::LadderRope,
        Self::Portal,
        Self::Front,
        Self::NpcName,
        Self::MobName,
        Self::Effect,
    ];

    /// 원본 enum 의 정수 값.
    pub fn value(self) -> i32 {
        self as i32
    }

    /// 원본 이름 (`ToString`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Back => "Back",
            Self::Reactor => "Reactor",
            Self::Obj => "Obj",
            Self::Tile => "Tile",
            Self::Npc => "Npc",
            Self::Mob => "Mob",
            Self::Foothold => "Foothold",
            Self::LadderRope => "LadderRope",
            Self::Portal => "Portal",
            Self::Front => "Front",
            Self::NpcName => "NpcName",
            Self::MobName => "MobName",
            Self::Effect => "Effect",
        }
    }

    /// 정수 값으로 찾기 (원본 enum 범위 밖이면 `None`).
    pub fn from_value(value: i32) -> Option<Self> {
        Self::ALL.iter().copied().find(|t| t.value() == value)
    }
}

/// `WzComparerR2.MapRender.PatchVisibility`.
#[derive(Debug, Clone, PartialEq)]
pub struct PatchVisibility {
    dict_visible: HashMap<RenderObjectType, bool>,
    tags_visible: BTreeMap<String, bool>,
    quest_visible: HashMap<i32, i32>,
    questex_visible: HashMap<(i32, String), i32>,

    // ── 생성자에서 초기화되는 플래그 ──
    pub portal_in_edit_mode: bool,
    pub default_tag_visible: bool,
    pub illuminant_cluster_visible: bool,
    pub spring_portal_path_visible: bool,
    pub portal_range_visible: bool,
    pub obstacle_area_visible: bool,
    pub mob_hitbox_visible: bool,
    pub capture_rect_visible: bool,

    // ── 자동 속성 (생성자 초기화 없음 → false) ──
    pub sky_whale_visible: bool,
    pub illuminant_cluster_path_visible: bool,
}

impl Default for PatchVisibility {
    fn default() -> Self {
        let mut dict_visible = HashMap::with_capacity(RenderObjectType::ALL.len());
        for ty in RenderObjectType::ALL {
            dict_visible.insert(ty, true);
        }
        Self {
            dict_visible,
            tags_visible: BTreeMap::new(),
            quest_visible: HashMap::new(),
            questex_visible: HashMap::new(),
            portal_in_edit_mode: false,
            default_tag_visible: true,
            illuminant_cluster_visible: true,
            spring_portal_path_visible: true,
            portal_range_visible: true,
            obstacle_area_visible: true,
            mob_hitbox_visible: true,
            capture_rect_visible: true,
            sky_whale_visible: false,
            illuminant_cluster_path_visible: false,
        }
    }
}

impl PatchVisibility {
    pub fn new() -> Self {
        Self::default()
    }

    /// `PatchVisibility.IsVisible(RenderObjectType)`.
    pub fn is_visible(&self, ty: RenderObjectType) -> bool {
        self.dict_visible.get(&ty).copied().unwrap_or(false)
    }

    /// `PatchVisibility.SetVisible(RenderObjectType, bool)`.
    pub fn set_visible(&mut self, ty: RenderObjectType, visible: bool) {
        self.dict_visible.insert(ty, visible);
    }

    /// `TagsVisible` — 정렬된 (태그, 표시) 사전.
    pub fn tags_visible(&self) -> &BTreeMap<String, bool> {
        &self.tags_visible
    }

    /// `IsTagVisible(tag)`.
    pub fn is_tag_visible(&self, tag: &str) -> bool {
        self.tags_visible
            .get(tag)
            .copied()
            .unwrap_or(self.default_tag_visible)
    }

    /// `SetTagVisible(tag, bool)`.
    pub fn set_tag_visible(&mut self, tag: impl Into<String>, visible: bool) {
        self.tags_visible.insert(tag.into(), visible);
    }

    /// `ResetTagVisible()` — 전체 초기화.
    pub fn reset_tag_visible(&mut self) {
        self.tags_visible.clear();
    }

    /// `ResetTagVisible(string[])` — 지정한 태그만 제거.
    pub fn reset_tag_visible_for(&mut self, tags: &[&str]) {
        for tag in tags {
            self.tags_visible.remove(*tag);
        }
    }

    /// `IsQuestVisible(int, int)` — 사전에 없으면 표시.
    pub fn is_quest_visible(&self, quest_id: i32, quest_state: i32) -> bool {
        match self.quest_visible.get(&quest_id) {
            None => true,
            Some(&visible) => visible == -1 || visible == quest_state,
        }
    }

    /// `IsQuestVisibleExact(int, int)` — 사전에 없으면 **숨김**.
    pub fn is_quest_visible_exact(&self, quest_id: i32, quest_state: i32) -> bool {
        match self.quest_visible.get(&quest_id) {
            None => false,
            Some(&visible) => visible == quest_state,
        }
    }

    /// `SetQuestVisible(int, int)`.
    pub fn set_quest_visible(&mut self, quest_id: i32, quest_state: i32) {
        self.quest_visible.insert(quest_id, quest_state);
    }

    /// `IsQuestVisible(int, string, int)`.
    pub fn is_quest_ex_visible(&self, quest_id: i32, qkey: &str, quest_state: i32) -> bool {
        match self.questex_visible.get(&(quest_id, qkey.to_owned())) {
            None => true,
            Some(&visible) => visible == -1 || visible == quest_state,
        }
    }

    /// `IsQuestVisibleExact(int, string, int)`.
    pub fn is_quest_ex_visible_exact(&self, quest_id: i32, qkey: &str, quest_state: i32) -> bool {
        match self.questex_visible.get(&(quest_id, qkey.to_owned())) {
            None => false,
            Some(&visible) => visible == quest_state,
        }
    }

    /// `SetQuestVisible(int, string, int)`.
    pub fn set_quest_ex_visible(
        &mut self,
        quest_id: i32,
        qkey: impl Into<String>,
        quest_state: i32,
    ) {
        self.questex_visible
            .insert((quest_id, qkey.into()), quest_state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_types_visible_by_default() {
        let visibility = PatchVisibility::new();
        for ty in RenderObjectType::ALL {
            assert!(visibility.is_visible(ty), "{}", ty.name());
        }
    }

    #[test]
    fn flags_match_ctor_defaults() {
        let v = PatchVisibility::new();
        assert!(v.default_tag_visible);
        assert!(v.illuminant_cluster_visible);
        assert!(v.spring_portal_path_visible);
        assert!(v.portal_range_visible);
        assert!(v.obstacle_area_visible);
        assert!(v.mob_hitbox_visible);
        assert!(v.capture_rect_visible);
        assert!(!v.portal_in_edit_mode);
        assert!(!v.sky_whale_visible);
        assert!(!v.illuminant_cluster_path_visible);
    }

    #[test]
    fn tags_fall_back_to_default() {
        let mut v = PatchVisibility::new();
        assert!(v.is_tag_visible("unknown"));
        v.default_tag_visible = false;
        assert!(!v.is_tag_visible("unknown"));
        v.set_tag_visible("quest", true);
        assert!(v.is_tag_visible("quest"));
        v.reset_tag_visible_for(&["quest", "missing"]);
        assert!(!v.is_tag_visible("quest"));
        v.set_tag_visible("a", true);
        v.set_tag_visible("b", false);
        assert_eq!(v.tags_visible().len(), 2);
        v.reset_tag_visible();
        assert!(v.tags_visible().is_empty());
    }

    #[test]
    fn quest_visibility_semantics() {
        let mut v = PatchVisibility::new();
        // 사전에 없을 때 두 API 가 다르다.
        assert!(v.is_quest_visible(100, 1));
        assert!(!v.is_quest_visible_exact(100, 1));

        v.set_quest_visible(100, -1);
        assert!(v.is_quest_visible(100, 0));
        assert!(v.is_quest_visible(100, 7));
        assert!(!v.is_quest_visible_exact(100, 0));

        v.set_quest_visible(100, 3);
        assert!(v.is_quest_visible(100, 3));
        assert!(!v.is_quest_visible(100, 4));
        assert!(v.is_quest_visible_exact(100, 3));
    }

    #[test]
    fn quest_ex_visibility_is_keyed_by_id_and_qkey() {
        let mut v = PatchVisibility::new();
        assert!(v.is_quest_ex_visible(1, "a", 2));
        assert!(!v.is_quest_ex_visible_exact(1, "a", 2));
        v.set_quest_ex_visible(1, "a", -1);
        assert!(v.is_quest_ex_visible(1, "a", 5));
        // 다른 qkey 는 별개다.
        assert!(v.is_quest_ex_visible(1, "b", 5));
        v.set_quest_ex_visible(1, "a", 5);
        assert!(v.is_quest_ex_visible_exact(1, "a", 5));
        assert!(!v.is_quest_ex_visible_exact(1, "b", 5));
    }

    #[test]
    fn enum_values_match_original() {
        assert_eq!(RenderObjectType::Back.value(), 1);
        assert_eq!(RenderObjectType::Effect.value(), 13);
        assert_eq!(
            RenderObjectType::from_value(4),
            Some(RenderObjectType::Tile)
        );
        assert_eq!(RenderObjectType::from_value(14), None);
        assert_eq!(RenderObjectType::Portal.name(), "Portal");
    }
}
