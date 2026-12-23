//! 원본 `EasyComparer` 의 툴팁 ID 모으기(#174).
//!
//! 원본은 이미지 비교(`CompareImg`)와 더해진·빠진 이미지 펼치기(`OutputImg`)의 행마다 노드의
//! `FullPathToFile`(`Mob\0100100.img\info\level` 처럼 `\` 로 나눈 경로)을 정규식에 맞춰 스킬·아이템·
//! 장비·맵·몬스터·NPC·퀘스트·업적 ID 를 모은 뒤, 마지막에 그 ID 의 새·옛 툴팁 그림을 저장한다
//! (`SaveTooltips`). 여기서는 ID 와 원본의 꼬리표(`DiffSkillTags`·`DiffMobTags`)·바뀐 동작
//! (`ChangedActions`)까지 모은다. 정규식과 순서는 `EasyComparer.TooltipRegex.cs`·`GetSkillID` …
//! `GetAchvID` 그대로다.
//!
//! - WZ: 원본처럼 이미지 이름(`imgName`, 이미지의 `FullPathToFile`) 앞부분으로 종류를 거른다.
//! - Unity(`CollectUnityTooltipIDs`): 거르지 않고, `String` 정규식 앞에 새·옛 쪽의 언어 폴더를 붙인다.
//!
//! 원본에 있지만 아직 하지 않는 것: 월드 아카이브(`EnableWorldArchive`, 형제 `id` 마디의 값을 읽는다),
//! 캐시 상품 가격 비교(`CompareCommodities`, `Etc/Commodity.img` 전체를 읽는다).

use std::collections::HashMap;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use regex::{Captures, Regex};
use wz_db::NodeValue;

use crate::EasyValue;

/// 모을 툴팁 종류(원본 `OutputSkillTooltip` …).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TooltipKinds {
    pub skill: bool,
    pub item: bool,
    pub gear: bool,
    pub map: bool,
    pub mob: bool,
    pub npc: bool,
    pub quest: bool,
    pub achievement: bool,
}

impl TooltipKinds {
    /// 모든 종류.
    pub const ALL: Self = Self {
        skill: true,
        item: true,
        gear: true,
        map: true,
        mob: true,
        npc: true,
        quest: true,
        achievement: true,
    };

    /// `String` 정규식을 쓰는 종류(스킬·아이템·장비·맵·몬스터·NPC)가 있는지.
    #[must_use]
    pub fn uses_strings(&self) -> bool {
        self.skill || self.item || self.gear || self.map || self.mob || self.npc
    }

    /// 하나라도 켜졌는지.
    #[must_use]
    pub fn any(&self) -> bool {
        self.skill
            || self.item
            || self.gear
            || self.map
            || self.mob
            || self.npc
            || self.quest
            || self.achievement
    }
}

/// 새·옛 쪽 한 쌍. 순서를 이름으로 고정한다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewOld<T> {
    pub new: T,
    pub old: T,
}

impl<T> NewOld<T> {
    /// 수집기 안에서 쓰는 순서(`0` 새, `1` 옛).
    fn into_array(self) -> [T; 2] {
        [self.new, self.old]
    }
}

/// 툴팁 ID 모으기 설정(원본 `OutputTooltips` 와 종류별 선택).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TooltipOptions {
    pub kinds: TooltipKinds,
    /// Unity 보고서면 새·옛 쪽 `String` 아래 언어 폴더(원본 `GetUnityTooltipLanguage`). 언어가 없거나
    /// `기본` 이면 `String\` 바로 아래를 본다. WZ 보고서는 `None`.
    pub unity_languages: Option<NewOld<Option<String>>>,
    /// WZ 파일 하나의 논리 경로 위쪽(`Map/Map/Map1/Map1_000.wz` 면 `["Map", "Map"]`). 행 경로는
    /// 파일 이름(`Map1`)에서 시작하므로 이것을 앞에 붙여 원본 Base 비교의 경로(`Map\Map\Map1\…`)로
    /// 맞춘다. 최상위 타입 파일(`String_000.wz`)이나 예전 배치(`Map.wz`)면 비어 있다. 두 파일이
    /// 다른 배치에 있을 수 있어 새·옛 쪽마다 따로 둔다.
    pub wz_parents: NewOld<Vec<String>>,
}

/// 원본 `List<int>` 처럼 처음 본 순서를 지키는 ID 목록.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdList {
    ids: Vec<i32>,
    seen: BTreeSet<i32>,
}

impl IdList {
    fn add(&mut self, id: i32) -> bool {
        if self.seen.insert(id) {
            self.ids.push(id);
            true
        } else {
            false
        }
    }

    /// 처음 본 순서.
    #[must_use]
    pub fn ids(&self) -> &[i32] {
        &self.ids
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.ids.len()
    }
}

/// 모은 툴팁 ID.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TooltipIds {
    pub skill: IdList,
    pub item: IdList,
    pub gear: IdList,
    pub map: IdList,
    pub mob: IdList,
    pub npc: IdList,
    pub quest: IdList,
    pub achievement: IdList,
    /// 원본 `DiffSkillTags`: 스킬마다 바뀐 꼬리표(`common` 아래 이름, `attackInfo/…`, 동작 이름).
    pub skill_tags: BTreeMap<i32, BTreeSet<String>>,
    /// 원본 `DiffMobTags`: 몬스터마다 바뀐 `info` 아래 이름.
    pub mob_tags: BTreeMap<i32, BTreeSet<String>>,
    /// 원본 `ChangedActions` 의 열쇠: 딜레이가 바뀐 `Character\00002000.img` 동작. 저장할 때 이 동작을
    /// 쓰는 스킬을 더한다(`UpdateActionChanges`).
    pub changed_actions: BTreeSet<String>,
}

impl TooltipIds {
    /// 다른 보고서 페이지에서 모은 것을 뒤에 붙인다(처음 본 순서를 지킨다).
    pub fn extend(&mut self, other: TooltipIds) {
        for (mine, theirs) in [
            (&mut self.skill, other.skill),
            (&mut self.item, other.item),
            (&mut self.gear, other.gear),
            (&mut self.map, other.map),
            (&mut self.mob, other.mob),
            (&mut self.npc, other.npc),
            (&mut self.quest, other.quest),
            (&mut self.achievement, other.achievement),
        ] {
            for id in theirs.ids {
                mine.add(id);
            }
        }
        for (tags, theirs) in [
            (&mut self.skill_tags, other.skill_tags),
            (&mut self.mob_tags, other.mob_tags),
        ] {
            for (id, set) in theirs {
                tags.entry(id).or_default().extend(set);
            }
        }
        self.changed_actions.extend(other.changed_actions);
    }

    /// 모은 ID 가 하나도 없는지(동작 포함).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.skill.is_empty()
            && self.item.is_empty()
            && self.gear.is_empty()
            && self.map.is_empty()
            && self.mob.is_empty()
            && self.npc.is_empty()
            && self.quest.is_empty()
            && self.achievement.is_empty()
            && self.changed_actions.is_empty()
    }
}

/// 원본 정규식 하나. 모두 고정 문자열(Unity 언어는 `regex::escape`)이라 만들기가 실패하지 않는다는
/// 것은 시험(`every_pattern_compiles`)이 지킨다. 그래도 실패하면 아무것도 맞추지 않는다.
#[derive(Debug, Clone)]
struct Pattern(Option<Regex>);

impl Pattern {
    fn captures<'h>(&self, haystack: &'h str) -> Option<Captures<'h>> {
        self.0.as_ref()?.captures(haystack)
    }
}

fn re(pattern: &str) -> Pattern {
    Pattern(Regex::new(pattern).ok())
}

macro_rules! fixed {
    ($name:ident, $pattern:literal) => {
        fn $name() -> &'static Pattern {
            static RE: OnceLock<Pattern> = OnceLock::new();
            RE.get_or_init(|| re($pattern))
        }
    };
}

// `EasyComparer.TooltipRegex.cs` 그대로(점은 원본처럼 아무 글자).
fixed!(
    action_delay,
    r"^Character\\00002000.img\\([^\\]+)\\\d+\\delay"
);
fixed!(
    skill_attack_info,
    r"^Skill\d*\\\d+.img\\skill\\(\d+)\\common\\attackInfo\\(\d+)\\(.+)"
);
fixed!(
    skill_common,
    r"^Skill\d*\\\d+.img\\skill\\(\d+)\\(common|masterLevel|combatOrders|action|isPetAutoBuff|isSequenceOn|BGM|blockInBossFieldset).*"
);
fixed!(skill_entry, r"^Skill\d*\\\d+.img\\skill\\(\d+)$");
fixed!(
    skill_icon,
    r"^Skill\\_Canvas\\\d+.img\\skill\\(\d+)\\(icon)$"
);
fixed!(
    skill_level,
    r"^Skill\d*\\\d+.img\\skill\\(\d+)\\level\\\d+\\.*"
);
fixed!(
    item_entry,
    r"^Item\\(?:Cash|Consume|Etc|Install)\\\d+.img\\(\d+)$"
);
fixed!(
    item_icon,
    r"^Item\\(?:Cash|Consume|Etc|Install)\\_Canvas\\\d+.img\\(\d+)\\info\\(icon)$"
);
fixed!(pet_entry, r"^Item\\(?:Pet)\\(\d+).img$");
fixed!(
    pet_icon,
    r"^Item\\(?:Pet)\\_Canvas\\(\d+).img\\info\\(icon)$"
);
fixed!(gear_entry, r"^Character\\.+?\\(\d+).img$");
fixed!(
    gear_icon,
    r"^Character\\.+?\\_Canvas\\(\d+).img\\info\\(icon)$"
);
fixed!(map_entry, r"^Map\\Map\\Map\d\\(\d+).img$");
fixed!(
    map_icon,
    r"^Map\\Map\\Map\d\\_Canvas\\(\d+).img\\miniMap\\(canvas)$"
);
fixed!(
    map_info,
    r"^Map\\Map\\Map\d\\(\d+).img\\info\\(barrier|barrierArc|barrierAut).*"
);
fixed!(map_location, r"^Etc\\MapObjectInfo.img\\(\d+)\\.*");
fixed!(mob_entry, r"^Mob\\(\d+).img$");
fixed!(mob_info, r"^Mob\\(\d+).img\\info\\([^\\]+)$");
fixed!(mob_location, r"^Etc\\MobLocation.img\\(\d+)\\.*");
fixed!(npc_entry, r"^Npc\\(\d+).img$");
fixed!(npc_location, r"^Etc\\NpcLocation.img\\(\d+)\\.*[^\\]$");
fixed!(quest_data_entry, r"^Quest\\QuestData\\(\d+).img$");
fixed!(quest_info_entry, r"^Quest\\QuestInfo.img\\(\d+)$");
fixed!(
    achievement_entry,
    r"^Etc\\Achievement\\AchievementData\\(\d+).img$"
);
fixed!(
    achievement_info,
    r"^Etc\\Achievement\\AchievementData\\(\d+).img\\info\\(name|desc|difficulty|score|mainCategory).*$"
);
fixed!(
    achievement_mission,
    r"^Etc\\Achievement\\AchievementData\\(\d+).img\\mission\\\d+\\(name).*$"
);
fixed!(
    achievement_reward,
    r"^Etc\\Achievement\\AchievementData\\(\d+).img\\reward\\0\\(desc).*$"
);

/// 원본 `TooltipStringRegexes`: `String` 이미지의 정규식. Unity 는 언어 폴더를 붙인다.
#[derive(Debug, Clone)]
struct StringRegexes {
    skill: Pattern,
    item: Pattern,
    gear: Pattern,
    map: Pattern,
    mob: Pattern,
    npc: Pattern,
}

impl StringRegexes {
    /// 같은 정규식이 되는 설정이면 한 번 만든 것을 나눠 쓴다. 열쇠는 [`Self::new`] 가 실제로 쓰는
    /// 것만 남긴다: WZ 면 언어를 보지 않고, 빈 언어·`기본` 은 언어 없음, 언어는 대소문자를 가리지
    /// 않는다(`(?i:…)`). 정규식은 잠그지 않고 만들며, 열쇠가 너무 많으면 더 넣지 않는다.
    fn shared(unity: bool, language: Option<&str>) -> Arc<Self> {
        const MAX_ENTRIES: usize = 64;
        type Cache = HashMap<(bool, Option<String>), Arc<StringRegexes>>;
        static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
        let language = language.filter(|l| unity && !l.trim().is_empty() && *l != "기본");
        // ASCII 만 접는다(`KR`·`kr` 은 같고, `İ` 처럼 소문자로 바꾸면 다른 글자와 겹치는 것은 따로).
        let key = (unity, language.map(str::to_ascii_lowercase));
        let lock = || {
            CACHE
                .get_or_init(Mutex::default)
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        if let Some(found) = lock().get(&key) {
            return Arc::clone(found);
        }
        let built = Arc::new(Self::new(unity, language));
        let mut cache = lock();
        if let Some(found) = cache.get(&key) {
            return Arc::clone(found);
        }
        if cache.len() < MAX_ENTRIES {
            cache.insert(key, Arc::clone(&built));
        }
        built
    }

    /// 아무것도 맞추지 않는 정규식(문자열 정규식을 쓰는 종류를 모으지 않을 때).
    fn empty() -> Arc<Self> {
        static EMPTY: OnceLock<Arc<StringRegexes>> = OnceLock::new();
        Arc::clone(EMPTY.get_or_init(|| {
            let none = || Pattern(None);
            Arc::new(Self {
                skill: none(),
                item: none(),
                gear: none(),
                map: none(),
                mob: none(),
                npc: none(),
            })
        }))
    }

    fn new(unity: bool, language: Option<&str>) -> Self {
        let mut prefix = r"^String\\".to_string();
        if let Some(language) = language.filter(|l| unity && !l.trim().is_empty() && *l != "기본")
        {
            prefix.push_str("(?i:");
            prefix.push_str(&regex::escape(language));
            prefix.push_str(r")\\");
        }
        let p = |rest: &str| re(&format!("{prefix}{rest}"));
        Self {
            skill: p(r"Skill.img\\(\d+).*"),
            item: p(if unity {
                r"(?:(?<unityItem>Item)|Cash|Consume|Etc|Ins|Pet).img\\(?:.+?\\)?(?<id>\d+).*"
            } else {
                r"(?:Cash|Consume|Etc|Ins|Pet).img\\(?:.+?\\)?(\d+).*"
            }),
            gear: p(if unity {
                r"(?:(?<unityItem>Item).img\\|Eqp.img\\Eqp\\(?:.+?\\)?)(?<id>\d+).*"
            } else {
                r"Eqp.img\\Eqp\\(?:.+?\\)?(\d+).*"
            }),
            map: p(if unity {
                r"Map.img\\(\d+)\\(streetName|mapName).*"
            } else {
                r"Map.img\\.+?\\(\d+)\\(streetName|mapName).*"
            }),
            mob: p(r"Mob.img\\(\d+)\\(name).*"),
            npc: p(r"Npc.img\\(\d+)\\(name).*"),
        }
    }
}

/// 비교 행 한쪽의 노드.
#[derive(Debug, Clone, Copy)]
pub struct TooltipNode<'a> {
    /// 원본 `FullPathToFile`(`\` 로 나눔).
    pub path_to_file: &'a str,
    /// 노드 값(동작 꼬리표에 쓴다).
    pub value: Option<&'a EasyValue>,
}

impl TooltipNode<'_> {
    /// 원본 `Wz_Node.Text`: 경로의 마지막 조각.
    fn text(&self) -> &str {
        self.path_to_file
            .rsplit('\\')
            .next()
            .unwrap_or(self.path_to_file)
    }

    fn string_value(&self) -> Option<&str> {
        match self.value {
            Some(EasyValue::Value(NodeValue::Str(s))) => Some(s),
            _ => None,
        }
    }
}

/// 보고서 하나를 쓰는 동안 ID 를 모은다.
#[derive(Debug)]
pub struct TooltipCollector {
    kinds: TooltipKinds,
    unity: bool,
    /// 새·옛 `wz_parents` 를 `\` 로 이은 앞부분(끝에 `\`). 없으면 빈 문자열.
    parents: [String; 2],
    /// 새·옛 쪽 `String` 정규식. 같은 설정이면 비교 내내(Unity 는 분류 페이지마다 수집기를 만든다)
    /// 한 번 만든 것을 나눠 쓰고, 이 정규식을 쓰는 종류를 하나도 모으지 않으면 빈 것을 나눠 쓴다.
    strings: [Arc<StringRegexes>; 2],
    ids: TooltipIds,
}

impl TooltipCollector {
    #[must_use]
    pub fn new(options: &TooltipOptions) -> Self {
        let unity = options.unity_languages.is_some();
        let languages = options
            .unity_languages
            .clone()
            .unwrap_or_default()
            .into_array();
        Self {
            kinds: options.kinds,
            unity,
            parents: options.wz_parents.clone().into_array().map(|parent| {
                parent
                    .iter()
                    .map(|segment| format!("{segment}\\"))
                    .collect()
            }),
            strings: languages.map(|language| {
                if options.kinds.uses_strings() {
                    StringRegexes::shared(unity, language.as_deref())
                } else {
                    StringRegexes::empty()
                }
            }),
            ids: TooltipIds::default(),
        }
    }

    /// 모은 결과.
    #[must_use]
    pub fn into_ids(self) -> TooltipIds {
        self.ids
    }

    /// 지금까지 모은 결과.
    #[must_use]
    pub fn ids(&self) -> &TooltipIds {
        &self.ids
    }

    /// 비교 행 하나(원본 `CompareImg`·`OutputImg` 의 행). `img_name` 은 이미지의 `FullPathToFile`,
    /// `changed` 는 바뀐 행인지(원본 `idx == 0`). 새·옛 쪽 중 없는 쪽은 `None`.
    pub fn collect(
        &mut self,
        img_name: &str,
        new: Option<TooltipNode<'_>>,
        old: Option<TooltipNode<'_>>,
        changed: bool,
    ) {
        self.collect_sides(
            NewOld {
                new: img_name,
                old: img_name,
            },
            new,
            old,
            changed,
        );
    }

    /// [`Self::collect`] 와 같되 이미지 경로를 쪽마다 받는다. 파일 이름이 다른 두 파일(분할 팩과
    /// 따로 떼어 둔 파일)을 비교하면 같은 이미지라도 쪽마다 경로가 다르다.
    pub fn collect_sides(
        &mut self,
        img_names: NewOld<&str>,
        new: Option<TooltipNode<'_>>,
        old: Option<TooltipNode<'_>>,
        changed: bool,
    ) {
        if !self.kinds.any() {
            return;
        }
        if self.unity {
            self.collect_unity(new, old, changed);
        } else {
            // 원본 Base 분할 비교는 경로가 타입 이름(`String\…`)으로 시작한다. 나눈 파일 하나
            // (`String_000.wz`)를 비교하면 첫 조각이 파일 이름이라 그 번호를 떼고, 하위 폴더의
            // 파일(`Map1_000.wz`)이면 논리 경로 위쪽(`Map\Map\`)을 붙인다.
            let img_names = img_names.into_array();
            for (side, node) in [new, old].into_iter().enumerate() {
                let Some(node) = node else {
                    continue;
                };
                let parent = &self.parents[side];
                let img_name = format!("{parent}{}", type_root(img_names[side]));
                let path = format!("{parent}{}", type_root(node.path_to_file));
                let node = TooltipNode {
                    path_to_file: &path,
                    value: node.value,
                };
                // WZ 정규식은 두 쪽이 같다(언어 폴더는 Unity 만 쪽마다 다르다). 그래서 `collect_wz` 는
                // 새 쪽(0) 정규식을 쓴다.
                self.collect_wz(&img_name, Some(node), changed);
            }
        }
    }

    /// 원본 `CompareImgCore` 의 WZ 갈래: 이미지 이름으로 종류를 거른다.
    fn collect_wz(&mut self, img_name: &str, node: Option<TooltipNode<'_>>, changed: bool) {
        let Some(node) = node else {
            return;
        };
        let k = self.kinds;
        let starts = |p: &str| img_name.starts_with(p);
        if k.skill {
            if starts("Skill") || starts("String") {
                self.skill_id(node, changed, 0);
            }
            if starts(r"Character\00002000.img") {
                self.action_changes(node);
            }
        }
        if k.item && (starts("Item") || starts("String")) {
            self.item_id(node, changed, 0);
        }
        if k.gear && (starts("Character") || starts("String")) {
            self.gear_id(node, changed, 0);
        }
        if k.map && (starts("Etc") || starts("Map") || starts("String")) {
            self.map_id(node, changed, 0);
        }
        if k.mob && (starts("Etc") || starts("Mob") || starts("String")) {
            self.mob_id(node, changed, 0);
        }
        if k.npc && (starts("Etc") || starts("Npc") || starts("String")) {
            self.npc_id(node, 0);
        }
        if k.quest && (img_name.contains("QuestInfo") || img_name.contains("QuestData")) {
            self.quest_id(node, changed);
        }
        if k.achievement
            && starts("Etc")
            && img_name.contains("Achievement")
            && !img_name.contains("_Canvas")
        {
            self.achievement_id(node);
        }
    }

    /// 원본 `CollectUnityTooltipIDs`: 거르지 않고, 새(0)·옛(1) 쪽에 그 쪽 언어의 정규식을 쓴다.
    fn collect_unity(
        &mut self,
        new: Option<TooltipNode<'_>>,
        old: Option<TooltipNode<'_>>,
        changed: bool,
    ) {
        let k = self.kinds;
        for (i, node) in [new, old].into_iter().enumerate() {
            let Some(node) = node else {
                continue;
            };
            if node.path_to_file.is_empty() {
                continue;
            }
            if k.skill {
                self.skill_id(node, changed, i);
                self.action_changes(node);
            }
            if k.item {
                self.item_id(node, changed, i);
            }
            if k.gear {
                self.gear_id(node, changed, i);
            }
            if k.map {
                self.map_id(node, changed, i);
            }
            if k.mob {
                self.mob_id(node, changed, i);
            }
            if k.npc {
                self.npc_id(node, i);
            }
            if k.quest {
                self.quest_id(node, changed);
            }
            if k.achievement {
                self.achievement_id(node);
            }
        }
    }

    /// 원본 `GetActionChanges`.
    fn action_changes(&mut self, node: TooltipNode<'_>) {
        if let Some(m) = action_delay().captures(node.path_to_file) {
            let action = &m[1];
            if !action.is_empty() {
                self.ids.changed_actions.insert(action.to_string());
            }
        }
    }

    fn strings(&self, side: usize) -> &StringRegexes {
        &self.strings[side]
    }

    /// 원본 `GetSkillID`.
    fn skill_id(&mut self, node: TooltipNode<'_>, changed: bool, side: usize) {
        let path = node.path_to_file;
        let mut tag: Option<String> = None;
        let mut found = self.strings(side).skill.captures(path);
        if found.is_none() {
            found = skill_attack_info().captures(path);
            if let Some(m) = &found {
                tag = Some(format!("attackInfo/{}/{}", &m[2], &m[3]));
            }
        }
        if found.is_none() {
            found = skill_common()
                .captures(path)
                .or_else(|| skill_level().captures(path));
            tag = Some(node.text().to_string());
        }
        if changed && found.is_none() {
            found = skill_icon().captures(path);
            tag = None;
        }
        if found.is_none() {
            found = skill_entry().captures(path);
            tag = None;
        }
        let Some(m) = found else {
            return;
        };
        let Ok(id) = m[1].parse::<i32>() else {
            return;
        };
        if self.ids.skill.add(id) {
            self.ids.skill_tags.insert(id, BTreeSet::new());
        }
        let tags = self.ids.skill_tags.entry(id).or_default();
        if let Some(tag) = tag {
            tags.insert(tag);
        }
        if m.get(2).map(|g| g.as_str()) == Some("action") {
            if let Some(action) = node.string_value().filter(|s| !s.is_empty()) {
                tags.insert(action.to_string());
            }
        }
    }

    /// 원본 `GetItemID`.
    fn item_id(&mut self, node: TooltipNode<'_>, changed: bool, side: usize) {
        let path = node.path_to_file;
        let mut found = self.strings(side).item.captures(path);
        let unity_item = self.unity
            && found
                .as_ref()
                .is_some_and(|m| m.name("unityItem").is_some());
        if found.is_none() {
            found = item_entry()
                .captures(path)
                .or_else(|| pet_entry().captures(path));
        }
        if changed && found.is_none() {
            found = item_icon()
                .captures(path)
                .or_else(|| pet_icon().captures(path));
        }
        if let Some(id) = found.and_then(|m| last_id(&m)) {
            if !unity_item || id >= 2_000_000 {
                self.ids.item.add(id);
            }
        }
    }

    /// 원본 `GetGearID`.
    fn gear_id(&mut self, node: TooltipNode<'_>, changed: bool, side: usize) {
        let path = node.path_to_file;
        let mut found = self.strings(side).gear.captures(path);
        let unity_item = self.unity
            && found
                .as_ref()
                .is_some_and(|m| m.name("unityItem").is_some());
        if found.is_none() {
            found = gear_entry().captures(path);
        }
        if changed && found.is_none() {
            found = gear_icon().captures(path);
        }
        if let Some(id) = found.and_then(|m| last_id(&m)) {
            if !unity_item || id < 2_000_000 {
                self.ids.gear.add(id);
            }
        }
    }

    /// 원본 `GetMapID`.
    fn map_id(&mut self, node: TooltipNode<'_>, changed: bool, side: usize) {
        let path = node.path_to_file;
        let mut found = self
            .strings(side)
            .map
            .captures(path)
            .or_else(|| map_info().captures(path));
        if changed && found.is_none() {
            found = map_icon().captures(path);
        }
        let found = found
            .or_else(|| map_entry().captures(path))
            .or_else(|| map_location().captures(path));
        if let Some(id) = found.and_then(|m| m[1].parse().ok()) {
            self.ids.map.add(id);
        }
    }

    /// 원본 `GetMobID`(월드 아카이브 갈래 빼고).
    fn mob_id(&mut self, node: TooltipNode<'_>, _changed: bool, side: usize) {
        let path = node.path_to_file;
        let mut tag = None;
        let mut found = self.strings(side).mob.captures(path);
        if found.is_none() {
            found = mob_info().captures(path);
            tag = Some(node.text().to_string());
        }
        if found.is_none() {
            found = mob_entry()
                .captures(path)
                .or_else(|| mob_location().captures(path));
            tag = None;
        }
        let Some(id) = found.and_then(|m| m[1].parse::<i32>().ok()) else {
            return;
        };
        if self.ids.mob.add(id) {
            self.ids.mob_tags.insert(id, BTreeSet::new());
        }
        if let Some(tag) = tag {
            self.ids.mob_tags.entry(id).or_default().insert(tag);
        }
    }

    /// 원본 `GetNpcID`(월드 아카이브 갈래 빼고).
    fn npc_id(&mut self, node: TooltipNode<'_>, side: usize) {
        let path = node.path_to_file;
        let found = self
            .strings(side)
            .npc
            .captures(path)
            .or_else(|| npc_entry().captures(path))
            .or_else(|| npc_location().captures(path));
        if let Some(id) = found.and_then(|m| m[1].parse().ok()) {
            self.ids.npc.add(id);
        }
    }

    /// 원본 `GetQuestID`: 더하기·빼기만 본다.
    fn quest_id(&mut self, node: TooltipNode<'_>, changed: bool) {
        if changed {
            return;
        }
        let path = node.path_to_file;
        let found = quest_info_entry()
            .captures(path)
            .or_else(|| quest_data_entry().captures(path));
        if let Some(id) = found.and_then(|m| m[1].parse().ok()) {
            self.ids.quest.add(id);
        }
    }

    /// 원본 `GetAchvID`.
    fn achievement_id(&mut self, node: TooltipNode<'_>) {
        let path = node.path_to_file;
        let found = achievement_entry()
            .captures(path)
            .or_else(|| achievement_info().captures(path))
            .or_else(|| achievement_mission().captures(path))
            .or_else(|| achievement_reward().captures(path));
        if let Some(id) = found.and_then(|m| m[1].parse().ok()) {
            self.ids.achievement.add(id);
        }
    }
}

/// 경로 첫 조각의 나눈 파일 번호(`String_000` → `String`)를 떼고, 타입 이름이면 표기를 맞춘다
/// (`map1_000` → `Map1`).
fn type_root(path: &str) -> std::borrow::Cow<'_, str> {
    let (first, rest) = match path.split_once('\\') {
        Some((first, rest)) => (first, Some(rest)),
        None => (path, None),
    };
    let kind = match first.rsplit_once('_') {
        Some((kind, number))
            if !kind.is_empty()
                && !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit()) =>
        {
            kind
        }
        _ => first,
    };
    let kind = crate::easy_compare::canonical_wz_type_segment(kind);
    if kind == first {
        return path.into();
    }
    match rest {
        Some(rest) => format!("{kind}\\{rest}").into(),
        None => kind.into_owned().into(),
    }
}

/// 원본 `match.Groups[1]`. .NET 은 이름 없는 묶음부터 번호를 매겨 Unity 아이템·장비 정규식의
/// `unityItem` 묶음이 1번을 가져가지 않는다. 여기서는 그 정규식의 ID 묶음에 `id` 이름을 붙였다.
fn last_id(m: &regex::Captures<'_>) -> Option<i32> {
    m.name("id")
        .or_else(|| m.get(1))
        .and_then(|g| g.as_str().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(path: &str) -> Option<TooltipNode<'_>> {
        Some(TooltipNode {
            path_to_file: path,
            value: None,
        })
    }

    fn wz(kinds: TooltipKinds) -> TooltipCollector {
        TooltipCollector::new(&TooltipOptions {
            kinds,
            ..TooltipOptions::default()
        })
    }

    /// `String` 정규식을 쓰는 종류를 하나씩만 켜도 그 종류의 ID 가 모인다(빈 정규식으로 빠지지 않는다).
    #[test]
    fn each_string_kind_alone_collects_its_id() {
        type Pick = fn(&TooltipIds) -> &IdList;
        let cases: [(TooltipKinds, &str, &str, Pick, i32); 6] = [
            (
                TooltipKinds {
                    skill: true,
                    ..TooltipKinds::default()
                },
                r"String\Skill.img",
                r"String\Skill.img\1001003\name",
                |i| &i.skill,
                1001003,
            ),
            (
                TooltipKinds {
                    item: true,
                    ..TooltipKinds::default()
                },
                r"String\Consume.img",
                r"String\Consume.img\2000000\name",
                |i| &i.item,
                2000000,
            ),
            (
                TooltipKinds {
                    gear: true,
                    ..TooltipKinds::default()
                },
                r"String\Eqp.img",
                r"String\Eqp.img\Eqp\Weapon\1302000\name",
                |i| &i.gear,
                1302000,
            ),
            (
                TooltipKinds {
                    map: true,
                    ..TooltipKinds::default()
                },
                r"String\Map.img",
                r"String\Map.img\victoria\100000000\mapName",
                |i| &i.map,
                100000000,
            ),
            (
                TooltipKinds {
                    mob: true,
                    ..TooltipKinds::default()
                },
                r"String\Mob.img",
                r"String\Mob.img\100100\name",
                |i| &i.mob,
                100100,
            ),
            (
                TooltipKinds {
                    npc: true,
                    ..TooltipKinds::default()
                },
                r"String\Npc.img",
                r"String\Npc.img\1002000\name",
                |i| &i.npc,
                1002000,
            ),
        ];
        for (kinds, image, path, pick, id) in cases {
            assert!(kinds.uses_strings(), "{path}");
            let mut c = wz(kinds);
            c.collect(image, node(path), None, true);
            assert_eq!(pick(c.ids()).ids(), [id], "{path}");
        }
    }

    #[test]
    fn wz_paths_collect_ids_by_image_and_kind() {
        let mut c = wz(TooltipKinds::ALL);
        let rows = [
            (r"Mob\0100100.img", r"Mob\0100100.img\info\level", true),
            (r"Mob\0100100.img", r"Mob\0100100.img\info\level", true),
            (r"Mob\0100101.img", r"Mob\0100101.img", false),
            (r"String\Mob.img", r"String\Mob.img\0100102\name", true),
            (
                r"Skill\100.img",
                r"Skill\100.img\skill\1001003\common\damage",
                true,
            ),
            (
                r"Skill\100.img",
                r"Skill\100.img\skill\1001004\common\attackInfo\0\range",
                true,
            ),
            (
                r"Skill\100.img",
                r"Skill\100.img\skill\1001005\level\1\x",
                true,
            ),
            (
                r"Item\Consume\0200.img",
                r"Item\Consume\0200.img\02000000",
                false,
            ),
            (r"Item\Pet\5000000.img", r"Item\Pet\5000000.img", false),
            (
                r"Character\Weapon\01302000.img",
                r"Character\Weapon\01302000.img",
                false,
            ),
            (
                r"String\Eqp.img",
                r"String\Eqp.img\Eqp\Weapon\1302000\name",
                true,
            ),
            (
                r"Map\Map\Map1\100000000.img",
                r"Map\Map\Map1\100000000.img\info\barrier",
                true,
            ),
            (
                r"String\Map.img",
                r"String\Map.img\victoria\100000001\mapName",
                true,
            ),
            (r"Npc\1012000.img", r"Npc\1012000.img", false),
            (r"Quest\QuestInfo.img", r"Quest\QuestInfo.img\1000", false),
            (r"Quest\QuestInfo.img", r"Quest\QuestInfo.img\1001", true),
            (
                r"Etc\Achievement\AchievementData\100.img",
                r"Etc\Achievement\AchievementData\100.img\info\name",
                true,
            ),
            (
                r"Character\00002000.img",
                r"Character\00002000.img\stand1\0\delay",
                true,
            ),
        ];
        for (img, path, changed) in rows {
            c.collect(img, node(path), None, changed);
        }
        let ids = c.into_ids();
        assert_eq!(ids.mob.ids(), [100100, 100101, 100102]);
        assert_eq!(ids.mob_tags[&100100].iter().collect::<Vec<_>>(), ["level"]);
        assert!(ids.mob_tags[&100101].is_empty());
        assert_eq!(ids.skill.ids(), [1001003, 1001004, 1001005]);
        assert_eq!(
            ids.skill_tags[&1001004].iter().collect::<Vec<_>>(),
            ["attackInfo/0/range"]
        );
        assert_eq!(
            ids.skill_tags[&1001003].iter().collect::<Vec<_>>(),
            ["damage"]
        );
        assert_eq!(ids.item.ids(), [2000000, 5000000]);
        assert_eq!(ids.gear.ids(), [1302000]);
        assert_eq!(ids.map.ids(), [100000000, 100000001]);
        assert_eq!(ids.npc.ids(), [1012000]);
        assert_eq!(ids.quest.ids(), [1000], "퀘스트는 더하기·빼기만");
        assert_eq!(ids.achievement.ids(), [100]);
        assert_eq!(ids.changed_actions.iter().collect::<Vec<_>>(), ["stand1"]);
    }

    #[test]
    fn wz_filters_by_image_name_and_switches() {
        // 이미지 이름이 종류와 맞지 않으면 원본처럼 보지 않는다.
        let mut c = wz(TooltipKinds::ALL);
        c.collect(r"Npc\0100100.img", node(r"Mob\0100100.img"), None, false);
        assert!(c.ids().mob.is_empty());
        let mut c = wz(TooltipKinds {
            mob: true,
            ..TooltipKinds::default()
        });
        c.collect(r"Npc\1012000.img", node(r"Npc\1012000.img"), None, false);
        c.collect(r"Mob\0100100.img", node(r"Mob\0100100.img"), None, false);
        let ids = c.into_ids();
        assert!(ids.npc.is_empty());
        assert_eq!(ids.mob.ids(), [100100]);
        let mut c = wz(TooltipKinds::default());
        c.collect(r"Mob\0100100.img", node(r"Mob\0100100.img"), None, false);
        assert!(c.ids().is_empty());
    }

    #[test]
    fn every_pattern_compiles() {
        let fixed: [&Pattern; 27] = [
            action_delay(),
            skill_attack_info(),
            skill_common(),
            skill_entry(),
            skill_icon(),
            skill_level(),
            item_entry(),
            item_icon(),
            pet_entry(),
            pet_icon(),
            gear_entry(),
            gear_icon(),
            map_entry(),
            map_icon(),
            map_info(),
            map_location(),
            mob_entry(),
            mob_info(),
            mob_location(),
            npc_entry(),
            npc_location(),
            quest_data_entry(),
            quest_info_entry(),
            achievement_entry(),
            achievement_info(),
            achievement_mission(),
            achievement_reward(),
        ];
        assert!(fixed.iter().all(|p| p.0.is_some()));
        for (unity, language) in [
            (false, None),
            (true, None),
            (true, Some("KR")),
            (true, Some("a)(b\\")),
        ] {
            let s = StringRegexes::new(unity, language);
            for p in [&s.skill, &s.item, &s.gear, &s.map, &s.mob, &s.npc] {
                assert!(p.0.is_some(), "{unity} {language:?}");
            }
        }
    }

    #[test]
    fn nested_split_files_get_their_logical_parent() {
        let mut c = TooltipCollector::new(&TooltipOptions {
            kinds: TooltipKinds::ALL,
            // 새 팩은 따로 떼어 두었고 옛 팩만 `Map/Map/Map1` 아래에 있다.
            wz_parents: NewOld {
                new: Vec::new(),
                old: vec!["Map".into(), "Map".into()],
            },
            ..TooltipOptions::default()
        });
        c.collect(
            r"Map1_000\100000000.img",
            None,
            node(r"Map1_000\100000000.img\info\barrier"),
            true,
        );
        c.collect(
            r"Map1_000\100000001.img",
            node(r"Map1_000\100000001.img\info\barrier"),
            None,
            true,
        );
        // 옛 쪽은 논리 경로가 맞아 모이고, 새 쪽 경로(`Map1\…`)는 맵 정규식에 맞지 않는다.
        assert_eq!(c.ids().map.ids(), [100000000]);
    }

    #[test]
    fn string_patterns_are_built_once_and_only_when_needed() {
        // 같은 정규식이 되는 설정은 한 항목을 나눠 쓴다.
        for (a, b) in [
            ((true, Some("KR")), (true, Some("kr"))),
            ((true, Some("기본")), (true, None)),
            ((true, Some("")), (true, None)),
            ((false, Some("KR")), (false, None)),
        ] {
            assert!(
                Arc::ptr_eq(
                    &StringRegexes::shared(a.0, a.1),
                    &StringRegexes::shared(b.0, b.1)
                ),
                "{a:?} {b:?}"
            );
        }
        assert!(!Arc::ptr_eq(
            &StringRegexes::shared(true, Some("KR")),
            &StringRegexes::shared(true, Some("JP"))
        ));
        let quest_only = TooltipCollector::new(&TooltipOptions {
            kinds: TooltipKinds {
                quest: true,
                ..TooltipKinds::default()
            },
            ..TooltipOptions::default()
        });
        assert!(quest_only.strings(0).mob.0.is_none());
        assert!(quest_only.strings(1).skill.0.is_none());
    }

    #[test]
    fn split_file_names_count_as_their_type() {
        assert_eq!(type_root(r"String_000\Mob.img"), r"String\Mob.img");
        assert_eq!(type_root("Mob_001"), "Mob");
        assert_eq!(type_root(r"Map\Map\Map1"), r"Map\Map\Map1");
        assert_eq!(type_root(r"_Canvas\x"), r"_Canvas\x");
        // 소문자 배치도 원본 정규식의 표기로.
        assert_eq!(type_root(r"map1_000\100.img"), r"Map1\100.img");
        assert_eq!(type_root("skill001"), "Skill001");
        assert_eq!(type_root(r"Renamed\x"), r"Renamed\x");
        let mut c = wz(TooltipKinds::ALL);
        c.collect(
            r"String_000\Mob.img",
            node(r"String_000\Mob.img\8800000\name"),
            None,
            false,
        );
        assert_eq!(c.ids().mob.ids(), [8800000]);
    }

    #[test]
    fn icons_count_only_when_changed() {
        let mut c = wz(TooltipKinds::ALL);
        let icon = r"Skill\_Canvas\100.img\skill\1001003\icon";
        c.collect(r"Skill\_Canvas\100.img", node(icon), None, false);
        assert!(c.ids().skill.is_empty());
        c.collect(r"Skill\_Canvas\100.img", node(icon), None, true);
        assert_eq!(c.ids().skill.ids(), [1001003]);
        assert!(c.ids().skill_tags[&1001003].is_empty());
    }

    #[test]
    fn skill_actions_tag_their_value() {
        let mut c = wz(TooltipKinds::ALL);
        let value = EasyValue::Value(NodeValue::Str("swingO1".into()));
        c.collect(
            r"Skill\100.img",
            Some(TooltipNode {
                path_to_file: r"Skill\100.img\skill\1001003\action\0",
                value: Some(&value),
            }),
            None,
            true,
        );
        let ids = c.into_ids();
        assert_eq!(
            ids.skill_tags[&1001003].iter().collect::<Vec<_>>(),
            ["0", "swingO1"]
        );
    }

    #[test]
    fn unity_uses_the_language_folder_and_both_sides() {
        let mut c = TooltipCollector::new(&TooltipOptions {
            kinds: TooltipKinds::ALL,
            unity_languages: Some(NewOld {
                new: Some("KR".into()),
                old: Some("JP".into()),
            }),
            ..TooltipOptions::default()
        });
        // 새 쪽은 KR(대소문자 무시), 옛 쪽은 JP 만 String 으로 본다.
        c.collect(
            r"String\kr\Mob.img",
            node(r"String\kr\Mob.img\0100100\name"),
            node(r"String\KR\Mob.img\0100101\name"),
            true,
        );
        c.collect(
            r"String\JP\Mob.img",
            None,
            node(r"String\JP\Mob.img\0100102\name"),
            false,
        );
        // Unity 는 이미지 이름으로 거르지 않는다.
        c.collect("", node(r"Mob\0100103.img"), None, false);
        // Unity Item.img 은 200만 아래는 장비, 위는 아이템.
        c.collect(
            "",
            node(r"String\KR\Item.img\1302000\name"),
            node(r"String\JP\Item.img\2000000\name"),
            true,
        );
        // 언어 없이 String 바로 아래인 맵(Unity 맵 정규식은 분류 폴더가 없다).
        let ids = c.into_ids();
        assert_eq!(ids.mob.ids(), [100100, 100102, 100103]);
        assert_eq!(ids.gear.ids(), [1302000]);
        assert_eq!(ids.item.ids(), [2000000]);
        let mut c = TooltipCollector::new(&TooltipOptions {
            kinds: TooltipKinds::ALL,
            unity_languages: Some(NewOld {
                new: Some("기본".into()),
                old: None,
            }),
            ..TooltipOptions::default()
        });
        c.collect(
            "",
            node(r"String\Map.img\100000000\mapName"),
            node(r"String\Map.img\victoria\100000001\mapName"),
            true,
        );
        assert_eq!(c.ids().map.ids(), [100000000]);
    }
}
