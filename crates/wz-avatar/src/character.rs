//! `Character` — CharaSim 캐릭터 스탯 집계 (`WzComparerR2/CharaSim/Character.cs` 포트).
//!
//! GDI 에 의존하는 아이콘/툴팁 부분은 옮기지 않았다. `ItemSlots` 는 장비
//! 객체만 담고, 아이콘은 [`crate::gear::Gear`] 의 `BitmapOriginRef`(PNG 존재/
//! 크기/origin)로만 남는다.
//!
//! # 원본과 다르게 처리한 지점
//!
//! - **`Character.Version` 정적 필드** — 원본은 프로세스 전역 `static` 이다.
//!   여기서는 [`Character::version`] 인스턴스 필드로 둔다 (테스트 병렬성).
//!   계산 결과는 같다.
//! - **`CharaSimLoader.LoadedSetItems`** — 원본은 전역 딕셔너리다. 여기서는
//!   [`Character::update_props`] 가 `&mut [SetItem]` 을 받아 같은 갱신
//!   (`current_count`/`Enabled`)을 수행한다.
//! - **세트 효과의 비정수 값** — 원본 `UpdateProps` 는 `Convert.ToInt32` 로
//!   `OptionToMob`/`activeSkill`/`bonusByTime` 리스트를 변환하다 예외를
//!   던진다. 이식본은 해당 항목을 건너뛴다 (`docs/known-bugs.md`).
//! - **두손 무기 착용** — 원본 `CharaEquip.getPreRemoveGears` 의 음수 슬롯
//!   접근 예외를 피한다 (`chara_equip` 문서 참고).
//! - **`ChangeGear` 의 참조 동일성** — C# 은 인벤토리에서 `Array.IndexOf`
//!   (참조 비교)로 장비를 찾는다. 이식본은 인벤토리 인덱스를 받는다.
//! - **실패 시 장비 유실** — 원본은 `ChangeGear` 실패 경로에서 새 장비를
//!   인벤토리로 되돌리지 않는다 (equip 슬롯에 `itemList` 상태로 남거나
//!   덮여 사라진다). 이식본도 같은 관측 상태를 만든다.

use std::collections::VecDeque;

use wz_db::chara_prop::CharaProp;
use wz_db::gear_prop::GearPropType;

use crate::addition::{Addition, AdditionType};
use crate::chara_equip::{CharaEquip, SLOT_COUNT};
use crate::character_status::CharacterStatus;
use crate::gear::{Gear, GearState};
use crate::set_item::{SetItem, SetProp};

/// 캐릭터 인벤토리 탭 수 (`new ItemBase[5][]`).
pub const TAB_COUNT: usize = 5;
/// 탭 하나의 칸 수 (`new ItemBase[96]`).
pub const TAB_SIZE: usize = 96;

/// `FormulaVersion`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FormulaVersion {
    #[default]
    Bigbang = 0,
    Chaos = 1,
}

impl FormulaVersion {
    pub fn code(self) -> i32 {
        self as i32
    }

    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Bigbang),
            1 => Some(Self::Chaos),
            _ => None,
        }
    }
}

/// `Character.ChangeGear` 이 던지는 예외에 대응하는 오류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeGearError {
    /// `未知错误：装备不在背包。`
    NotInInventory,
    /// `该道具只能同时装备一个。`
    OnlyEquip,
    /// `只有机械师才能装备。`
    MechanicOnly,
    /// `只有龙神才能装备。`
    DragonOnly,
    /// `只有暗影双刀才能装备。`
    KataraOnly,
    /// `该职业无法装备盾牌。`
    ShieldNotAllowed,
    /// `只有双弩精灵职业才能装备。`
    MagicArrowOnly,
    /// `只有恶魔猎手职业才能装备。`
    DemonShieldOnly,
    /// `能力值不足，无法装备道具。`
    ReqNotMet,
    /// `未知错误：添加装备失败。`
    AddGearFailed,
    /// `背包已满。`
    InventoryFull,
}

impl std::fmt::Display for ChangeGearError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ChangeGearError {}

impl ChangeGearError {
    /// 원본 `InvalidOperationException.Message`.
    pub fn message(self) -> &'static str {
        match self {
            Self::NotInInventory => "未知错误：装备不在背包。",
            Self::OnlyEquip => "该道具只能同时装备一个。",
            Self::MechanicOnly => "只有机械师才能装备。",
            Self::DragonOnly => "只有龙神才能装备。",
            Self::KataraOnly => "只有暗影双刀才能装备。",
            Self::ShieldNotAllowed => "该职业无法装备盾牌。",
            Self::MagicArrowOnly => "只有双弩精灵职业才能装备。",
            Self::DemonShieldOnly => "只有恶魔猎手职业才能装备。",
            Self::ReqNotMet => "能力值不足，无法装备道具。",
            Self::AddGearFailed => "未知错误：添加装备失败。",
            Self::InventoryFull => "背包已满。",
        }
    }
}

// `GearPropType` 숫자 값 (원본 enum).
const INC_STR: i32 = GearPropType::named("incSTR").0;
const INC_STR_R: i32 = GearPropType::named("incSTRr").0;
const INC_DEX: i32 = GearPropType::named("incDEX").0;
const INC_DEX_R: i32 = GearPropType::named("incDEXr").0;
const INC_INT: i32 = GearPropType::named("incINT").0;
const INC_INT_R: i32 = GearPropType::named("incINTr").0;
const INC_LUK: i32 = GearPropType::named("incLUK").0;
const INC_LUK_R: i32 = GearPropType::named("incLUKr").0;
const INC_ALL_STAT: i32 = GearPropType::named("incAllStat").0;
const INC_MHP: i32 = GearPropType::named("incMHP").0;
const INC_MHP_R: i32 = GearPropType::named("incMHPr").0;
const INC_MMP: i32 = GearPropType::named("incMMP").0;
const INC_MMP_R: i32 = GearPropType::named("incMMPr").0;
const INC_PAD: i32 = GearPropType::named("incPAD").0;
const INC_MAD: i32 = GearPropType::named("incMAD").0;
const INC_PDD: i32 = GearPropType::named("incPDD").0;
const INC_MDD: i32 = GearPropType::named("incMDD").0;
const INC_ACC: i32 = GearPropType::named("incACC").0;
const INC_EVA: i32 = GearPropType::named("incEVA").0;
const INC_SPEED: i32 = GearPropType::named("incSpeed").0;
const INC_JUMP: i32 = GearPropType::named("incJump").0;
const INC_PAD_R: i32 = GearPropType::named("incPADr").0;
const INC_MAD_R: i32 = GearPropType::named("incMADr").0;
const INC_PDD_R: i32 = GearPropType::named("incPDDr").0;
const INC_MDD_R: i32 = GearPropType::named("incMDDr").0;
const INC_ACC_R: i32 = GearPropType::named("incACCr").0;
const INC_EVA_R: i32 = GearPropType::named("incEVAr").0;
const INC_CR: i32 = GearPropType::named("incCr").0;
const INC_CRITICAL_DAMAGE: i32 = GearPropType::named("incCriticaldamage").0;
const SET_ITEM_ID: i32 = GearPropType::named("setItemID").0;
const ONLY_EQUIP: i32 = GearPropType::named("onlyEquip").0;
const REQ_STR: i32 = GearPropType::named("reqSTR").0;
const REQ_DEX: i32 = GearPropType::named("reqDEX").0;
const REQ_INT: i32 = GearPropType::named("reqINT").0;
const REQ_LUK: i32 = GearPropType::named("reqLUK").0;
const REQ_LEVEL: i32 = GearPropType::named("reqLevel").0;
const REQ_JOB: i32 = GearPropType::named("reqJob").0;
const REQ_POP: i32 = GearPropType::named("reqPOP").0;
const REQ_CRAFT: i32 = GearPropType::named("reqCraft").0;

/// `Character`.
#[derive(Debug, Clone, PartialEq)]
pub struct Character {
    /// 원본 `Character.Version`(static) 대응.
    pub version: FormulaVersion,
    pub name: Option<String>,
    pub guild: Option<String>,
    pub status: CharacterStatus,
    /// `ItemBase[5][96]`. 0번 탭만 `ChangeGear` 가 쓴다.
    pub item_slots: Vec<Vec<Option<Gear>>>,
    pub equip: CharaEquip,
    /// 각 장비 슬롯에 든 장비가 인벤토리에서 온 칸. C# 은 같은 객체를
    /// 인벤토리에 남겨 두므로, 상태 변경이 그 칸에도 보인다. 그 공유를
    /// 근사하기 위한 추적이다.
    pub gear_origins: Vec<Option<usize>>,
    pub cash_gear_origins: Vec<Option<usize>>,
}

impl Default for Character {
    fn default() -> Self {
        Self::new()
    }
}

impl Character {
    /// `Character()` — 기본 스탯/인벤토리/장비 슬롯.
    pub fn new() -> Self {
        let mut status = CharacterStatus::default();
        status.job = 0;
        status.level = 1;
        status.max_hp.base_val = 50;
        status.set_hp(50);
        status.max_mp.base_val = 10;
        status.set_mp(10);
        status.strength.base_val = 12;
        status.dexterity.base_val = 5;
        status.intelligence.base_val = 4;
        status.luck.base_val = 4;
        status.critical_rate.base_val = 5;
        status.move_speed.base_val = 100;
        status.jump.base_val = 100;
        status.critical_damage.base_val = 0;
        Self {
            version: FormulaVersion::Bigbang,
            name: None,
            guild: None,
            status,
            item_slots: vec![vec![None; TAB_SIZE]; TAB_COUNT],
            equip: CharaEquip::new(),
            gear_origins: vec![None; SLOT_COUNT],
            cash_gear_origins: vec![None; SLOT_COUNT],
        }
    }

    /// `Character.UpdateProps` — 장비/세트 효과를 합산한다.
    pub fn update_props(&mut self, set_items: &mut [SetItem]) {
        self.status.strength.reset_add();
        self.status.dexterity.reset_add();
        self.status.intelligence.reset_add();
        self.status.luck.reset_add();
        self.status.max_hp.reset_add();
        self.status.max_mp.reset_add();

        self.status.pa_damage.reset_all();
        self.status.ma_damage.reset_all();
        self.status.pd_damage.reset_all();
        self.status.md_damage.reset_all();
        self.status.p_accurate.reset_all();
        self.status.m_accurate.reset_all();
        self.status.p_evasion.reset_all();
        self.status.m_evasion.reset_all();

        self.status.move_speed.reset_add();
        self.status.jump.reset_add();
        self.status.critical_rate.reset_add();
        self.status.critical_damage.reset_add();
        self.status.damage_rate.reset_all();

        for gear in self.equip.gears_equipped() {
            if gear.state == GearState::Enable {
                for (prop, value) in &gear.props {
                    add_prop(&mut self.status, prop.value(), *value);
                }
                for potential in gear.options.iter().flatten() {
                    for (prop, value) in &potential.props {
                        add_prop(&mut self.status, prop.value(), *value);
                    }
                }
                for addition in &gear.additions {
                    for (prop, value) in get_addition_props(addition, &self.status) {
                        add_prop(&mut self.status, prop.value(), value);
                    }
                }
            }
        }

        self.check_set_item_enabled(set_items);
        for set_item in set_items.iter() {
            for effect in set_item.effects.values() {
                if !effect.enabled {
                    continue;
                }
                for (key, prop) in &effect.props {
                    match prop {
                        SetProp::Option(potentials) => {
                            for potential in potentials {
                                for (prop_type, value) in &potential.props {
                                    add_prop(&mut self.status, prop_type.value(), *value);
                                }
                            }
                        }
                        SetProp::Int(value) => {
                            if let Some(prop_type) = GearPropType::parse_exact(key) {
                                add_prop(&mut self.status, prop_type.value(), *value as i32);
                            }
                        }
                        // 원본은 `Convert.ToInt32(List)` 에서 예외. 이식본은 건너뛴다.
                        SetProp::OptionToMob(_)
                        | SetProp::ActiveSkill(_)
                        | SetProp::BonusByTime(_) => {}
                    }
                }
            }
        }

        let sum = [
            self.status.strength.get_sum(),
            self.status.dexterity.get_sum(),
            self.status.intelligence.get_sum(),
            self.status.luck.get_sum(),
        ];
        match self.version {
            FormulaVersion::Bigbang => {
                self.status.pd_damage.base_val = floor_to_i32(
                    sum[0] as f64 * 1.2
                        + sum[1] as f64 * 0.5
                        + sum[2] as f64 * 0.4
                        + sum[3] as f64 * 0.5,
                );
                self.status.md_damage.base_val = floor_to_i32(
                    sum[0] as f64 * 0.4
                        + sum[1] as f64 * 0.5
                        + sum[2] as f64 * 1.2
                        + sum[3] as f64 * 0.5,
                );
                self.status.p_accurate.base_val =
                    floor_to_i32(sum[1] as f64 * 1.2 + sum[3] as f64 * 1.0);
                self.status.m_accurate.base_val =
                    floor_to_i32(sum[2] as f64 * 1.2 + sum[3] as f64 * 1.0);
                self.status.p_evasion.base_val = sum[1] + sum[3] * 2;
                self.status.m_evasion.base_val = sum[2] + sum[3] * 2;
            }
            FormulaVersion::Chaos => {
                self.status.pd_damage.base_val = floor_to_i32(
                    sum[0] as f64 * 1.5
                        + sum[1] as f64 * 0.4
                        + sum[2] as f64 * 0.0
                        + sum[3] as f64 * 0.4,
                );
                self.status.md_damage.base_val = floor_to_i32(
                    sum[0] as f64 * 0.0
                        + sum[1] as f64 * 0.4
                        + sum[2] as f64 * 1.5
                        + sum[3] as f64 * 0.4,
                );
                self.status.p_accurate.base_val = floor_to_i32(
                    sum[0] as f64 * 0.4
                        + sum[1] as f64 * 1.6
                        + sum[2] as f64 * 0.0
                        + sum[3] as f64 * 0.8,
                );
                self.status.m_accurate.base_val = floor_to_i32(
                    sum[0] as f64 * 0.0
                        + sum[1] as f64 * 0.4
                        + sum[2] as f64 * 1.6
                        + sum[3] as f64 * 0.8,
                );
                self.status.p_evasion.base_val = floor_to_i32(
                    sum[0] as f64 * 0.2
                        + sum[1] as f64 * 0.6
                        + sum[2] as f64 * 0.0
                        + sum[3] as f64 * 1.4,
                );
                self.status.m_evasion.base_val = floor_to_i32(
                    sum[0] as f64 * 0.0
                        + sum[1] as f64 * 0.2
                        + sum[2] as f64 * 0.6
                        + sum[3] as f64 * 1.4,
                );
            }
        }
    }

    /// `Character.checkSetItemEnabled`.
    pub fn check_set_item_enabled(&mut self, set_items: &mut [SetItem]) {
        for set_item in set_items.iter_mut() {
            for (_, part) in set_item.item_ids.parts.iter_mut() {
                for value in part.item_ids.values_mut() {
                    *value = false;
                }
            }
            set_item.current_count = 0;
        }
        for gear in self.equip.gears_equipped() {
            if gear.state != GearState::Enable {
                continue;
            }
            let Some(set_item_id) = gear.props.get(&GearPropType(SET_ITEM_ID)).copied() else {
                continue;
            };
            if let Some(set_item) = set_items
                .iter_mut()
                .find(|set| set.set_item_id == set_item_id)
            {
                for (_, part) in set_item.item_ids.parts.iter_mut() {
                    if part.item_ids.contains_key(&gear.item_id) {
                        part.item_ids.insert(gear.item_id, true);
                    }
                }
                set_item.current_count += 1;
            }
        }
        for set_item in set_items.iter_mut() {
            for (count, effect) in set_item.effects.iter_mut() {
                effect.enabled = set_item.current_count >= *count;
            }
        }
    }

    /// `Character.ChangeGear(Gear)` — 인벤토리 0번 탭의 `item_slot_index`.
    pub fn change_gear(
        &mut self,
        item_slot_index: usize,
        set_items: &mut [SetItem],
    ) -> Result<(), ChangeGearError> {
        let state = self
            .item_slots
            .first()
            .and_then(|tab| tab.get(item_slot_index))
            .and_then(|slot| slot.as_ref())
            .map(|gear| gear.state);
        if state != Some(GearState::ItemList) {
            return Err(ChangeGearError::NotInInventory);
        }
        let new_gear = self.item_slots[0][item_slot_index]
            .as_ref()
            .expect("방금 확인한 장비")
            .clone();

        if new_gear
            .props
            .get(&GearPropType(ONLY_EQUIP))
            .is_some_and(|value| *value > 0)
            && self
                .equip
                .gears_equipped()
                .any(|gear| gear.item_id == new_gear.item_id)
        {
            return Err(ChangeGearError::OnlyEquip);
        }

        self.check_gear_req(&new_gear)?;

        let index = self
            .equip
            .get_empty_slot_index(new_gear.gear_type, new_gear.cash());
        let gear_type = new_gear.gear_type;
        let cash = new_gear.cash();
        let slot_idx = CharaEquip::get_gear_slot(gear_type, index);
        if slot_idx < 0 {
            return Err(ChangeGearError::AddGearFailed);
        }
        let old_origins = self.origins(cash).clone();
        let old_origin = old_origins.get(slot_idx as usize).copied().flatten();
        let outcome = match self.equip.add_gear_at(new_gear, index) {
            Some(outcome) => outcome,
            None => {
                // 원본은 AddGear 실패 전에 이미 인벤토리에서 장비를 지우지
                // 않으므로 되돌린다.
                return Err(ChangeGearError::AddGearFailed);
            }
        };

        let _ = self.check_gear_enabled(set_items);

        let new_gear_state = self
            .equip_list(cash)
            .get(slot_idx as usize)
            .and_then(|slot| slot.as_ref())
            .map(|gear| gear.state);

        if new_gear_state == Some(GearState::Enable) {
            let mut queue: VecDeque<usize> = VecDeque::new();
            queue.push_back(item_slot_index);
            if outcome.removed.len() > 1 {
                for (i, slot) in self.item_slots[0].iter().enumerate() {
                    if i != item_slot_index && slot.is_none() {
                        queue.push_back(i);
                    }
                }
            }
            if queue.len() >= outcome.removed.len() {
                let had_removed = !outcome.removed.is_empty();
                // C# 은 같은 객체의 상태를 바꾸므로, 인벤토리에 남아 있던
                // 원본 칸도 함께 `itemList` 가 된다.
                for removed in &outcome.removed {
                    let origin = match removed.conflict_slot {
                        Some(conflict_slot) => {
                            self.origins(cash).get(conflict_slot).copied().flatten()
                        }
                        None => old_origin,
                    };
                    if let Some(origin) = origin {
                        if let Some(Some(stale)) =
                            self.item_slots[0].get_mut(origin).map(|slot| slot.as_mut())
                        {
                            if stale.item_id == removed.gear.item_id {
                                stale.state = GearState::ItemList;
                            }
                        }
                    }
                }
                // 원본은 충돌 장비를 equip 슬롯에서 지우지 않고 같은 객체를
                // 인벤토리에 넣는다. `State = itemList` 가 양쪽에 반영된다.
                for removed in &outcome.removed {
                    if let Some(conflict_slot) = removed.conflict_slot {
                        if let Some(Some(gear)) = self.equip_list_mut(cash).get_mut(conflict_slot) {
                            gear.state = GearState::ItemList;
                        }
                    }
                }
                for mut removed in outcome.removed {
                    removed.gear.state = GearState::ItemList;
                    let target = queue.pop_front().expect("용량 확인됨");
                    if let Some(conflict_slot) = removed.conflict_slot {
                        // 충돌 장비의 공유 객체가 인벤토리 `target` 으로도
                        // 옮겨졌다. 이후 상태 변경은 그 칸에 반영된다.
                        self.origins_mut(cash)[conflict_slot] = Some(target);
                    }
                    self.item_slots[0][target] = Some(removed.gear);
                }
                if had_removed {
                    self.origins_mut(cash)[slot_idx as usize] = None;
                } else {
                    self.origins_mut(cash)[slot_idx as usize] = Some(item_slot_index);
                    // 인벤토리의 같은 객체도 enable 상태가 된다.
                    if let Some(Some(gear)) = self.item_slots[0]
                        .get_mut(item_slot_index)
                        .map(|slot| slot.as_mut())
                    {
                        gear.state = new_gear_state.unwrap_or(GearState::Enable);
                    }
                }
                return Ok(());
            }
            // 인벤토리 부족 → 아래 복원 경로.
            self.fail_change(outcome.removed, index, slot_idx, cash);
            self.origins_mut(cash).clone_from(&old_origins);
            self.mark_inventory_item_list(item_slot_index);
            return Err(ChangeGearError::InventoryFull);
        }

        self.fail_change(outcome.removed, index, slot_idx, cash);
        self.origins_mut(cash).clone_from(&old_origins);
        self.mark_inventory_item_list(item_slot_index);
        Err(ChangeGearError::ReqNotMet)
    }

    /// C# 은 인벤토리 배열에서 장비를 지우지 않으므로 같은 객체의 상태가
    /// 그대로 보인다. 실패 경로에서는 `itemList` 가 된다.
    fn mark_inventory_item_list(&mut self, item_slot_index: usize) {
        if let Some(Some(gear)) = self.item_slots[0]
            .get_mut(item_slot_index)
            .map(|slot| slot.as_mut())
        {
            gear.state = GearState::ItemList;
        }
    }

    /// `ChangeGear` 실패 복원 — 제거 장비를 원래 슬롯으로 돌려보낸다.
    ///
    /// 제거 목록이 비어 있으면 새 장비만 슬롯에 남아 있으므로 원본처럼
    /// `itemList` 상태로 만든다.
    fn fail_change(
        &mut self,
        removed: Vec<crate::chara_equip::RemovedGear>,
        index: i32,
        slot_idx: i32,
        cash: bool,
    ) {
        if removed.is_empty() {
            if slot_idx >= 0 {
                if let Some(Some(gear)) = self.equip_list_mut(cash).get_mut(slot_idx as usize) {
                    gear.state = GearState::ItemList;
                }
            }
            return;
        }
        for removed in removed {
            let _ = self.equip.add_gear_at(removed.gear, index);
        }
    }

    fn equip_list(&self, cash: bool) -> &Vec<Option<Gear>> {
        if cash {
            &self.equip.cash_gear_slots
        } else {
            &self.equip.gear_slots
        }
    }

    fn equip_list_mut(&mut self, cash: bool) -> &mut Vec<Option<Gear>> {
        if cash {
            &mut self.equip.cash_gear_slots
        } else {
            &mut self.equip.gear_slots
        }
    }

    pub fn origins(&self, cash: bool) -> &Vec<Option<usize>> {
        if cash {
            &self.cash_gear_origins
        } else {
            &self.gear_origins
        }
    }

    pub fn origins_mut(&mut self, cash: bool) -> &mut Vec<Option<usize>> {
        if cash {
            &mut self.cash_gear_origins
        } else {
            &mut self.gear_origins
        }
    }

    /// 장비 슬롯을 비우고 인벤토리 추적도 지운다 (`GearSlots[i] = null`).
    pub fn remove_equip_slot(&mut self, slot: usize, cash: bool) -> Option<Gear> {
        self.origins_mut(cash)[slot] = None;
        self.equip.remove_slot(slot, cash)
    }

    /// `Character.checkGearReq` — 착용 제한 검사.
    pub fn check_gear_req(&self, gear: &Gear) -> Result<(), ChangeGearError> {
        if is_mechanic_gear(gear.gear_type) && self.status.job / 100 != 35 {
            return Err(ChangeGearError::MechanicOnly);
        }
        if is_dragon_gear(gear.gear_type) && self.status.job / 100 != 22 {
            return Err(ChangeGearError::DragonOnly);
        }
        if gear.gear_type == 134 && self.status.job / 10 != 43 {
            return Err(ChangeGearError::KataraOnly);
        }
        if gear.gear_type == 109
            && (self.status.job / 10 == 43
                || self.status.job / 100 == 23
                || self.status.job / 100 == 31)
        {
            return Err(ChangeGearError::ShieldNotAllowed);
        }
        if gear.gear_type == 135200 && self.status.job / 100 != 23 {
            return Err(ChangeGearError::MagicArrowOnly);
        }
        if gear.gear_type == 1099 && self.status.job / 100 != 31 {
            return Err(ChangeGearError::DemonShieldOnly);
        }
        if !self.check_gear_prop_req(gear) {
            return Err(ChangeGearError::ReqNotMet);
        }
        Ok(())
    }

    /// `Character.checkGearPropReq` — 요구 스탯/레벨/인기도/직업.
    pub fn check_gear_prop_req(&self, gear: &Gear) -> bool {
        self.check_prop(
            &gear.props,
            REQ_STR,
            self.status.strength.get_gear_req_sum(),
        ) && self.check_prop(
            &gear.props,
            REQ_DEX,
            self.status.dexterity.get_gear_req_sum(),
        ) && self.check_prop(
            &gear.props,
            REQ_INT,
            self.status.intelligence.get_gear_req_sum(),
        ) && self.check_prop(&gear.props, REQ_LUK, self.status.luck.get_gear_req_sum())
            && self.check_prop(&gear.props, REQ_LEVEL, self.status.level)
            && self.check_prop(&gear.props, REQ_POP, self.status.pop())
            && check_gear_job_req(&gear.props, self.status.job)
    }

    fn check_prop(
        &self,
        props: &std::collections::BTreeMap<GearPropType, i32>,
        prop: i32,
        value: i32,
    ) -> bool {
        match props.get(&GearPropType(prop)) {
            Some(required) => value >= *required,
            None => true,
        }
    }

    /// `Character.CheckJobReq` — 직업 ID 가 표준 직업에 속하는지.
    pub fn check_job_req(job_id: i32, base_job: i32) -> bool {
        match job_id / 100 {
            27 => base_job == 2,
            36 => base_job == 4 || base_job == 5,
            _ => job_id / 100 % 10 == base_job,
        }
    }

    /// `Character.CheckGearEnabled` — 요구치를 만족하지 못하는 장비를 비활성화.
    pub fn check_gear_enabled(&mut self, set_items: &mut [SetItem]) -> bool {
        let old_states: Vec<GearState> =
            self.equip.gears_equipped().map(|gear| gear.state).collect();
        for gear in self.equip.gears_equipped_mut() {
            gear.state = GearState::Enable;
        }

        loop {
            let mut reset = false;
            'outer: for cash in [false, true] {
                for i in 0..SLOT_COUNT {
                    let enable = self
                        .equip_slot(i, cash)
                        .map(|gear| gear.state == GearState::Enable)
                        .unwrap_or(false);
                    if !enable {
                        continue;
                    }
                    if let Some(gear) = self.equip_slot_mut(i, cash) {
                        gear.state = GearState::Disable;
                    }
                    self.update_props(set_items);
                    let fail = self
                        .equip_slot(i, cash)
                        .map(|gear| !self.check_gear_prop_req(gear))
                        .unwrap_or(false);
                    if fail {
                        reset = true;
                        break 'outer;
                    }
                    if let Some(gear) = self.equip_slot_mut(i, cash) {
                        gear.state = GearState::Enable;
                    }
                }
            }
            if !reset {
                break;
            }
        }

        // C# 은 같은 객체를 인벤토리에 남기므로 장비 슬롯 상태 변경이
        // 인벤토리의 원본 칸에도 반영된다.
        self.sync_inventory_states(false);
        self.sync_inventory_states(true);

        let new_states: Vec<GearState> =
            self.equip.gears_equipped().map(|gear| gear.state).collect();
        new_states != old_states
    }

    fn sync_inventory_states(&mut self, cash: bool) {
        let origins = self.origins(cash).clone();
        let list = if cash {
            &self.equip.cash_gear_slots
        } else {
            &self.equip.gear_slots
        };
        for (slot, gear) in list.iter().enumerate() {
            let Some(gear) = gear else { continue };
            let Some(origin) = origins.get(slot).copied().flatten() else {
                continue;
            };
            if let Some(Some(inventory)) =
                self.item_slots[0].get_mut(origin).map(|slot| slot.as_mut())
            {
                if inventory.item_id == gear.item_id {
                    inventory.state = gear.state;
                }
            }
        }
    }

    fn equip_slot(&self, slot: usize, cash: bool) -> Option<&Gear> {
        let list = if cash {
            &self.equip.cash_gear_slots
        } else {
            &self.equip.gear_slots
        };
        list.get(slot).and_then(|gear| gear.as_ref())
    }

    fn equip_slot_mut(&mut self, slot: usize, cash: bool) -> Option<&mut Gear> {
        let list = if cash {
            &mut self.equip.cash_gear_slots
        } else {
            &mut self.equip.gear_slots
        };
        list.get_mut(slot).and_then(|gear| gear.as_mut())
    }

    /// `Character.CalcAttack(out max, out min)` — 원본은 `GearType.totem` 을
    /// 무기 종류로 넘겨 항상 `0` 을 돌려준다. 그 동작을 그대로 옮겼다.
    pub fn calc_attack(&self) -> (f64, f64) {
        let max = Self::calc_attack_with(
            self.status.strength.get_sum(),
            self.status.dexterity.get_sum(),
            self.status.intelligence.get_sum(),
            self.status.luck.get_sum(),
            self.status.pa_damage.get_sum(),
            self.status.ma_damage.get_sum(),
            120, // GearType.totem
            self.version,
        );
        let min = max * self.status.mastery.get_sum() as f64 / 100.0;
        (max, min)
    }

    /// `Character.CalcAttack(int str, int dex, int inte, int luk, int pad, int mad,
    /// GearType WeaponType, FormulaVersion version)`.
    #[allow(clippy::too_many_arguments)]
    pub fn calc_attack_with(
        str: i32,
        dex: i32,
        inte: i32,
        luk: i32,
        pad: i32,
        mad: i32,
        weapon_type: i32,
        version: FormulaVersion,
    ) -> f64 {
        let str_dex = || str.wrapping_mul(4).wrapping_add(dex) as f64;
        let dex_str = || dex.wrapping_mul(4).wrapping_add(str) as f64;
        let dex_luk = || dex.wrapping_add(luk.wrapping_mul(4)) as f64;
        let str_dex_luk = || str.wrapping_add(dex).wrapping_add(luk.wrapping_mul(4)) as f64;
        let inte_luk = || inte.wrapping_mul(4).wrapping_add(luk) as f64;
        let pad = pad as f64;
        let mad = mad as f64;
        match weapon_type {
            130..=132 => str_dex() * 1.2 * pad * 0.01,
            133 => str_dex_luk() * 1.3 * pad * 0.01,
            136 => dex_luk() * 1.3 * pad * 0.01,
            137 | 138 => inte_luk() * 1.0 * mad * 0.01,
            139 => str_dex() * 1.43 * 1.0 * 0.01,
            140..=142 => match version {
                FormulaVersion::Bigbang => str_dex() * 1.32 * pad * 0.01,
                FormulaVersion::Chaos => str_dex() * 1.34 * pad * 0.01,
            },
            143 | 144 => str_dex() * 1.49 * pad * 0.01,
            145 => match version {
                FormulaVersion::Bigbang => dex_str() * 1.2 * pad * 0.01,
                FormulaVersion::Chaos => dex_str() * 1.3 * pad * 0.01,
            },
            146 => dex_str() * 1.35 * pad * 0.01,
            147 => dex_luk() * 1.75 * pad * 0.01,
            148 => str_dex() * 1.7 * pad * 0.01,
            149 => dex_str() * 1.5 * pad * 0.01,
            152 => dex_str() * 1.3 * pad * 0.01,
            153 => str_dex() * 1.5 * pad * 0.01,
            _ => 0.0,
        }
    }

    /// `Character.ExpToNextLevel`.
    pub fn exp_to_next_level(level: i32) -> i64 {
        const EXPTNL: [i64; 11] = [
            15,
            34,
            57,
            92,
            135,
            372,
            560,
            840,
            1242,
            2_207_026_470,
            2_902_427_248_153,
        ];
        let mut level = level;
        if !(1..=300).contains(&level) {
            return -1;
        }
        if level < 10 {
            return EXPTNL[(level - 1) as usize];
        }
        if (10..=14).contains(&level) {
            return Self::exp_to_next_level(9);
        }
        if (15..=29).contains(&level) {
            let mut exp = Self::exp_to_next_level(14);
            while level > 14 {
                exp = (exp as f64 * 1.2) as i64;
                level -= 1;
            }
            return exp;
        }
        if (30..=34).contains(&level) {
            return Self::exp_to_next_level(29);
        }
        if (35..=39).contains(&level) {
            let mut exp = Self::exp_to_next_level(34);
            while level > 34 {
                exp = (exp as f64 * 1.2) as i64;
                level -= 1;
            }
            return exp;
        }
        if (40..=59).contains(&level) {
            let mut exp = Self::exp_to_next_level(39);
            while level > 39 {
                exp = (exp as f64 * 1.08) as i64;
                level -= 1;
            }
            return exp;
        }
        if (60..=64).contains(&level) {
            return Self::exp_to_next_level(59);
        }
        if (65..=74).contains(&level) {
            let mut exp = Self::exp_to_next_level(64);
            while level > 64 {
                exp = (exp as f64 * 1.075) as i64;
                level -= 1;
            }
            return exp;
        }
        if (75..=89).contains(&level) {
            let mut exp = Self::exp_to_next_level(74);
            while level > 74 {
                exp = (exp as f64 * 1.07) as i64;
                level -= 1;
            }
            return exp;
        }
        if (90..=99).contains(&level) {
            let mut exp = Self::exp_to_next_level(89);
            while level > 89 {
                exp = (exp as f64 * 1.065) as i64;
                level -= 1;
            }
            return exp;
        }
        if (100..=104).contains(&level) {
            return Self::exp_to_next_level(99);
        }
        if (105..=139).contains(&level) {
            let mut exp = Self::exp_to_next_level(104);
            while level > 104 {
                exp = (exp as f64 * 1.065) as i64;
                level -= 1;
            }
            return exp;
        }
        if (140..=169).contains(&level) {
            let mut exp = Self::exp_to_next_level(139);
            while level > 139 {
                exp = (exp as f64 * 1.0625) as i64;
                level -= 1;
            }
            return exp;
        }
        if (170..=199).contains(&level) {
            let mut exp = Self::exp_to_next_level(169);
            while level > 169 {
                exp = (exp as f64 * 1.05) as i64;
                level -= 1;
            }
            return exp;
        }
        if level == 200 {
            return EXPTNL[9];
        }
        if (201..=209).contains(&level) {
            let mut exp = Self::exp_to_next_level(200);
            while level > 200 {
                exp = (exp as f64 * 1.12) as i64;
                level -= 1;
            }
            return exp;
        }
        if (210..=214).contains(&level) {
            let mut exp = (Self::exp_to_next_level(209) as f64 * 1.6) as i64;
            while level > 210 {
                exp = (exp as f64 * 1.11) as i64;
                level -= 1;
            }
            return exp;
        }
        if (215..=219).contains(&level) {
            let mut exp = (Self::exp_to_next_level(214) as f64 * 1.3) as i64;
            while level > 215 {
                exp = (exp as f64 * 1.09) as i64;
                level -= 1;
            }
            return exp;
        }
        if (220..=224).contains(&level) {
            let mut exp = (Self::exp_to_next_level(219) as f64 * 1.3) as i64;
            while level > 220 {
                exp = (exp as f64 * 1.07) as i64;
                level -= 1;
            }
            return exp;
        }
        if (225..=229).contains(&level) {
            let mut exp = (Self::exp_to_next_level(224) as f64 * 1.38) as i64;
            while level > 225 {
                exp = (exp as f64 * 1.05) as i64;
                level -= 1;
            }
            return exp;
        }
        if (230..=234).contains(&level) {
            let mut exp = (Self::exp_to_next_level(229) as f64 * 1.6) as i64;
            while level > 230 {
                exp = (exp as f64 * 1.03) as i64;
                level -= 1;
            }
            return exp;
        }
        if (235..=239).contains(&level) {
            let mut exp = (Self::exp_to_next_level(234) as f64 * 1.38) as i64;
            while level > 235 {
                exp = (exp as f64 * 1.03) as i64;
                level -= 1;
            }
            return exp;
        }
        if (240..=244).contains(&level) {
            let mut exp = (Self::exp_to_next_level(239) as f64 * 1.6) as i64;
            while level > 240 {
                exp = (exp as f64 * 1.03) as i64;
                level -= 1;
            }
            return exp;
        }
        if (245..=249).contains(&level) {
            let mut exp = (Self::exp_to_next_level(244) as f64 * 1.38) as i64;
            while level > 245 {
                exp = (exp as f64 * 1.03) as i64;
                level -= 1;
            }
            return exp;
        }
        if (250..=259).contains(&level) {
            let mut exp = (Self::exp_to_next_level(249) as f64 * 1.6 + 0.5) as i64;
            while level > 250 {
                exp = (exp as f64 * 1.03) as i64;
                level -= 1;
            }
            return exp;
        }
        if level == 260 {
            return EXPTNL[10];
        }
        if (261..=269).contains(&level) {
            let mut exp = Self::exp_to_next_level(260);
            while level > 260 {
                exp = (exp as f64 * 1.01) as i64;
                level -= 1;
            }
            return exp;
        }
        if (270..=274).contains(&level) {
            let mut exp = Self::exp_to_next_level(269) * 2;
            while level > 269 {
                exp = (exp as f64 * 1.01) as i64;
                level -= 1;
            }
            return exp;
        }
        if (275..=279).contains(&level) {
            let mut exp = (Self::exp_to_next_level(274) as f64 * 2.02) as i64;
            while level > 275 {
                exp = (exp as f64 * 1.1) as i64;
                level -= 1;
            }
            return exp;
        }
        if (280..=284).contains(&level) {
            let mut exp = (Self::exp_to_next_level(279) as f64 * 2.02) as i64;
            while level > 280 {
                exp = (exp as f64 * 1.1) as i64;
                level -= 1;
            }
            return exp;
        }
        if (285..=289).contains(&level) {
            let mut exp = (Self::exp_to_next_level(284) as f64 * 2.02) as i64;
            while level > 285 {
                exp = (exp as f64 * 1.1) as i64;
                level -= 1;
            }
            return exp;
        }
        if (290..=294).contains(&level) {
            let mut exp = (Self::exp_to_next_level(289) as f64 * 2.02) as i64;
            while level > 290 {
                exp = (exp as f64 * 1.1) as i64;
                level -= 1;
            }
            return exp;
        }
        if (295..=298).contains(&level) {
            let mut exp = (Self::exp_to_next_level(294) as f64 * 2.02) as i64;
            while level > 295 {
                exp = (exp as f64 * 1.1) as i64;
                level -= 1;
            }
            return exp;
        }
        if level == 299 {
            return (Self::exp_to_next_level(298) as f64 * 1.5) as i64;
        }
        0
    }
}

fn floor_to_i32(value: f64) -> i32 {
    value.floor() as i32
}

/// `Character.addProp`.
fn add_prop(status: &mut CharacterStatus, prop: i32, value: i32) {
    match prop {
        INC_STR => status.strength.gear_add += value,
        INC_STR_R => status.strength.rate += value,
        INC_DEX => status.dexterity.gear_add += value,
        INC_DEX_R => status.dexterity.rate += value,
        INC_INT => status.intelligence.gear_add += value,
        INC_INT_R => status.intelligence.rate += value,
        INC_LUK => status.luck.gear_add += value,
        INC_LUK_R => status.luck.rate += value,
        INC_ALL_STAT => {
            status.strength.gear_add += value;
            status.dexterity.gear_add += value;
            status.intelligence.gear_add += value;
            status.luck.gear_add += value;
        }
        INC_PAD => status.pa_damage.gear_add += value,
        INC_PAD_R => status.pa_damage.rate += value,
        INC_PDD => status.pd_damage.gear_add += value,
        INC_PDD_R => status.pd_damage.rate += value,
        INC_MAD => status.ma_damage.gear_add += value,
        INC_MAD_R => status.ma_damage.rate += value,
        INC_MDD => status.md_damage.gear_add += value,
        INC_MDD_R => status.md_damage.rate += value,
        INC_ACC => {
            status.p_accurate.gear_add += value;
            status.m_accurate.gear_add += value;
        }
        INC_ACC_R => {
            status.p_accurate.rate += value;
            status.m_accurate.rate += value;
        }
        INC_EVA => {
            status.p_evasion.gear_add += value;
            status.m_evasion.gear_add += value;
        }
        INC_EVA_R => {
            status.p_evasion.rate += value;
            status.m_evasion.rate += value;
        }
        INC_CR => status.critical_rate.gear_add += value,
        INC_MHP => status.max_hp.gear_add += value,
        INC_MHP_R => status.max_hp.rate += value,
        INC_MMP => status.max_mp.gear_add += value,
        INC_MMP_R => status.max_mp.rate += value,
        INC_SPEED => status.move_speed.gear_add += value,
        INC_JUMP => status.jump.gear_add += value,
        INC_CRITICAL_DAMAGE => status.critical_damage.gear_add += value,
        _ => {}
    }
}

/// `Character.getAdditionProps`.
fn get_addition_props(
    addition: &Addition,
    status: &CharacterStatus,
) -> std::collections::BTreeMap<GearPropType, i32> {
    let mut props = std::collections::BTreeMap::new();
    let Some(addition_type) = addition.addition_type else {
        return props;
    };
    if addition_type != AdditionType::Critical && addition_type != AdditionType::StatInc {
        return props;
    }
    let con = match addition.con_type.map(|prop| prop.value()) {
        Some(REQ_LEVEL) => status.level >= addition.con_value.first().copied().unwrap_or(0),
        Some(REQ_JOB) => addition.con_value.contains(&status.job),
        Some(REQ_CRAFT) | None => true,
        _ => true,
    };
    if !con {
        return props;
    }

    if let Some(Ok(prob)) = addition.props.get("prob").map(|text| text.parse::<i32>()) {
        props.insert(GearPropType(INC_CR), prob);
    }

    if addition_type == AdditionType::StatInc {
        for (key, value) in &addition.props {
            let Some(prop_type) = GearPropType::parse_exact(key) else {
                continue;
            };
            let value = match value.parse::<i32>() {
                Ok(value) => value,
                Err(_) => continue,
            };
            if prop_type.value() > 0 && prop_type.value() < 100 {
                props.insert(prop_type, value);
            }
        }
    }
    props
}

/// `Character.checkGearJobReq`.
fn check_gear_job_req(props: &std::collections::BTreeMap<GearPropType, i32>, job: i32) -> bool {
    let req_job = props.get(&GearPropType(REQ_JOB)).copied().unwrap_or(0);
    let job_class = job % 1000 / 100;
    if req_job == 0 {
        return true;
    }
    if req_job == -1 {
        return job_class == 0;
    }
    // C# `1 << (jobClass - 1)` 은 시프트 수를 0x1F 로 마스킹한다.
    (req_job & 1i32.wrapping_shl((job_class - 1) as u32)) != 0
}

fn is_mechanic_gear(gear_type: i32) -> bool {
    (161..=165).contains(&gear_type)
}

fn is_dragon_gear(gear_type: i32) -> bool {
    (194..=197).contains(&gear_type)
}

/// 편의: `CharaProp` 값 + 합계를 JSON 으로.
pub fn chara_prop_json(prop: &CharaProp) -> serde_json::Value {
    serde_json::json!({
        "base": prop.base_val,
        "gear": prop.gear_add,
        "buff": prop.buff_add,
        "ebuff": prop.e_buff_add,
        "rate": prop.rate,
        "abuff_rate": prop.a_buff_rate,
        "pbuff_rate": prop.p_buff_rate,
        "total_max": prop.total_max,
        "smart": prop.smart,
        "sum": prop.get_sum(),
        "gear_req_sum": prop.get_gear_req_sum(),
        "text": prop.format_sum(),
    })
}
