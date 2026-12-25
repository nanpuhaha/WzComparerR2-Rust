//! `Gear` — CharaSim 장비 모델 (`WzComparerR2.Common/CharaSim/Gear.cs`).
//!
//! `Item` 과 마찬가지로 GDI `BitmapOrigin` 대신 UOL/`_inlink` 해석 결과의
//! [`BitmapOriginRef`] (PNG 디스크립터 + origin) 만 담는다. 아이콘 교체 규칙
//! (face/hair/head → `Item/Install/0380.img`) 은 `findNode` 대신 [`GearDeps`] 로
//! 받는다.
//!
//! # 원본과 다르게 처리한 지점
//!
//! - **아이콘 픽셀** — 원본은 PNG 를 디코드해 `Bitmap` 을 만든다. 여기서는
//!   `PngRef` 존재·크기·origin 만 남긴다 (의도된 차이, `docs/parity-inventory.md`).
//! - **`source`/`_outlink`** — 다른 WZ 파일을 찾아야 하므로 지원하지 않는다
//!   (`_inlink` 는 같은 이미지 안에서 해석). 실데이터의 장비 아이콘에는 없다.
//! - **중복 키** — 원본 `Props.Add`/`VariableStat.Add`/`AbilityTimeLimited.Add`
//!   는 중복에서 예외를 던진다. 실데이터에 중복이 없어 마지막 값이 남는
//!   `insert` 로 완화했다.
//! - **변환 실패** — 원본 `Convert.ToInt32` 는 형식 오류에서 예외를 던지고
//!   `try/finally` 라 전파된다. 여기서는 그 값을 **건너뛴다** (실데이터 해당 없음).
//! - **`Options` 초과** — 원본은 4번째 옵션에서 `IndexOutOfRangeException` 이다.
//!   여기서는 앞의 3개만 담는다 (실데이터 최대 3개).
//! - **`sealed` 알 수 없는 속성** — 원본은 예외다. 여기서는 `Levels`/`Seals`
//!   중 `Seals` 를 빈 목록으로 두고 계속한다 (`GearSealedInfo` 참고).
//!
//! # `CreateFromNode` 순서 (그대로 유지)
//!
//! 1. 노드 텍스트 `^(\d{8})\.img$` → ID
//! 2. `info`(UOL 해석) 순회 — icon/iconRaw/sample/toolTipPreview/addition/
//!    option/level/sealed/variableStat/abilityTimeLimited/onlyUpgrade/epic/
//!    gatherTool/reqSpecJobs/limitedLabel*/specificTarget*
//! 3. `tuc`/`tucIgnoreForPotential` → `HasTuc`/`CanPotential`
//! 4. `fixedGrade` → `Grade`, 옵션이 있으면 `C` → `B`
//! 5. 기본 요구조건 4종 0 채움
//! 6. 악마 방패 `incMMP` → `incMDF`
//! 7. `Etc/KarmaScissor_WZ2.img/ItemList/<id>` → `CuttableCount`
//! 8. `StandardProps` 백업 → `MakeTimeLimitedPropAvailable`
//! 9. face/hair/head 아이콘 교체 → icon/iconRaw 대체
//! 10. `illusionGrade >= 0` 이면 `stand1/0` 미리보기

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use wz_core::image::{ImageValue, Node};
use wz_core::WzArchive;
use wz_db::cosmetic_eulo::{get_cosmetic_gender, get_gear_type, get_gender, is_sub_weapon};
use wz_db::gear_prop::GearPropType;
use wz_db::potential::PotentialOption;

use crate::addition::{parse_addition_node, sort_additions, Addition};
use crate::astra_job_req::AstraSubWeaponInfo;
use crate::chara_node::{
    bitmap_origin, child, convert_to_string, get_value_f32, get_value_i32, node_text,
    resolve_node_path, BitmapOriginRef,
};
use crate::gear_level_info::{gear_level_json, level_fix_flag, parse_level_node, GearLevelInfo};
use crate::gear_sealed_info::{parse_sealed_node, GearSealedInfo};

/// `GearGrade` — 장비 등급.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GearGrade {
    /// C급 (일반)
    #[default]
    C = 0,
    /// B급 (고급)
    B = 1,
    /// A급 (에픽)
    A = 2,
    /// S급 (유니크)
    S = 3,
    /// SS급 (레전더리)
    SS = 4,
    /// 특수
    Special = 5,
}

impl GearGrade {
    /// 정의되지 않은 값은 `None` (`Enum.GetName` 이 null 인 것과 같다).
    pub fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            0 => Self::C,
            1 => Self::B,
            2 => Self::A,
            3 => Self::S,
            4 => Self::SS,
            5 => Self::Special,
            _ => return None,
        })
    }

    pub fn code(self) -> i32 {
        self as i32
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::C => "C",
            Self::B => "B",
            Self::A => "A",
            Self::S => "S",
            Self::SS => "SS",
            Self::Special => "Special",
        }
    }
}

/// `GearState`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum GearState {
    #[default]
    ItemList = 0,
    Enable = 1,
    Disable = 2,
}

impl GearState {
    pub fn name(self) -> &'static str {
        match self {
            Self::ItemList => "itemList",
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }

    pub fn code(self) -> i32 {
        self as i32
    }
}

/// `AlienStoneGrade` — 별의 돌 등급.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AlienStoneGrade {
    #[default]
    Normal = 0,
    Rare = 1,
    Epic = 2,
    Unique = 3,
    Legendary = 4,
}

impl AlienStoneGrade {
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Rare => "Rare",
            Self::Epic => "Epic",
            Self::Unique => "Unique",
            Self::Legendary => "Legendary",
        }
    }

    pub fn code(self) -> i32 {
        self as i32
    }
}

/// `AlienStone`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlienStone {
    pub grade: AlienStoneGrade,
}

/// `GearLimitedLabel` — 한정 라벨 표시 값.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GearLimitedLabel {
    pub tooltip_name: String,
    pub tooltip_name_color: i32,
    pub icon_label_num: i32,
    pub grade_tooltip: Option<String>,
}

impl Default for GearLimitedLabel {
    fn default() -> Self {
        Self {
            tooltip_name: "LIMITED 라벨".to_string(),
            tooltip_name_color: 0xFFF8_C481u32 as i32,
            icon_label_num: 15,
            grade_tooltip: None,
        }
    }
}

/// `Gear.CreateFromNode` 이 `findNode` 로 찾는 외부 노드 묶음.
///
/// 원본은 `GlobalFindNodeFunction` 으로 임의 경로를 찾는다. 여기서는
/// `CreateFromNode` 가 실제로 찾는 세 이미지만 담는다.
#[derive(Debug, Clone, Default)]
pub struct GearDeps {
    /// `Item/ItemOption.img` (잠재능력 `option` 분기)
    pub item_option: Option<Node>,
    /// `Etc/KarmaScissor_WZ2.img` (컷 가능 횟수 오버라이드)
    pub karma_scissor: Option<Node>,
    /// `Item/Install/0380.img` (face/hair/head 아이콘 교체)
    pub install_380: Option<Node>,
}

impl GearDeps {
    /// `WZ_DATA_ROOT` 같은 데이터 루트에서 세 이미지를 읽는다.
    ///
    /// 없는 이미지는 `None` 으로 두고, 원본처럼 그 분기를 건너뛴다
    /// (face/hair/head 아이콘은 원본도 `findNode` 실패 시 빈 값이 된다).
    pub fn load(data_root: &Path) -> Self {
        Self {
            item_option: load_named_image(&data_root.join("Item/Item_000.wz"), "ItemOption.img"),
            karma_scissor: load_group_image(&data_root.join("Etc"), "KarmaScissor_WZ2.img"),
            install_380: load_named_image(
                &data_root.join("Item/Install/Install_000.wz"),
                "0380.img",
            ),
        }
    }
}

/// `Gear` — CharaSim 장비.
///
/// `Clone` 은 손으로 구현한다 ([`Gear::clone_memberwise`]).
#[derive(Debug, PartialEq)]
pub struct Gear {
    pub item_id: i32,
    /// `GearType` 숫자 값 (`GetGearType(ItemID)`).
    pub gear_type: i32,
    pub grade: GearGrade,
    pub addition_grade: GearGrade,
    pub state: GearState,
    pub options: Vec<Option<PotentialOption>>,
    pub additional_options: Vec<Option<PotentialOption>>,
    pub alien_stone_slot: Option<AlienStone>,
    pub limited_label: GearLimitedLabel,
    pub star: i32,
    pub scroll_up: i32,
    pub hammer: i32,
    pub has_tuc: bool,
    pub platinum_hammer: i32,
    pub can_potential: bool,
    pub epic_hs: Option<String>,
    pub specific_target_desc: Option<String>,
    pub tool_tip_preview: Option<BitmapOriginRef>,
    pub illusion_ring_preview: Option<BitmapOriginRef>,
    pub fix_level: bool,
    pub levels: Option<Vec<GearLevelInfo>>,
    pub seals: Option<Vec<GearSealedInfo>>,
    pub additions: Vec<Addition>,
    pub addition_hide_desc: bool,
    pub props: BTreeMap<GearPropType, i32>,
    pub variable_stat: BTreeMap<GearPropType, f32>,
    pub ability_time_limited: BTreeMap<GearPropType, i32>,
    pub req_spec_jobs: Vec<i32>,
    pub standard_props: Option<BTreeMap<GearPropType, i32>>,
    pub icon: BitmapOriginRef,
    pub icon_raw: BitmapOriginRef,
    pub sample: BitmapOriginRef,
}

impl Default for Gear {
    fn default() -> Self {
        Self {
            item_id: 0,
            gear_type: 0,
            grade: GearGrade::C,
            addition_grade: GearGrade::C,
            state: GearState::ItemList,
            // 원본 `new Potential[3]`.
            options: vec![None; 3],
            additional_options: vec![None; 3],
            alien_stone_slot: None,
            limited_label: GearLimitedLabel::default(),
            star: 0,
            scroll_up: 0,
            hammer: 0,
            has_tuc: false,
            platinum_hammer: 0,
            can_potential: false,
            epic_hs: None,
            specific_target_desc: None,
            tool_tip_preview: None,
            illusion_ring_preview: None,
            fix_level: false,
            levels: None,
            seals: None,
            additions: Vec::new(),
            addition_hide_desc: false,
            props: BTreeMap::new(),
            variable_stat: BTreeMap::new(),
            ability_time_limited: BTreeMap::new(),
            req_spec_jobs: Vec::new(),
            standard_props: None,
            icon: BitmapOriginRef::default(),
            icon_raw: BitmapOriginRef::default(),
            sample: BitmapOriginRef::default(),
        }
    }
}

/// `Gear.Clone()` — `MemberwiseClone` + 세 컨테이너만 새로 만든다.
///
/// 원본은 `Clone()` 에서 `Props`(새 딕셔너리), `Options`(새 배열),
/// `Additions`(새 리스트) 만 새로 만들고 나머지는 `MemberwiseClone` 의
/// 참조 공유를 그대로 둔다. Rust 값 모델에서는 참조 공유가 관측되지 않으므로
/// 모든 필드를 **값으로 복제**한다. 필드별 대응은 [`Gear::clone_memberwise`]
/// 문서를 참고.
impl Clone for Gear {
    fn clone(&self) -> Self {
        self.clone_memberwise()
    }
}

impl Gear {
    /// `Gear.Epic` — `epicItem` 이 0 이 아니다.
    pub fn epic(&self) -> bool {
        self.get_boolean_value(GearPropType(1109))
    }

    /// `Gear.TimeLimited`.
    pub fn time_limited(&self) -> bool {
        self.get_boolean_value(GearPropType(1120))
    }

    /// `Gear.Cash`.
    pub fn cash(&self) -> bool {
        self.get_boolean_value(GearPropType(204))
    }

    /// `Gear.GetBooleanValue`.
    pub fn get_boolean_value(&self, prop: GearPropType) -> bool {
        self.props.get(&prop).is_some_and(|value| *value != 0)
    }

    /// `Gear.IsGenesisWeapon` — 무기이고 `setItemID` 가 886..=890.
    pub fn is_genesis_weapon(&self) -> bool {
        wz_db::is_weapon(self.gear_type)
            && self
                .props
                .get(&GearPropType(201))
                .is_some_and(|set_item_id| (886..=890).contains(set_item_id))
    }

    /// `Gear.IsDestinyWeapon(weaponList, phase)`.
    pub fn is_destiny_weapon(&self, weapon_list: &BTreeMap<i32, Vec<i32>>, phase: i32) -> bool {
        weapon_list
            .get(&phase)
            .is_some_and(|list| list.contains(&self.item_id))
    }

    /// `Gear.GetGenesisSkillList(weaponList)`.
    pub fn get_genesis_skill_list(&self, weapon_list: &BTreeMap<i32, Vec<i32>>) -> Vec<i32> {
        if self.is_destiny_weapon(weapon_list, 2) {
            vec![80004115, 80004116, 80004118]
        } else if self.is_destiny_weapon(weapon_list, 1) {
            vec![80003873, 80003874]
        } else if self.is_genesis_weapon() {
            vec![80002632, 80002633]
        } else {
            Vec::new()
        }
    }

    /// `Gear.GetAstraIndex` — 없으면 `-1`.
    pub fn get_astra_index(&self, astra: &BTreeMap<i32, AstraSubWeaponInfo>) -> i32 {
        get_astra_index(astra, self.item_id)
    }

    /// `Gear.GetMaxStar(destiny, astra)`.
    pub fn get_max_star(
        &self,
        destiny: &BTreeMap<i32, Vec<i32>>,
        astra: &BTreeMap<i32, AstraSubWeaponInfo>,
    ) -> i32 {
        if self.is_genesis_weapon() {
            return if self.is_destiny_weapon(destiny, 2) {
                25
            } else {
                22
            };
        }

        match self.get_astra_index(astra) {
            0 => return 15,
            1 => return 20,
            2 => return 30,
            _ => {}
        }
        if !self.has_tuc || self.cash() || self.get_boolean_value(GearPropType(1138)) {
            return 0;
        }
        if matches!(self.gear_type, 161..=165 | 194..=197) {
            return 0;
        }

        let req_level = self.props.get(&GearPropType(1000)).copied().unwrap_or(0);
        let mut data: Option<&[i32; 3]> = None;
        for row in STAR_DATA {
            if req_level >= row[0] {
                data = Some(row);
            } else {
                break;
            }
        }
        let Some(data) = data else {
            return 0;
        };
        data[if self.get_boolean_value(GearPropType(1124)) {
            2
        } else {
            1
        }]
    }

    /// `Gear.diff` getter — `Compare(this)` (표준 속성 대비 가중 차이).
    pub fn diff(&self) -> i32 {
        let Some(standard) = self.standard_props.as_ref() else {
            return 0;
        };
        gear_diff(&self.props, standard)
    }

    /// `Gear.MakeTimeLimitedPropAvailable` — `abilityTimeLimited` 를 실제 속성에 더한다.
    pub fn make_time_limited_prop_available(&mut self) {
        if self.ability_time_limited.is_empty() || self.get_boolean_value(GearPropType(1133)) {
            return;
        }
        for (prop, value) in &self.ability_time_limited {
            let old = self.props.get(prop).copied().unwrap_or(0);
            self.props.insert(*prop, old + *value);
        }
        self.props.insert(GearPropType(1133), 1);
    }

    /// `Gear.RestoreStandardProperties` — 표준 속성으로 되돌린다.
    pub fn restore_standard_properties(&mut self) {
        if let Some(standard) = &self.standard_props {
            self.props = standard.clone();
        }
    }

    /// `Gear.Upgrade(infoNode, count)` — 실제 스크롤을 `count` 번 적용한다.
    ///
    /// 원본 그대로:
    /// 1. `ScrollUp += count`
    /// 2. `infoNode.Nodes` 를 순서대로 돌며
    ///    - **숫자 이름은 건너뛴다** (`int.TryParse` 가 성공하면 skip).
    ///    - `Enum.TryParse(text, ignoreCase: true)` 가 실패하면 건너뛴다.
    ///    - `(int)type < 100` 인 속성만 대상 (1..49 구간: `incSTR` 등).
    ///    - `Props[type] += Convert.ToInt32(value) * count` (없으면 추가).
    /// 3. `tuc` 가 있으면 `tuc -= count`.
    ///
    /// 원본 `Convert.ToInt32` 실패는 `try/finally` 라 그대로 전파되지만,
    /// `create_from_node` 와 같은 이유로 여기서는 **그 노드를 건너뛴다**
    /// (실데이터의 스크롤 `info` 에는 해당 없음, `docs/parity-inventory.md`).
    /// C# 의 `int` 연산은 unchecked 이므로 넘침은 감싼다.
    pub fn upgrade(&mut self, info_node: &Node, count: i32) {
        self.scroll_up = self.scroll_up.wrapping_add(count);
        for sub_node in info_node.object_children() {
            let text = sub_node.name.as_ref();
            // `!int.TryParse(subNode.Text, out _)` — 숫자 이름은 GearPropType 숫자로
            // 해석하지 않는다.
            if text.trim().parse::<i32>().is_ok() {
                continue;
            }
            // `Enum.TryParse(subNode.Text, true, out type)`.
            let Some(prop) = GearPropType::parse_ci(text) else {
                continue;
            };
            // `(int)type < 100`
            if prop.value() >= 100 {
                continue;
            }
            let Some(value) = convert_i32(sub_node) else {
                continue;
            };
            let delta = value.wrapping_mul(count);
            let old = self.props.get(&prop).copied().unwrap_or(0);
            self.props.insert(prop, old.wrapping_add(delta));
        }
        if let Some(tuc) = self.props.get(&GearPropType(200)).copied() {
            self.props
                .insert(GearPropType(200), tuc.wrapping_sub(count));
        }
    }

    /// `Gear.Clone()` 의 필드별 복제 동작을 명시한 구현.
    ///
    /// C# `Clone()` 은 `MemberwiseClone` 후 세 필드만 새로 만든다.
    /// 아래 표는 원본 동작과 Rust 동작을 필드별로 정리한 것이다.
    ///
    /// | 필드 | C# `Clone()` | Rust |
    /// |------|--------------|------|
    /// | `Props` | `new Dictionary` + `Add` (내용 독립) | `BTreeMap::clone` (독립) |
    /// | `Options`/`AdditionalOptions` | `(Potential[])Clone()` (배열 독립, 원소 공유) | `Vec::clone` (값 복제) |
    /// | `Additions` | `new List<Addition>` (리스트 독립, 원소 공유) | `Vec::clone` (값 복제) |
    /// | `VariableStat`/`AbilityTimeLimited` | 참조 공유 | 값 복제 |
    /// | `StandardProps` | 참조 공유 | 값 복제 |
    /// | `ReqSpecJobs` | 참조 공유 | 값 복제 |
    /// | `Levels`/`Seals` | 리스트 참조 공유 | 값 복제 |
    /// | 아이콘 5종 | `BitmapOrigin` 참조 공유 | 값 복제 |
    /// | `AlienStoneSlot`/`LimitedLabel` | 클래스 참조 공유 | 값 복제 |
    /// | 그 외 스칼라/문자열 | 값 복사 | 값 복사 |
    ///
    /// C# 의 참조 공유는 `clone.VariableStat[...] = ...` 처럼 **복제본을 통해
    /// 원본을 고치는** 경우에만 관측된다. Rust 에서 같은 별칭을 만들려면
    /// `Rc<RefCell<_>>`/`Arc<Mutex<_>>` 가 필요해 값 타입 모델을 해치므로,
    /// 여기서는 값 복제로 둔다 (의도된 차이, `docs/parity-inventory.md`).
    /// 원본이 실제로 깊은 복사하는 `Props` 는 Rust 에서도 독립이다.
    pub fn clone_memberwise(&self) -> Self {
        Self {
            // 원본이 새 딕셔너리를 만드는 필드 — 복제본과 완전히 독립.
            props: self.props.clone(),
            // 원본이 새 배열/리스트를 만드는 필드 — Rust 는 값까지 복제.
            options: self.options.clone(),
            additional_options: self.additional_options.clone(),
            additions: self.additions.clone(),
            // 나머지는 `MemberwiseClone` 값 복사.
            item_id: self.item_id,
            gear_type: self.gear_type,
            grade: self.grade,
            addition_grade: self.addition_grade,
            state: self.state,
            alien_stone_slot: self.alien_stone_slot.clone(),
            limited_label: self.limited_label.clone(),
            star: self.star,
            scroll_up: self.scroll_up,
            hammer: self.hammer,
            has_tuc: self.has_tuc,
            platinum_hammer: self.platinum_hammer,
            can_potential: self.can_potential,
            epic_hs: self.epic_hs.clone(),
            specific_target_desc: self.specific_target_desc.clone(),
            tool_tip_preview: self.tool_tip_preview.clone(),
            illusion_ring_preview: self.illusion_ring_preview.clone(),
            fix_level: self.fix_level,
            levels: self.levels.clone(),
            seals: self.seals.clone(),
            addition_hide_desc: self.addition_hide_desc,
            variable_stat: self.variable_stat.clone(),
            ability_time_limited: self.ability_time_limited.clone(),
            req_spec_jobs: self.req_spec_jobs.clone(),
            standard_props: self.standard_props.clone(),
            icon: self.icon.clone(),
            icon_raw: self.icon_raw.clone(),
            sample: self.sample.clone(),
        }
    }

    /// `Gear.CreateFromNode(node, findNode, wzf)`.
    ///
    /// `image_root` 는 UOL 해석 기준 이미지 노드, `node_base` 는 이미지 노드까지의
    /// 경로(보통 빈 배열)다. `deps` 는 `findNode` 로 찾던 외부 이미지 묶음이다.
    pub fn create_from_node(
        image_root: &Node,
        node_base: &[String],
        node: &Node,
        deps: &GearDeps,
    ) -> Option<Self> {
        let gear_id = parse_gear_id(node.name.as_ref())?;
        let mut gear = Gear {
            item_id: gear_id,
            gear_type: get_gear_type(gear_id),
            ..Gear::default()
        };

        // 원본: `node.FindNodeByPath("info").ResolveUol()`.
        if let Some(info) = child(node, "info") {
            let mut info_base = node_base.to_vec();
            info_base.push("info".to_string());
            if let Some((info_node, info_path)) = resolve_node_path(image_root, &info_base, info) {
                gear.parse_info(image_root, &info_path, info_node, deps);
            }
        }

        // 기본 업그레이드 가능 상태
        let tuc = gear.props.get(&GearPropType(200)).copied().unwrap_or(0);
        if tuc > 0 {
            gear.has_tuc = true;
            gear.can_potential = true;
        } else if special_can_potential(gear.gear_type)
            || is_sub_weapon(gear.gear_type)
            || gear
                .props
                .get(&GearPropType(1145))
                .is_some_and(|value| *value > 0)
        {
            gear.can_potential = true;
        }
        if is_mechanic_gear(gear.gear_type) || is_dragon_gear(gear.gear_type) {
            gear.can_potential = false;
        }

        // fixedGrade → Grade
        if let Some(value) = gear.props.get(&GearPropType(1122)).copied() {
            gear.grade = match value {
                2 => GearGrade::B,
                3 => GearGrade::A,
                5 => GearGrade::S,
                7 => GearGrade::SS,
                other => GearGrade::from_code(other - 1).unwrap_or(GearGrade::C),
            };
        }
        // 옵션이 있으면 C → B
        if gear.options.iter().any(Option::is_some) && gear.grade == GearGrade::C {
            gear.grade = GearGrade::B;
        }

        // 기본 장비 요구조건
        for prop in [
            GearPropType(1005),
            GearPropType(1000),
            GearPropType(1001),
            GearPropType(1002),
            GearPropType(1003),
            GearPropType(1004),
        ] {
            gear.props.entry(prop).or_insert(0);
        }

        // 악마 방패 특수 속성
        if gear.gear_type == 1099 {
            if let Some(value) = gear.props.remove(&INC_MMP) {
                gear.props.insert(INC_MDF, value);
            }
        }

        // 컷 가능 횟수 오버라이드
        if let Some(karma) = &deps.karma_scissor {
            if let Some(item_list) = child(karma, "ItemList") {
                if let Some(value) = child(item_list, &gear_id.to_string()) {
                    let count = get_value_i32(Some(value), 0);
                    if count > 0 {
                        gear.props.insert(GearPropType(1147), count);
                    }
                }
            }
        }

        // 표준 속성 백업 후 한시 속성 반영
        gear.standard_props = Some(gear.props.clone());
        gear.make_time_limited_prop_available();

        // face/hair/head 아이콘 교체
        if is_face(gear.gear_type) {
            gear.icon = install_icon(deps, "03801284", "icon");
            gear.icon_raw = install_icon(deps, "03801284", "iconRaw");
        }
        if is_hair(gear.gear_type) {
            gear.icon = install_icon(deps, "03801283", "icon");
            gear.icon_raw = install_icon(deps, "03801283", "iconRaw");
        }
        if gear.gear_type == 1 {
            gear.icon = install_icon(deps, "03801577", "icon");
            gear.icon_raw = install_icon(deps, "03801577", "iconRaw");
        }

        // icon ↔ iconRaw 대체
        if gear.icon.png.is_none() {
            gear.icon = gear.icon_raw.clone();
        } else if gear.icon_raw.png.is_none() {
            gear.icon_raw = gear.icon.clone();
        }

        // 환영 반지 미리보기
        if let Some(value) = gear.props.get(&GearPropType(1148)).copied() {
            if value >= 0 {
                if let Some(preview) = child(node, "stand1").and_then(|n| child(n, "0")) {
                    let mut base = node_base.to_vec();
                    base.push("stand1".to_string());
                    base.push("0".to_string());
                    if let Some((resolved, path)) = resolve_node_path(image_root, &base, preview) {
                        gear.illusion_ring_preview =
                            Some(bitmap_origin(image_root, &path, resolved));
                    }
                }
            }
        }

        Some(gear)
    }

    /// `info` 하위 순회.
    fn parse_info(
        &mut self,
        image_root: &Node,
        info_path: &[String],
        info: &Node,
        deps: &GearDeps,
    ) {
        for sub in info.object_children() {
            let name = sub.name.as_ref();
            match name {
                "icon" => {
                    if is_uol_or_png(sub) {
                        self.icon = bitmap_origin(image_root, info_path, sub);
                    }
                }
                "iconRaw" => {
                    if is_uol_or_png(sub) {
                        self.icon_raw = bitmap_origin(image_root, info_path, sub);
                    }
                }
                "sample" => {
                    if is_uol_or_png(sub) {
                        self.sample = bitmap_origin(image_root, info_path, sub);
                    }
                }
                "toolTipPreview" => {
                    if is_uol_or_png(sub) {
                        self.tool_tip_preview = Some(bitmap_origin(image_root, info_path, sub));
                    }
                }
                "addition" => {
                    let (hide_desc, mut additions) = parse_addition_node(sub);
                    self.addition_hide_desc = hide_desc;
                    sort_additions(&mut additions);
                    self.additions = additions;
                }
                "option" => self.parse_option(sub, deps),
                "level" => {
                    self.fix_level = level_fix_flag(sub);
                    self.levels = Some(parse_level_node(sub));
                    self.props.insert(GearPropType(128), 1);
                }
                "sealed" => {
                    let mut sealed_base = info_path.to_vec();
                    sealed_base.push("sealed".to_string());
                    self.seals =
                        Some(parse_sealed_node(sub, image_root, &sealed_base).unwrap_or_default());
                    self.props.insert(GearPropType(134), 1);
                }
                "variableStat" => {
                    for stat in sub.object_children() {
                        if let Some(prop) = GearPropType::parse_ci(&stat.name) {
                            if let Some(value) = get_value_f32(Some(stat), 0.0) {
                                self.variable_stat.insert(prop, value);
                            }
                        }
                    }
                }
                "abilityTimeLimited" => {
                    for stat in sub.object_children() {
                        if let Some(prop) = GearPropType::parse_ci(&stat.name) {
                            self.ability_time_limited
                                .insert(prop, get_value_i32(Some(stat), 0));
                        }
                    }
                }
                "onlyUpgrade" => {
                    let upgrade_item_id = child(sub, "0")
                        .map(|n| get_value_i32(Some(n), 0))
                        .unwrap_or(0);
                    self.props.insert(GearPropType(1138), upgrade_item_id);
                }
                "epic" => {
                    if let Some(hs) = child(sub, "hs") {
                        self.epic_hs = Some(convert_to_string(hs));
                    }
                }
                "gatherTool" => {
                    for gather in sub.object_children() {
                        let key = format!("gatherTool_{}", gather.name);
                        if let Some(prop) = GearPropType::parse_exact(&key) {
                            self.props.insert(prop, get_value_i32(Some(gather), 0));
                        }
                    }
                }
                "reqSpecJobs" => {
                    for job in sub.object_children() {
                        self.req_spec_jobs.push(get_value_i32(Some(job), 0));
                    }
                }
                "limitedLabelTooltipName" => {
                    self.limited_label.tooltip_name = convert_to_string(sub);
                }
                "limitedLabelTooltipNameColor" => {
                    self.limited_label.tooltip_name_color = get_value_i32(Some(sub), 0);
                }
                "limitedLabelIconLabelNum" => {
                    self.limited_label.icon_label_num = get_value_i32(Some(sub), 16);
                }
                "limitedLabelGradeTooltip" => {
                    self.limited_label.grade_tooltip = Some(convert_to_string(sub));
                }
                other if other.starts_with("specificTarget") => {
                    if let Some(desc) = child(sub, "desc").and_then(node_text) {
                        if !desc.is_empty() {
                            self.specific_target_desc = Some(desc);
                        }
                    }
                }
                other => {
                    // 원본: 숫자 이름은 건너뛰고, enum 이름은 대소문자 무시 파싱.
                    if other.trim().parse::<i32>().is_err() {
                        if let Some(prop) = GearPropType::parse_ci(other) {
                            if let Some(value) = convert_i32(sub) {
                                self.props.insert(prop, value);
                            }
                        }
                    }
                }
            }
        }
    }

    /// `info/option` — `ItemOption.img` 의 잠재능력.
    fn parse_option(&mut self, sub: &Node, deps: &GearDeps) {
        let Some(item_option) = &deps.item_option else {
            return;
        };
        let mut opt_idx = 0usize;
        for opt_node in sub.object_children() {
            let mut opt_id = 0i32;
            let mut opt_level = 0i32;
            for arg in opt_node.object_children() {
                match arg.name.as_ref() {
                    "option" => opt_id = get_value_i32(Some(arg), 0),
                    "level" => opt_level = get_value_i32(Some(arg), 0),
                    _ => {}
                }
            }
            let code = format!("{opt_id:06}");
            let potential = child(item_option, &code)
                .and_then(|node| wz_db::potential::from_node(node, opt_level));
            if let Some(potential) = potential {
                if opt_idx < self.options.len() {
                    self.options[opt_idx] = Some(potential);
                }
                opt_idx += 1;
            }
        }
    }
}

/// `Gear.starData` — 요구 레벨 경계와 (일반, 슈페리얼) 최대 별.
pub const STAR_DATA: &[[i32; 3]] = &[
    [0, 5, 3],
    [95, 8, 5],
    [108, 10, 8],
    [118, 15, 10],
    [128, 20, 12],
    [138, 30, 15],
];

/// `Gear.AstraSubweaponTable` — `(code%10000)/100` → GearType 값.
///
/// 원본 `Gear.cs` 표 그대로다 (`wz-db::cosmetic_eulo` 의 같은 표와 값이 같아야
/// 하며, 파리티 테스트가 172xxxx 전체를 대조한다).
pub const ASTRA_SUBWEAPON_TABLE: &[(i32, i32)] = &[
    (0, 135220),
    (1, 135221),
    (2, 135222),
    (3, 135223),
    (4, 135224),
    (5, 135225),
    (6, 135226),
    (7, 135227),
    (8, 135370),
    (9, 135229),
    (10, 135228),
    (11, 135290),
    (12, 135291),
    (13, 135292),
    (14, 135297),
    (15, 135297),
    (16, 135297),
    (17, 135297),
    (18, 135297),
    (19, 135297),
    (20, 135293),
    (21, 135200),
    (22, 135210),
    (23, 135240),
    (24, 135310),
    (25, 135294),
    (26, 1099),
    (27, 135295),
    (28, 135296),
    (29, 135270),
    (30, 135300),
    (31, 135340),
    (32, 1099),
    (33, 135250),
    (34, 135401),
    (35, 135330),
    (36, 135260),
    (37, 17237),
    (38, 135320),
    (39, 135400),
    (40, 135350),
    (41, 135403),
    (42, 135360),
    (43, 135404),
    (44, 135402),
    (45, 135380),
    (50, 135283),
    (51, 135284),
    (52, 135286),
    (53, 135287),
    (54, 135288),
];

/// `Gear.GetAstraIndex(loadedAstraSubWeapons, id)`.
pub fn get_astra_index(astra: &BTreeMap<i32, AstraSubWeaponInfo>, id: i32) -> i32 {
    astra.get(&id).map(|info| info.index).unwrap_or(-1)
}

/// `Gear.IsFace` — `^face\d*$` (face/face2/face3 만 해당).
pub fn is_face(gear_type: i32) -> bool {
    matches!(gear_type, 2 | 5 | 8)
}

/// `Gear.IsHair` — `^hair\d*$` (hair/hair2/hair3/hair4).
pub fn is_hair(gear_type: i32) -> bool {
    matches!(gear_type, 3 | 4 | 6 | 7)
}

/// `Gear.IsCosmetic`.
pub fn is_cosmetic(gear_type: i32) -> bool {
    is_hair(gear_type) || is_face(gear_type) || matches!(gear_type, 0 | 1)
}

/// `Gear.IsCashWeapon`.
pub fn is_cash_weapon(gear_type: i32) -> bool {
    gear_type == 170
}

/// `Gear.IsEmblem`.
pub fn is_emblem(gear_type: i32) -> bool {
    matches!(gear_type, 119 | 119020)
}

/// `Gear.IsArmor`.
pub fn is_armor(gear_type: i32) -> bool {
    matches!(gear_type, 100 | 104 | 105 | 106 | 107 | 108 | 110)
}

/// `Gear.IsAccessory`.
pub fn is_accessory(gear_type: i32) -> bool {
    matches!(gear_type, 101 | 102 | 103 | 111 | 112 | 113)
}

/// `Gear.IsTamingMob` — 190..200.
pub fn is_taming_mob(gear_type: i32) -> bool {
    (190..200).contains(&gear_type)
}

/// `Gear.IsEnhanceable`.
pub fn is_enhanceable(gear_type: i32) -> bool {
    !matches!(
        gear_type,
        0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 114 | 166 | 150 | 151 | 1712 | 1713 | 1714 | 180 | 184
    )
}

/// `Gear.CanEnhanceBonusStat`.
pub fn can_enhance_bonus_stat(gear_type: i32) -> bool {
    matches!(
        gear_type,
        101 | 102 | 103 | 112 | 113 | 100 | 110 | 104 | 108 | 105 | 116 | 106 | 107 | 120
    ) || wz_db::is_weapon(gear_type)
}

/// `Gear.CanCustomIllust`.
pub fn can_custom_illust(gear_type: i32) -> bool {
    matches!(
        gear_type,
        0 | 1
            | 3
            | 4
            | 6
            | 7
            | 2
            | 5
            | 8
            | 100
            | 101
            | 102
            | 103
            | 104
            | 105
            | 106
            | 107
            | 108
            | 110
    )
}

/// `Gear.CanPrism`.
pub fn can_prism(gear_type: i32) -> bool {
    matches!(
        gear_type,
        0 | 1 | 100 | 101 | 102 | 103 | 104 | 105 | 106 | 107 | 108 | 110 | 109 | 170
    ) || wz_db::is_weapon(gear_type)
}

/// `Gear.IsMechanicGear` — 161..=165.
pub fn is_mechanic_gear(gear_type: i32) -> bool {
    (161..=165).contains(&gear_type)
}

/// `Gear.IsDragonGear` — 194..=197.
pub fn is_dragon_gear(gear_type: i32) -> bool {
    (194..=197).contains(&gear_type)
}

/// `Gear.SpecialCanPotential`.
pub fn special_can_potential(gear_type: i32) -> bool {
    matches!(
        gear_type,
        1098 | 1099 | 134 | 135200 | 135210 | 135230 | 135240 | 135250 | 135260 | 135270 | 119
    )
}

/// `Gear.IsEpicPropType`.
pub fn is_epic_prop_type(prop: GearPropType) -> bool {
    matches!(
        prop,
        INC_PAD | INC_MAD | INC_STR | INC_DEX | INC_INT | INC_LUK
    )
}

/// `Gear.IsV5SupportPropType`.
pub fn is_v5_support_prop_type(prop: GearPropType) -> bool {
    !matches!(
        prop,
        INC_MDD | INC_MDDR | INC_ACC | INC_ACCR | INC_EVA | INC_EVAR
    )
}

/// `Gear.GetPropTypeWeight`.
pub fn get_prop_type_weight(prop: GearPropType) -> i32 {
    if prop.value() < 100 {
        match prop {
            INC_STR | INC_DEX | INC_INT | INC_LUK | INC_PAD | INC_MAD | INC_SPEED | INC_JUMP => {
                return 1
            }
            INC_MHP | INC_MMP => return 100,
            INC_PDD_MDD | INC_PDD => return 10,
            INC_PAD_MAD | INC_AD => return 2,
            INC_MHP_MMP => return 200,
            _ => {}
        }
    }
    i32::MAX
}

/// `object` 값 — `Gear.CombineProperties(IEnumerable<KeyValuePair<GearPropType, object>>)`
/// 의 박싱된 값.
///
/// 실사용처는 `int` 만 넘기지만, 원본 시그니처가 `object` 라 `incAllStat`
/// 분기에서 `(int)prop.Value` 언박싱이 실패할 수 있다. 그 실패는
/// [`CombinePropertiesError::NotInt`] 로 돌려준다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PropValue {
    Int(i32),
    Float(f32),
    Double(f64),
}

impl PropValue {
    /// `(int)value` — `int` 가 아니면 `None` (원본은 `InvalidCastException`).
    pub fn as_int(self) -> Option<i32> {
        match self {
            Self::Int(value) => Some(value),
            Self::Float(_) | Self::Double(_) => None,
        }
    }

    /// `object.Equals(a, b)` — 박싱된 값의 타입까지 같아야 참이다.
    pub fn equals(self, other: Self) -> bool {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => a == b,
            // `float.Equals` 는 NaN 끼리도 참이다.
            (Self::Float(a), Self::Float(b)) => a == b || (a.is_nan() && b.is_nan()),
            (Self::Double(a), Self::Double(b)) => a == b || (a.is_nan() && b.is_nan()),
            _ => false,
        }
    }
}

/// `Gear.CombineProperties` 가 실패하는 경우.
///
/// 원본은 `SortedDictionary.Add` 의 중복 키 예외와 `(int)object` 언박싱
/// 예외를 던진다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombinePropertiesError {
    /// 입력에 같은 `GearPropType` 이 두 번 있다 (`SortedDictionary.Add`).
    DuplicateKey(GearPropType),
    /// 언박싱한 값이 `int` 가 아니다 (`(int)prop.Value`). V1 은 `incAllStat`,
    /// V2 는 `incAllStat` 또는 `incMHP`.
    NotInt(GearPropType),
}

impl std::fmt::Display for CombinePropertiesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateKey(prop) => write!(f, "중복 속성 키: {}", prop.value()),
            Self::NotInt(prop) => write!(f, "int 가 아닌 속성 값: {}", prop.value()),
        }
    }
}

impl std::error::Error for CombinePropertiesError {}

// `CombineProperties` 가 만드는 합성 키 (GearPropType.cs 값).
const INC_STR: GearPropType = GearPropType::named("incSTR");
const INC_DEX: GearPropType = GearPropType::named("incDEX");
const INC_INT: GearPropType = GearPropType::named("incINT");
const INC_LUK: GearPropType = GearPropType::named("incLUK");
const INC_AD: GearPropType = GearPropType::named("incAD");
const INC_SPEED: GearPropType = GearPropType::named("incSpeed");
const INC_JUMP: GearPropType = GearPropType::named("incJump");
const INC_MDDR: GearPropType = GearPropType::named("incMDDr");
const INC_ACCR: GearPropType = GearPropType::named("incACCr");
const INC_EVAR: GearPropType = GearPropType::named("incEVAr");
const INC_ALL_STAT_MHP25: GearPropType = GearPropType::named("incAllStat_incMHP25");
const INC_ALL_STAT_MHP50_MMP50: GearPropType = GearPropType::named("incAllStat_incMHP50_incMMP50");
const INC_ALL_STAT: GearPropType = GearPropType::named("incAllStat");
const INC_MHP_MMP: GearPropType = GearPropType::named("incMHP_incMMP");
const INC_MHPR_MMPR: GearPropType = GearPropType::named("incMHPr_incMMPr");
const INC_MHP: GearPropType = GearPropType::named("incMHP");
const INC_MHPR: GearPropType = GearPropType::named("incMHPr");
const INC_MMP: GearPropType = GearPropType::named("incMMP");
const INC_MMPR: GearPropType = GearPropType::named("incMMPr");
const INC_MDF: GearPropType = GearPropType::named("incMDF");
const INC_PAD_MAD: GearPropType = GearPropType::named("incPAD_incMAD");
const INC_PAD: GearPropType = GearPropType::named("incPAD");
const INC_MAD: GearPropType = GearPropType::named("incMAD");
const INC_PDD_MDD: GearPropType = GearPropType::named("incPDD_incMDD");
const INC_PDD: GearPropType = GearPropType::named("incPDD");
const INC_MDD: GearPropType = GearPropType::named("incMDD");
const INC_ACC_EVA: GearPropType = GearPropType::named("incACC_incEVA");
const INC_ACC: GearPropType = GearPropType::named("incACC");
const INC_EVA: GearPropType = GearPropType::named("incEVA");

/// `Gear.CombineProperties(IEnumerable<KeyValuePair<GearPropType, int>>)`.
///
/// 툴팁에서 `incAllStat`+`incMHP` 같은 쌍을 `incAllStat_incMHP25`,
/// `incMHP_incMMP` 같은 합성 속성으로 접는다. 입력은 `Gear.Props` 처럼
/// 키가 유일한 맵이다. 출력은 `SortedDictionary` 와 같이 **키 오름차순**.
pub fn combine_properties(props: &BTreeMap<GearPropType, i32>) -> Vec<(GearPropType, i32)> {
    let wrapped: BTreeMap<GearPropType, PropValue> = props
        .iter()
        .map(|(prop, value)| (*prop, PropValue::Int(*value)))
        .collect();
    // int 입력은 모든 값이 int 라 `NotInt` 가 날 수 없다.
    let combined = combine_object_map(&wrapped).expect("int 값은 항상 int");
    combined
        .into_iter()
        .map(|(prop, value)| {
            // 원본 `Convert.ToInt32(kv.Value)` — 여기서는 항상 int 다.
            (prop, value.as_int().unwrap_or(0))
        })
        .collect()
}

/// `Gear.CombineProperties(IEnumerable<KeyValuePair<GearPropType, object>>)`.
///
/// 입력은 **순서 있는 쌍 목록**이다. 원본 `SortedDictionary.Add` 처럼 중복
/// 키는 [`CombinePropertiesError::DuplicateKey`] 로 실패한다.
pub fn combine_properties_object(
    props: &[(GearPropType, PropValue)],
) -> Result<Vec<(GearPropType, PropValue)>, CombinePropertiesError> {
    let mut prop_cache = BTreeMap::new();
    for (prop, value) in props {
        if prop_cache.insert(*prop, *value).is_some() {
            return Err(CombinePropertiesError::DuplicateKey(*prop));
        }
    }
    Ok(combine_object_map(&prop_cache)?.into_iter().collect())
}

/// 원본 `CombineProperties` 본문. `prop_cache` 는 이미 정렬·중복 제거된 상태.
fn combine_object_map(
    prop_cache: &BTreeMap<GearPropType, PropValue>,
) -> Result<BTreeMap<GearPropType, PropValue>, CombinePropertiesError> {
    let mut combined: BTreeMap<GearPropType, PropValue> = BTreeMap::new();
    for (prop, value) in prop_cache {
        match *prop {
            INC_ALL_STAT => {
                if combined.contains_key(&INC_ALL_STAT_MHP25)
                    || combined.contains_key(&INC_ALL_STAT_MHP50_MMP50)
                {
                    continue;
                }
                // 원본은 `propCache.TryGetValue(incMHP, ...)` 가 성공한 뒤에만
                // `(int)prop.Value` 를 언박싱한다.
                if let Some(mhp) = prop_cache.get(&INC_MHP) {
                    let stat = value
                        .as_int()
                        .ok_or(CombinePropertiesError::NotInt(*prop))?;
                    let all_stat_mhp25 = PropValue::Int(stat.wrapping_mul(25));
                    let all_stat_mhp50 = PropValue::Int(stat.wrapping_mul(50));
                    if all_stat_mhp25.equals(*mhp) && !prop_cache.contains_key(&INC_MMP) {
                        combined.insert(INC_ALL_STAT_MHP25, *value);
                        continue;
                    }
                    if all_stat_mhp50.equals(*mhp)
                        && prop_cache
                            .get(&INC_MMP)
                            .is_some_and(|mmp| all_stat_mhp50.equals(*mmp))
                    {
                        combined.insert(INC_ALL_STAT_MHP50_MMP50, *value);
                        continue;
                    }
                }
                combined.insert(*prop, *value);
            }
            INC_MHP | INC_MMP => {
                // `case incMHP:` 는 11 이 있으면 먼저 빠지고 `case incMMP:` 로 간다.
                if *prop == INC_MHP && combined.contains_key(&INC_ALL_STAT_MHP25) {
                    continue;
                }
                if combined.contains_key(&INC_MHP_MMP)
                    || combined.contains_key(&INC_ALL_STAT_MHP50_MMP50)
                {
                    continue;
                }
                let other = if *prop == INC_MHP { INC_MMP } else { INC_MHP };
                if let Some(other_value) = prop_cache.get(&other) {
                    if value.equals(*other_value)
                        && !combined.contains_key(&INC_ALL_STAT_MHP50_MMP50)
                    {
                        combined.insert(INC_MHP_MMP, *value);
                        continue;
                    }
                }
                combined.insert(*prop, *value);
            }
            INC_MHPR | INC_MMPR => {
                if combined.contains_key(&INC_MHPR_MMPR) {
                    continue;
                }
                let other = if *prop == INC_MHPR {
                    INC_MMPR
                } else {
                    INC_MHPR
                };
                if let Some(other_value) = prop_cache.get(&other) {
                    if value.equals(*other_value) {
                        combined.insert(INC_MHPR_MMPR, *value);
                        continue;
                    }
                }
                combined.insert(*prop, *value);
            }
            INC_PAD | INC_MAD => {
                if combined.contains_key(&INC_PAD_MAD) {
                    continue;
                }
                let other = if *prop == INC_PAD { INC_MAD } else { INC_PAD };
                if let Some(other_value) = prop_cache.get(&other) {
                    if value.equals(*other_value) {
                        combined.insert(INC_PAD_MAD, *value);
                        continue;
                    }
                }
                combined.insert(*prop, *value);
            }
            INC_PDD | INC_MDD => {
                if combined.contains_key(&INC_PDD_MDD) {
                    continue;
                }
                let other = if *prop == INC_PDD { INC_MDD } else { INC_PDD };
                if let Some(other_value) = prop_cache.get(&other) {
                    if value.equals(*other_value) {
                        combined.insert(INC_PDD_MDD, *value);
                        continue;
                    }
                }
                combined.insert(*prop, *value);
            }
            INC_ACC | INC_EVA => {
                if combined.contains_key(&INC_ACC_EVA) {
                    continue;
                }
                let other = if *prop == INC_ACC { INC_EVA } else { INC_ACC };
                if let Some(other_value) = prop_cache.get(&other) {
                    if value.equals(*other_value) {
                        combined.insert(INC_ACC_EVA, *value);
                        continue;
                    }
                }
                combined.insert(*prop, *value);
            }
            _ => {
                combined.insert(*prop, *value);
            }
        }
    }
    Ok(combined)
}

/// `Gear.CombinePropertiesV2` 결과 값.
///
/// 원본은 `object` 를 그대로 넘기지만 `incAllStat_incMHP`·`incAllStat_incMHP_incMMP`
/// 두 키만은 `List<int>{올스탯, HP}` 를 담는다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CombinedPropValue {
    /// 입력 값 그대로(또는 쌍을 접은 한쪽 값).
    Value(PropValue),
    /// `List<int>{ (int)incAllStat, (int)incMHP }`.
    AllStatHp { all_stat: i32, hp: i32 },
}

const INC_ALL_STAT_MHP: GearPropType = GearPropType::named("incAllStat_incMHP");
const INC_ALL_STAT_MHP_MMP: GearPropType = GearPropType::named("incAllStat_incMHP_incMMP");

/// `Gear.CombinePropertiesV2(IEnumerable<KeyValuePair<GearPropType, object>>)` 의 int 판.
///
/// 원본 seotbeo `a718a32`(릴리스 `m26111600`)에서 세트 툴팁용으로 들어왔다.
/// [`combine_properties`] 와 달리 `incAllStat` 는 HP 가 올스탯×25 가 아니어도
/// `incMHP` 와 묶인다. 출력은 키 오름차순.
pub fn combine_properties_v2(
    props: &BTreeMap<GearPropType, i32>,
) -> Vec<(GearPropType, CombinedPropValue)> {
    let wrapped: BTreeMap<GearPropType, PropValue> = props
        .iter()
        .map(|(prop, value)| (*prop, PropValue::Int(*value)))
        .collect();
    // int 입력은 언박싱이 실패하지 않는다. 실패 경로가 없으니 빈 결과로 대신한다.
    combine_v2_map(&wrapped)
        .map(|combined| combined.into_iter().collect())
        .unwrap_or_default()
}

/// `Gear.CombinePropertiesV2(IEnumerable<KeyValuePair<GearPropType, object>>)`.
///
/// 입력은 순서 있는 쌍 목록이다. 중복 키는 원본 `SortedDictionary.Add` 처럼
/// [`CombinePropertiesError::DuplicateKey`], `(int)` 언박싱 실패는
/// [`CombinePropertiesError::NotInt`] 로 돌려준다.
pub fn combine_properties_v2_object(
    props: &[(GearPropType, PropValue)],
) -> Result<Vec<(GearPropType, CombinedPropValue)>, CombinePropertiesError> {
    let mut prop_cache = BTreeMap::new();
    for (prop, value) in props {
        if prop_cache.insert(*prop, *value).is_some() {
            return Err(CombinePropertiesError::DuplicateKey(*prop));
        }
    }
    Ok(combine_v2_map(&prop_cache)?.into_iter().collect())
}

/// 원본 `CombinePropertiesV2` 본문. 합성 키는 모두 원래 키보다 번호가 작아
/// 먼저 처리되므로 `combinedProps.Add` 가 겹치는 일은 없다.
fn combine_v2_map(
    prop_cache: &BTreeMap<GearPropType, PropValue>,
) -> Result<BTreeMap<GearPropType, CombinedPropValue>, CombinePropertiesError> {
    let mut combined: BTreeMap<GearPropType, CombinedPropValue> = BTreeMap::new();
    // 짝이 같은 값이면 합성 키 하나로 접는다(`incMHPr`/`incPAD`/`incPDD`/`incACC` 계열).
    fn pair(
        combined: &mut BTreeMap<GearPropType, CombinedPropValue>,
        prop_cache: &BTreeMap<GearPropType, PropValue>,
        prop: GearPropType,
        value: PropValue,
        (left, right, merged): (GearPropType, GearPropType, GearPropType),
    ) {
        if combined.contains_key(&merged) {
            return;
        }
        let other = if prop == left { right } else { left };
        if prop_cache.get(&other).is_some_and(|o| value.equals(*o)) {
            combined.insert(merged, CombinedPropValue::Value(value));
            return;
        }
        combined.insert(prop, CombinedPropValue::Value(value));
    }
    let as_int = |prop: GearPropType, value: PropValue| {
        value.as_int().ok_or(CombinePropertiesError::NotInt(prop))
    };
    for (&prop, &value) in prop_cache {
        match prop {
            INC_ALL_STAT => {
                if combined.contains_key(&INC_ALL_STAT_MHP)
                    || combined.contains_key(&INC_ALL_STAT_MHP_MMP)
                {
                    continue;
                }
                let mhp = prop_cache.get(&INC_MHP).copied();
                let mmp = prop_cache.get(&INC_MMP).copied();
                if let (Some(mhp), None) = (mhp, mmp) {
                    // `new List<int>() { (int)prop.Value, (int)obj }` — 올스탯을 먼저 언박싱한다.
                    let all_stat = as_int(prop, value)?;
                    let hp = as_int(INC_MHP, mhp)?;
                    combined.insert(
                        INC_ALL_STAT_MHP,
                        CombinedPropValue::AllStatHp { all_stat, hp },
                    );
                    continue;
                }
                if let (Some(mhp), Some(mmp)) = (mhp, mmp) {
                    if mhp.equals(mmp) {
                        let all_stat = as_int(prop, value)?;
                        let hp = as_int(INC_MHP, mhp)?;
                        combined.insert(
                            INC_ALL_STAT_MHP_MMP,
                            CombinedPropValue::AllStatHp { all_stat, hp },
                        );
                        continue;
                    }
                }
                combined.insert(prop, CombinedPropValue::Value(value));
            }
            INC_MHP | INC_MMP => {
                // `case incMHP:` 는 `incAllStat_incMHP` 가 있으면 빠지고 `case incMMP:` 로 간다.
                if prop == INC_MHP && combined.contains_key(&INC_ALL_STAT_MHP) {
                    continue;
                }
                if combined.contains_key(&INC_MHP_MMP)
                    || combined.contains_key(&INC_ALL_STAT_MHP_MMP)
                {
                    continue;
                }
                let other = if prop == INC_MHP { INC_MMP } else { INC_MHP };
                if prop_cache.get(&other).is_some_and(|o| value.equals(*o)) {
                    combined.insert(INC_MHP_MMP, CombinedPropValue::Value(value));
                    continue;
                }
                combined.insert(prop, CombinedPropValue::Value(value));
            }
            INC_MHPR | INC_MMPR => pair(
                &mut combined,
                prop_cache,
                prop,
                value,
                (INC_MHPR, INC_MMPR, INC_MHPR_MMPR),
            ),
            INC_PAD | INC_MAD => pair(
                &mut combined,
                prop_cache,
                prop,
                value,
                (INC_PAD, INC_MAD, INC_PAD_MAD),
            ),
            INC_PDD | INC_MDD => pair(
                &mut combined,
                prop_cache,
                prop,
                value,
                (INC_PDD, INC_MDD, INC_PDD_MDD),
            ),
            INC_ACC | INC_EVA => pair(
                &mut combined,
                prop_cache,
                prop,
                value,
                (INC_ACC, INC_EVA, INC_ACC_EVA),
            ),
            _ => {
                combined.insert(prop, CombinedPropValue::Value(value));
            }
        }
    }
    Ok(combined)
}

/// `Gear.Compare(gear, originGear)` — 같은 ID 의 속성 가중 차이.
pub fn gear_compare(
    props: &BTreeMap<GearPropType, i32>,
    origin: &BTreeMap<GearPropType, i32>,
) -> i32 {
    let mut diff = 0i64;
    for (prop, value) in props {
        let origin_value = origin.get(prop).copied().unwrap_or(0);
        diff += round_weighted(*value - origin_value, get_prop_type_weight(*prop));
    }
    for (prop, value) in origin {
        if !props.contains_key(prop) {
            diff -= round_weighted(*value, get_prop_type_weight(*prop));
        }
    }
    i32::try_from(diff).unwrap_or(if diff < 0 { i32::MIN } else { i32::MAX })
}

/// `Gear.Compare(gear)` — 표준 속성 대비.
pub fn gear_diff(
    props: &BTreeMap<GearPropType, i32>,
    standard: &BTreeMap<GearPropType, i32>,
) -> i32 {
    gear_compare(props, standard)
}

/// `(int)Math.Round(value / (double)weight)` — banker's rounding.
fn round_weighted(value: i32, weight: i32) -> i64 {
    let ratio = f64::from(value) / f64::from(weight);
    ratio.round_ties_even() as i64
}

/// 장비 노드 텍스트 `^(\d{8})\.img$` 에서 ID 파싱.
pub fn parse_gear_id(text: &str) -> Option<i32> {
    let id = text.strip_suffix(".img")?;
    if id.len() == 8 && id.bytes().all(|b| b.is_ascii_digit()) {
        id.parse::<i32>().ok()
    } else {
        None
    }
}

/// `info` 아이콘 교체에서 쓰는 설치 아이템(0380.img) 아이콘.
fn install_icon(deps: &GearDeps, image: &str, name: &str) -> BitmapOriginRef {
    let Some(root) = &deps.install_380 else {
        return BitmapOriginRef::default();
    };
    let Some(icon) = child(root, image)
        .and_then(|n| child(n, "info"))
        .and_then(|n| child(n, name))
    else {
        return BitmapOriginRef::default();
    };
    bitmap_origin(root, &[image.to_string(), "info".to_string()], icon)
}

fn is_uol_or_png(node: &Node) -> bool {
    matches!(
        node.value,
        Some(ImageValue::Uol(_)) | Some(ImageValue::Png(_))
    )
}

/// `Convert.ToInt32(node.Value)` — 변환 불가면 `None` (원본은 예외).
fn convert_i32(node: &Node) -> Option<i32> {
    match &node.value {
        None | Some(ImageValue::Null) | Some(ImageValue::Property(_)) => Some(0),
        Some(ImageValue::Int(v)) => Some(*v),
        Some(ImageValue::Short(v)) => Some(i32::from(*v)),
        Some(ImageValue::Uint(v)) => Some(*v as i32),
        Some(ImageValue::Long(v)) => i32::try_from(*v).ok(),
        Some(ImageValue::Float(_)) | Some(ImageValue::Double(_)) => {
            Some(get_value_i32(Some(node), 0))
        }
        Some(ImageValue::Str(text)) | Some(ImageValue::Uol(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

/// `Gear` 을 JSON 으로 — CLI(`wz gear-model`)와 파리티 테스트 공용.
///
/// `destiny`/`astra` 는 `GetMaxStar`/`GetGenesisSkillList` 에만 쓰인다.
pub fn gear_model_json(
    gear: &Gear,
    destiny: &BTreeMap<i32, Vec<i32>>,
    astra: &BTreeMap<i32, AstraSubWeaponInfo>,
) -> serde_json::Value {
    let props: Vec<serde_json::Value> = gear
        .props
        .iter()
        .map(|(prop, value)| {
            serde_json::json!({
                "value": prop.value(),
                "name": prop.name(),
                "v": value,
            })
        })
        .collect();
    let variable_stat: Vec<serde_json::Value> = gear
        .variable_stat
        .iter()
        .map(|(prop, value)| {
            serde_json::json!({
                "value": prop.value(),
                "name": prop.name(),
                // f32 의 최단 왕복 문자열은 .NET Core 3.0+ 와 같다.
                "v": format!("{value}"),
            })
        })
        .collect();
    let ability_time_limited: Vec<serde_json::Value> = gear
        .ability_time_limited
        .iter()
        .map(|(prop, value)| {
            serde_json::json!({
                "value": prop.value(),
                "name": prop.name(),
                "v": value,
            })
        })
        .collect();
    let standard_props = gear.standard_props.as_ref().map(|standard| {
        standard
            .iter()
            .map(|(prop, value)| {
                serde_json::json!({
                    "value": prop.value(),
                    "name": prop.name(),
                    "v": value,
                })
            })
            .collect::<Vec<_>>()
    });

    // `json!` 매크로 재귀 한도를 넘지 않도록 세 덩어리로 나눠 합친다.
    let mut value = serde_json::json!({
        "id": gear.item_id,
        "type_code": gear.gear_type,
        "grade": gear.grade.code(),
        "grade_name": gear.grade.name(),
        "addition_grade": gear.addition_grade.code(),
        "state": gear.state.code(),
        "state_name": gear.state.name(),
        "options": gear.options.iter().map(potential_json).collect::<Vec<_>>(),
        "additional_options": gear.additional_options.iter().map(potential_json).collect::<Vec<_>>(),
        "alien_stone_slot": gear.alien_stone_slot.as_ref().map(|stone| {
            serde_json::json!({ "grade": stone.grade.code(), "grade_name": stone.grade.name() })
        }),
        "limited_label": {
            "tooltip_name": gear.limited_label.tooltip_name,
            "tooltip_name_color": gear.limited_label.tooltip_name_color,
            "icon_label_num": gear.limited_label.icon_label_num,
            "grade_tooltip": gear.limited_label.grade_tooltip,
        },
        "star": gear.star,
        "scroll_up": gear.scroll_up,
        "hammer": gear.hammer,
        "has_tuc": gear.has_tuc,
        "platinum_hammer": gear.platinum_hammer,
        "can_potential": gear.can_potential,
        "epic_hs": gear.epic_hs,
        "specific_target_desc": gear.specific_target_desc,
        "fix_level": gear.fix_level,
        "levels": gear.levels.as_ref().map(|levels| {
            levels.iter().map(gear_level_json).collect::<Vec<_>>()
        }),
        "seals": gear.seals.as_ref().map(|seals| {
            seals.iter().map(seal_json).collect::<Vec<_>>()
        }),
    });
    let rest = serde_json::json!({
        "additions": gear.additions.iter().map(addition_json).collect::<Vec<_>>(),
        "addition_hide_desc": gear.addition_hide_desc,
        "props": props,
        "variable_stat": variable_stat,
        "ability_time_limited": ability_time_limited,
        "req_spec_jobs": gear.req_spec_jobs,
        "standard_props": standard_props,
        "diff": gear.diff(),
    });
    let tail = serde_json::json!({
        "cash": gear.cash(),
        "time_limited": gear.time_limited(),
        "epic": gear.epic(),
        "is_genesis_weapon": gear.is_genesis_weapon(),
        "gender": get_gender(gear.item_id),
        "cosmetic_gender": get_cosmetic_gender(gear.item_id),
        "max_star": gear.get_max_star(destiny, astra),
        "genesis_skills": gear.get_genesis_skill_list(destiny),
        "icon": origin_json(&gear.icon),
        "icon_raw": origin_json(&gear.icon_raw),
        "sample": origin_json(&gear.sample),
        "tool_tip_preview": gear.tool_tip_preview.as_ref().map(origin_json),
        "illusion_ring_preview": gear.illusion_ring_preview.as_ref().map(origin_json),
    });
    if let Some(object) = value.as_object_mut() {
        object.extend(rest.as_object().cloned().unwrap_or_default());
        object.extend(tail.as_object().cloned().unwrap_or_default());
    }
    value
}

fn potential_json(potential: &Option<PotentialOption>) -> serde_json::Value {
    match potential {
        Some(potential) => serde_json::json!({
            "code": potential.code,
            "option_type": potential.option_type,
            "req_level": potential.req_level,
            "weight": potential.weight,
            "summary": potential.summary,
        }),
        None => serde_json::Value::Null,
    }
}

fn addition_json(addition: &Addition) -> serde_json::Value {
    let con_type = addition.con_type.map(|prop| prop.value()).unwrap_or(0);
    serde_json::json!({
        "type": addition.addition_type.map(|t| t.name()),
        "con_type": con_type,
        "con_value": addition.con_value,
        "props": addition.props.iter()
            .map(|(key, value)| serde_json::json!([key, value]))
            .collect::<Vec<_>>(),
    })
}

fn seal_json(seal: &GearSealedInfo) -> serde_json::Value {
    serde_json::json!({
        "level": seal.level,
        "exp": seal.exp,
        "has_icon": seal.has_icon,
        "bonus_props": seal.bonus_props.iter().map(|(prop, value)| serde_json::json!({
            "value": prop.value(),
            "name": prop.name(),
            "v": value,
        })).collect::<Vec<_>>(),
        "icon": seal.icon.as_ref().map(origin_json),
        "icon_raw": seal.icon_raw.as_ref().map(origin_json),
    })
}

fn origin_json(frame: &BitmapOriginRef) -> serde_json::Value {
    let png = frame.png.as_ref();
    serde_json::json!({
        "has_png": png.is_some(),
        "width": png.map(|p| p.width).unwrap_or(0),
        "height": png.map(|p| p.height).unwrap_or(0),
        "origin_x": frame.origin.0,
        "origin_y": frame.origin.1,
    })
}

/// `CharaSimLoader.LoadDestinyWeapons` — `UI/UIWeaponQuest.img`.
///
/// `UI` 그룹 첫 `*_000.wz` 에서 이미지를 찾는다.
pub fn load_destiny_weapons(data_root: &Path) -> BTreeMap<i32, Vec<i32>> {
    // 파싱 규칙은 통합 로더와 공유한다([`crate::chara_loader`]).
    // 원본처럼 이미지가 없으면 빈 사전이다.
    let Some(root) = load_group_image(&data_root.join("UI"), "UIWeaponQuest.img") else {
        return BTreeMap::new();
    };
    crate::chara_loader::destiny_weapons_from_image(&root)
}

/// `CharaSimLoader.LoadAstraSubWeapons` — `Etc/SubWeaponTransferData.img/Job`.
pub fn load_astra_sub_weapons(data_root: &Path) -> BTreeMap<i32, AstraSubWeaponInfo> {
    // 파싱 규칙은 통합 로더와 공유한다([`crate::chara_loader`]).
    let Some(root) = load_group_image(&data_root.join("Etc"), "SubWeaponTransferData.img") else {
        return BTreeMap::new();
    };
    if child(&root, "Job").is_none() {
        return BTreeMap::new();
    }
    crate::chara_loader::astra_sub_weapons_from_image(&root)
}

/// 데이터 루트 아래 `*.wz` 파일들에서 이미지 하나를 찾는다.
///
/// `Etc` 처럼 이미지가 `Etc_002.wz` 에도 있을 수 있어 `_000` 만 보지 않는다.
fn load_group_image(dir: &Path, image_name: &str) -> Option<Node> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext == "wz")
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .find_map(|path| load_named_image(&path, image_name))
}

/// WZ 파일 하나에서 지정 이미지를 파싱한다.
fn load_named_image(path: &Path, image_name: &str) -> Option<Node> {
    let archive = WzArchive::open(path).ok()?;
    let tree = archive.read_tree().ok()?;
    let entry = tree
        .root
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some(image_name))?;
    let offset = entry.offset?;
    let mut node = archive.parse_image_at(offset).ok()?;
    node.name = Arc::from(image_name);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::Vec2;

    fn leaf(name: &str, value: ImageValue) -> Node {
        let mut node = Node::new(name);
        node.value = Some(value);
        node
    }

    fn parent(name: &str, children: Vec<Node>) -> Node {
        let mut node = Node::new(name);
        node.children = children;
        node
    }

    fn int(name: &str, value: i32) -> Node {
        leaf(name, ImageValue::Int(value))
    }

    fn png(name: &str, w: i32, h: i32) -> Node {
        leaf(
            name,
            ImageValue::Png(wz_core::image::PngRef {
                width: w,
                height: h,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 1,
                offset: 0,
                sub_property: None,
            }),
        )
    }

    #[test]
    fn parses_gear_id_like_regex() {
        assert_eq!(parse_gear_id("01000000.img"), Some(1_000_000));
        assert_eq!(parse_gear_id("0100000.img"), None);
        assert_eq!(parse_gear_id("010000000.img"), None);
        assert_eq!(parse_gear_id("abcdefgh.img"), None);
        assert_eq!(parse_gear_id("01000000"), None);
    }

    #[test]
    fn create_from_node_reads_props_and_potential() {
        let option_root = parent(
            "ItemOption.img",
            vec![parent(
                "100000",
                vec![
                    parent(
                        "info",
                        vec![
                            int("optionType", 10),
                            int("reqLevel", 100),
                            int("weight", 3),
                            leaf("string", ImageValue::Str("#incSTR#".into())),
                        ],
                    ),
                    parent("level", vec![parent("1", vec![int("incSTR", 5)])]),
                ],
            )],
        );
        let root = parent(
            "01000000.img",
            vec![parent(
                "info",
                vec![
                    png("icon", 20, 30),
                    int("tuc", 3),
                    int("reqLevel", 120),
                    int("onlyUpgrade", 1),
                    parent("maxLevel", vec![]),
                    parent(
                        "option",
                        vec![parent("0", vec![int("option", 100000), int("level", 1)])],
                    ),
                    parent("butterfly", vec![]),
                ],
            )],
        );
        let deps = GearDeps {
            item_option: Some(option_root),
            ..Default::default()
        };
        let gear = Gear::create_from_node(&root, &[], &root, &deps).expect("장비여야 한다");
        assert_eq!(gear.item_id, 1_000_000);
        assert_eq!(gear.gear_type, 100);
        assert!(gear.has_tuc);
        assert!(gear.can_potential);
        assert_eq!(gear.options[0].as_ref().unwrap().code, 100000);
        assert_eq!(
            gear.options[0].as_ref().unwrap().summary.as_deref(),
            Some("5#"),
            "원본 Replace(\"#incSTR\") 는 끝의 # 를 남긴다"
        );
        // `onlyUpgrade` 는 1138 로 들어간다.
        assert_eq!(gear.props.get(&GearPropType(1138)), Some(&0));
        // 기본 요구조건 6종.
        for prop in [1005, 1000, 1001, 1002, 1003, 1004] {
            assert!(gear.props.contains_key(&GearPropType(prop)), "{prop}");
        }
        // 표준 속성은 한시 속성 반영 전 스냅샷.
        assert_eq!(gear.standard_props.as_ref().unwrap(), &gear.props);
        assert_eq!(gear.icon.png.as_ref().unwrap().width, 20);
        // iconRaw 가 없으면 icon 을 복제한다.
        assert_eq!(gear.icon_raw.origin, (0, 0));
        assert!(gear.icon_raw.png.is_some());
    }

    #[test]
    fn time_limited_and_grade_and_diff() {
        let root = parent(
            "01000001.img",
            vec![parent(
                "info",
                vec![
                    int("tuc", 5),
                    int("fixedGrade", 3),
                    int("superiorEqp", 1),
                    parent(
                        "abilityTimeLimited",
                        vec![int("incSTR", 10), int("incMHP", 100)],
                    ),
                ],
            )],
        );
        let gear =
            Gear::create_from_node(&root, &[], &root, &GearDeps::default()).expect("장비여야 한다");
        assert_eq!(gear.grade, GearGrade::A);
        // 한시 속성이 실제 props 에 더해진다.
        assert_eq!(gear.props.get(&GearPropType(3)), Some(&10));
        assert_eq!(gear.props.get(&GearPropType::named("incMHP")), Some(&100));
        assert_eq!(gear.props.get(&GearPropType(1133)), Some(&1));
        // 표준 속성은 반영 전이므로 diff 는 가중치 합이다.
        assert_eq!(gear.diff(), 10 + 1);
        assert_eq!(
            gear.get_max_star(&BTreeMap::new(), &BTreeMap::new()),
            3,
            "reqLevel 0 + superiorEqp 는 starData[0][2]"
        );
    }

    #[test]
    fn genesis_skill_and_astra_max_star() {
        let root = parent(
            "01302000.img",
            vec![parent("info", vec![int("setItemID", 886), int("tuc", 8)])],
        );
        let gear =
            Gear::create_from_node(&root, &[], &root, &GearDeps::default()).expect("장비여야 한다");
        assert!(gear.is_genesis_weapon());
        assert_eq!(
            gear.get_genesis_skill_list(&BTreeMap::new()),
            vec![80002632, 80002633]
        );
        let mut destiny = BTreeMap::new();
        destiny.insert(1, vec![1_302_000]);
        assert_eq!(
            gear.get_genesis_skill_list(&destiny),
            vec![80003873, 80003874]
        );
        assert_eq!(gear.get_max_star(&destiny, &BTreeMap::new()), 22);

        let mut phase2 = BTreeMap::new();
        phase2.insert(2, vec![1_302_000]);
        let mut table = BTreeMap::new();
        table.insert(
            1_302_000,
            AstraSubWeaponInfo {
                id: 1_302_000,
                index: 2,
                job: 112,
            },
        );
        assert_eq!(gear.get_max_star(&phase2, &table), 25);
    }

    #[test]
    fn machine_and_dragon_gear_have_no_star() {
        let root = parent(
            "01610000.img",
            vec![parent("info", vec![int("tuc", 5), int("reqLevel", 150)])],
        );
        let gear =
            Gear::create_from_node(&root, &[], &root, &GearDeps::default()).expect("장비여야 한다");
        assert!(is_mechanic_gear(gear.gear_type));
        assert!(!gear.can_potential);
        assert_eq!(gear.get_max_star(&BTreeMap::new(), &BTreeMap::new()), 0);
    }

    #[test]
    fn special_target_and_limited_label() {
        let root = parent(
            "01000002.img",
            vec![parent(
                "info",
                vec![
                    leaf("limitedLabelTooltipName", ImageValue::Str("X".into())),
                    int("limitedLabelTooltipNameColor", 5),
                    int("limitedLabelIconLabelNum", 9),
                    leaf("limitedLabelGradeTooltip", ImageValue::Str("Y".into())),
                    parent(
                        "specificTargetJob",
                        vec![leaf("desc", ImageValue::Str("히어로".into()))],
                    ),
                    parent(
                        "addition",
                        vec![
                            parent("boss", vec![leaf("damage", ImageValue::Int(10))]),
                            leaf("hideDesc", ImageValue::Int(1)),
                        ],
                    ),
                ],
            )],
        );
        let gear =
            Gear::create_from_node(&root, &[], &root, &GearDeps::default()).expect("장비여야 한다");
        assert_eq!(gear.limited_label.tooltip_name, "X");
        assert_eq!(gear.limited_label.tooltip_name_color, 5);
        assert_eq!(gear.limited_label.icon_label_num, 9);
        assert_eq!(gear.limited_label.grade_tooltip.as_deref(), Some("Y"));
        assert_eq!(gear.specific_target_desc.as_deref(), Some("히어로"));
        assert!(gear.addition_hide_desc);
        assert_eq!(gear.additions.len(), 1);
        assert_eq!(gear.additions[0].addition_type.unwrap().name(), "boss");
    }

    #[test]
    fn face_icon_is_replaced_from_install_image() {
        let install = parent(
            "0380.img",
            vec![parent(
                "03801284",
                vec![parent(
                    "info",
                    vec![
                        leaf(
                            "icon",
                            ImageValue::Png(wz_core::image::PngRef {
                                width: 7,
                                height: 8,
                                format: 1,
                                scale: 0,
                                pages: 0,
                                unknown1: 0,
                                data_len: 1,
                                offset: 0,
                                sub_property: Some(Arc::new(parent(
                                    "",
                                    vec![leaf("origin", ImageValue::Vector(Vec2 { x: 1, y: 2 }))],
                                ))),
                            }),
                        ),
                        png("iconRaw", 7, 8),
                    ],
                )],
            )],
        );
        let root = parent(
            "00020000.img",
            vec![parent(
                "info",
                vec![png("icon", 1, 1), png("iconRaw", 1, 1)],
            )],
        );
        let deps = GearDeps {
            install_380: Some(install),
            ..Default::default()
        };
        let gear = Gear::create_from_node(&root, &[], &root, &deps).expect("장비여야 한다");
        assert_eq!(
            gear.icon.png.as_ref().map(|p| (p.width, p.height)),
            Some((7, 8))
        );
        assert_eq!(gear.icon.origin, (1, 2));
    }

    #[test]
    fn helper_predicates_match_enum_ranges() {
        assert!(is_face(2) && is_face(5) && is_face(8));
        assert!(!is_face(1790), "face_n 은 정규식에 걸리지 않는다");
        assert!(is_hair(3) && is_hair(7) && !is_hair(1791));
        assert!(is_taming_mob(190) && is_taming_mob(199) && !is_taming_mob(200));
        assert!(is_emblem(119) && is_emblem(119020));
        assert!(special_can_potential(135210));
        assert!(is_epic_prop_type(GearPropType::named("incPAD")));
        assert_eq!(get_prop_type_weight(GearPropType::named("incMHP")), 100);
        assert_eq!(get_prop_type_weight(GearPropType(204)), i32::MAX);
        assert!(!is_v5_support_prop_type(GearPropType::named("incMDD")));
        assert!(is_v5_support_prop_type(GearPropType::named("incPAD")));
    }

    #[test]
    fn diff_rounds_like_math_round() {
        let mut props = BTreeMap::new();
        props.insert(GearPropType(3), 5);
        let mut standard = BTreeMap::new();
        standard.insert(GearPropType(3), 2);
        assert_eq!(gear_diff(&props, &standard), 3);
        // incMHP 50 → 가중치 100, round(0.5) 은 짝수 0.
        let mut props = BTreeMap::new();
        props.insert(GearPropType::named("incMHP"), 50);
        let standard = BTreeMap::new();
        assert_eq!(gear_diff(&props, &standard), 0);
    }

    #[test]
    fn upgrade_accumulates_low_props_and_subtracts_tuc() {
        let info = parent(
            "info",
            vec![
                int("incSTR", 3),
                int("IncDEX", 2),            // 대소문자 무시
                int("tuc", 99),              // 200 이라 대상 아님
                int("reqLevel", 120),        // 100 이상
                parent("5", vec![]),         // 숫자 이름은 건너뛴다
                parent("butterfly", vec![]), // enum 이름 아님
                leaf("incINT", ImageValue::Str("4".into())),
            ],
        );
        let mut gear = Gear::default();
        gear.props.insert(GearPropType(200), 5);
        gear.props.insert(GearPropType(3), 1);
        gear.upgrade(&info, 2);
        assert_eq!(gear.scroll_up, 2);
        // 기존 값에 누적된다: 1 + 3*2.
        assert_eq!(gear.props.get(&GearPropType(3)), Some(&7));
        assert_eq!(gear.props.get(&GearPropType(5)), Some(&4));
        // 문자열 값도 `Convert.ToInt32` 처럼 변환한다.
        assert_eq!(gear.props.get(&GearPropType(7)), Some(&8));
        assert_eq!(gear.props.get(&GearPropType(200)), Some(&3));
        assert_eq!(gear.props.get(&GearPropType(1000)), None);
    }

    #[test]
    fn combine_properties_folds_pairs_in_key_order() {
        let mut props = BTreeMap::new();
        props.insert(GearPropType::named("incAllStat"), 2); // incAllStat
        props.insert(GearPropType::named("incMHP"), 50); // incMHP = 2*25
                                                         // incMMP 가 없으므로 incAllStat_incMHP25. 이어서 incMHP 는 11 이
                                                         // 이미 있으므로 출력되지 않는다.
        assert_eq!(
            combine_properties(&props),
            vec![(GearPropType::named("incAllStat_incMHP25"), 2)]
        );

        let mut props = BTreeMap::new();
        props.insert(GearPropType(3), 5);
        props.insert(GearPropType::named("incACC"), 7);
        props.insert(GearPropType::named("incEVA"), 7);
        assert_eq!(
            combine_properties(&props),
            vec![
                (GearPropType(3), 5),
                (GearPropType::named("incACC_incEVA"), 7),
            ]
        );
    }

    #[test]
    fn combine_properties_object_handles_types_and_errors() {
        // float 끼리는 `object.Equals` 가 참이라 합쳐진다.
        let combined = combine_properties_object(&[
            (GearPropType::named("incMHPr"), PropValue::Float(1.5)),
            (GearPropType::named("incMMPr"), PropValue::Float(1.5)),
        ])
        .expect("합쳐져야 한다");
        assert_eq!(
            combined,
            vec![(
                GearPropType::named("incMHPr_incMMPr"),
                PropValue::Float(1.5)
            )]
        );

        // incMHP 가 없으면 incAllStat 값을 int 로 언박싱하지 않는다.
        let combined = combine_properties_object(&[(
            GearPropType::named("incAllStat"),
            PropValue::Float(2.0),
        )])
        .expect("언박싱하지 않는다");
        assert_eq!(
            combined,
            vec![(GearPropType::named("incAllStat"), PropValue::Float(2.0))]
        );

        // incMHP 가 있으면 `(int)prop.Value` 가 실패한다.
        let error = combine_properties_object(&[
            (GearPropType::named("incAllStat"), PropValue::Float(2.0)),
            (GearPropType::named("incMHP"), PropValue::Int(50)),
        ])
        .expect_err("int 가 아니면 실패");
        assert_eq!(
            error,
            CombinePropertiesError::NotInt(GearPropType::named("incAllStat"))
        );

        let error = combine_properties_object(&[
            (GearPropType(3), PropValue::Int(1)),
            (GearPropType(3), PropValue::Int(2)),
        ])
        .expect_err("중복 키");
        assert_eq!(error, CombinePropertiesError::DuplicateKey(GearPropType(3)));
    }

    #[test]
    fn clone_copies_props_and_keeps_values() {
        let mut gear = Gear::default();
        gear.props.insert(GearPropType(3), 5);
        gear.scroll_up = 2;
        let mut clone = gear.clone();
        assert_eq!(clone, gear);
        clone.props.insert(GearPropType(3), 9);
        clone.scroll_up = 3;
        // Props 는 원본처럼 독립이다.
        assert_eq!(gear.props.get(&GearPropType(3)), Some(&5));
        assert_eq!(gear.scroll_up, 2);
    }
}
