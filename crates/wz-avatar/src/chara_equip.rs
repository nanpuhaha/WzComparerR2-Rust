//! `CharaEquip` — 착용 장비 슬롯 (`WzComparerR2/CharaSim/CharaEquip.cs` 포트).
//!
//! 슬롯 번호는 원본의 `GearSlots`/`CashGearSlots` 배열 인덱스를 그대로 쓴다
//! (66칸). 장비 종류 → 슬롯 매핑, 반지/펜던트의 다중 슬롯, 교체/충돌 제거
//! 규칙을 옮겼다.
//!
//! # 원본과 다르게 처리한 지점
//!
//! - **`shield` 슬롯 없음** — 원본 `GetGearSlot` 은 `GearType.shield`(109) 를
//!   어떤 슬롯에도 매핑하지 않아 `-1` 을 돌려준다. 그런데 `getPreRemoveGears`
//!   는 두손 무기를 넣을 때 `slotList[GetGearSlot(shield, 0)]`, 즉
//!   `slotList[-1]` 을 읽어 `IndexOutOfRangeException` 을 던진다. 여기서는
//!   음수 슬롯을 "충돌 없음"으로 처리한다 (원본 버그 회피, `docs/known-bugs.md`).
//! - **`longcoat → pants` 제거 분기** — 원본 두 번째 `else if` 가
//!   `pants` 를 다시 검사해 도달 불가능하다. 이식본도 그대로 두어
//!   `longcoat` 착용 시 `pants` 가 제거되지 않는다.

use crate::gear::Gear;

/// `CharaEquip.RingCount`.
pub const RING_COUNT: i32 = 6;
/// `CharaEquip.PendantCount`.
pub const PENDANT_COUNT: i32 = 2;
/// `CharaEquip` 의 슬롯 수.
pub const SLOT_COUNT: usize = 66;

// `GearType` 숫자 값 (원본 enum).
const BADGE: i32 = 118;
const CAP: i32 = 100;
const RING: i32 = 111;
const ANDROID: i32 = 166;
const MACHINE_HEART: i32 = 167;
const MEDAL: i32 = 114;
const FACE_ACCESSORY: i32 = 101;
const POCKET: i32 = 116;
const EYE_ACCESSORY: i32 = 102;
const PENDANT: i32 = 112;
const EARRINGS: i32 = 103;
const SHOULDER_PAD: i32 = 115;
const CAPE: i32 = 110;
const COAT: i32 = 104;
const LONGCOAT: i32 = 105;
const GLOVE: i32 = 108;
const PANTS: i32 = 106;
const BELT: i32 = 113;
const SHOES: i32 = 107;
const SHIELD: i32 = 109;
const DRAGON_MASK: i32 = 194;
const DRAGON_PENDANT: i32 = 195;
const DRAGON_WINGS: i32 = 196;
const DRAGON_TAIL: i32 = 197;
const MACHINE_TRANSISTORS: i32 = 165;
const MACHINE_ENGINE: i32 = 161;
const MACHINE_BODY: i32 = 164;
const MACHINE_ARMS: i32 = 162;
const MACHINE_LEGS: i32 = 163;
const TOTEM: i32 = 120;
const OH_SWORD: i32 = 130;
const DUAL_BOW: i32 = 152;
const MAGIC_ARROW: i32 = 135200;
const DEMON_SHIELD: i32 = 1099;
const SOUL_SHIELD: i32 = 1098;
const HOUR_GLASS: i32 = 17237;
const MAGIC_QUILL: i32 = 1726;
const SUB_WEAPON: i32 = -2;

/// 착용 장비 슬롯 집합.
#[derive(Debug, Clone, PartialEq)]
pub struct CharaEquip {
    pub gear_slots: Vec<Option<Gear>>,
    pub cash_gear_slots: Vec<Option<Gear>>,
}

impl Default for CharaEquip {
    fn default() -> Self {
        Self::new()
    }
}

/// `AddGear` 결과. `None` 이면 원본이 `false` 를 돌려준 경우다.
#[derive(Debug, Clone, PartialEq)]
pub struct AddGearOutcome {
    /// 인벤토리로 돌려보낼 장비. 같은 슬롯에서 밀려난 장비와 충돌 장비가
    /// 원본 순서대로 들어간다.
    pub removed: Vec<RemovedGear>,
}

/// `AddGear` 가 돌려준 제거 장비 한 건.
#[derive(Debug, Clone, PartialEq)]
pub struct RemovedGear {
    pub gear: Gear,
    /// 충돌 제거(예: 두손 무기 ↔ 보조무기)로 목록에 들어간 경우, 그 장비가
    /// **아직 남아 있는** 슬롯 인덱스. 원본은 충돌 장비를 슬롯에서 지우지
    /// 않으므로 호출자가 상태를 함께 맞춰야 한다.
    pub conflict_slot: Option<usize>,
}

impl CharaEquip {
    pub fn new() -> Self {
        Self {
            gear_slots: vec![None; SLOT_COUNT],
            cash_gear_slots: vec![None; SLOT_COUNT],
        }
    }

    /// `CharaEquip.GetGearSlot`.
    ///
    /// 원본은 C# `switch` 의 `default` 를 사용하므로 모든 값이 처리된다.
    /// 범위 밖/미지원 타입은 `-1`.
    pub fn get_gear_slot(gear_type: i32, index: i32) -> i32 {
        match gear_type {
            BADGE => 0,
            CAP => 1,
            RING => match index {
                0 => 8,
                1 => 9,
                2 => 23,
                3 => 24,
                4 => 2,
                5 => 7,
                _ => -1,
            },
            ANDROID => 3,
            MACHINE_HEART => 4,
            MEDAL => 5,
            FACE_ACCESSORY => 6,
            POCKET => 10,
            EYE_ACCESSORY => 11,
            PENDANT => match index {
                0 => 17,
                1 => 12,
                _ => -1,
            },
            EARRINGS => 13,
            SHOULDER_PAD => 14,
            CAPE => 15,
            COAT | LONGCOAT => 16,
            GLOVE => 20,
            PANTS => 21,
            BELT => 22,
            SHOES => 27,
            DRAGON_MASK => 35,
            DRAGON_PENDANT => 36,
            DRAGON_WINGS => 37,
            DRAGON_TAIL => 38,
            MACHINE_TRANSISTORS => 39,
            MACHINE_ENGINE => 40,
            MACHINE_BODY => 41,
            MACHINE_ARMS => 42,
            MACHINE_LEGS => 43,
            TOTEM => match index {
                0 => 44,
                1 => 45,
                2 => 46,
                _ => -1,
            },
            _ => {
                if wz_db::is_left_weapon(gear_type) || wz_db::is_double_hand_weapon(gear_type) {
                    18
                } else if is_sub_weapon(gear_type) {
                    19
                } else {
                    -1
                }
            }
        }
    }

    /// `CharaEquip.GearsEquiped` — 장비 슬롯을 먼저, 캐시 슬롯을 나중에.
    pub fn gears_equipped(&self) -> impl Iterator<Item = &Gear> {
        self.gear_slots
            .iter()
            .chain(self.cash_gear_slots.iter())
            .filter_map(|slot| slot.as_ref())
    }

    /// `CharaEquip.GearsEquiped` 의 가변 버전. `CheckGearEnabled` 가 상태를
    /// 바꿔야 하므로 필요하다.
    pub fn gears_equipped_mut(&mut self) -> impl Iterator<Item = &mut Gear> {
        self.gear_slots
            .iter_mut()
            .chain(self.cash_gear_slots.iter_mut())
            .filter_map(|slot| slot.as_mut())
    }

    /// `CharaEquip.AddGear(Gear, out Gear[])` — 빈 슬롯을 골라 넣는다.
    pub fn add_gear(&mut self, gear: Gear) -> Option<AddGearOutcome> {
        let empty = self.get_empty_slot_index(gear.gear_type, gear.cash());
        self.add_gear_at(gear, empty)
    }

    /// `CharaEquip.AddGear(Gear, int index, out Gear[])`.
    pub fn add_gear_at(&mut self, gear: Gear, index: i32) -> Option<AddGearOutcome> {
        let slot = Self::get_gear_slot(gear.gear_type, index);
        if slot < 0 {
            return None;
        }
        let cash = gear.cash();
        let mut removed = Vec::new();
        let list = if cash {
            &mut self.cash_gear_slots
        } else {
            &mut self.gear_slots
        };
        let slot_index = slot as usize;
        if let Some(old) = list[slot_index].take() {
            removed.push(RemovedGear {
                gear: old,
                conflict_slot: None,
            });
        }
        list[slot_index] = Some(gear);
        let new_gear_type = list[slot_index].as_ref().expect("방금 넣은 장비").gear_type;
        if let Some((conflict, conflict_slot)) =
            self.pre_remove_gear(new_gear_type, cash, slot_index)
        {
            // 원본은 충돌 장비를 **슬롯에서 제거하지 않고** `removed` 목록에만
            // 넣는다 (호출자가 인벤토리로 옮긴다). 같은 동작을 유지한다.
            removed.push(RemovedGear {
                gear: conflict,
                conflict_slot: Some(conflict_slot),
            });
        }
        Some(AddGearOutcome { removed })
    }

    /// `CharaEquip.GetEmptySlotIndex`.
    pub fn get_empty_slot_index(&self, gear_type: i32, cash: bool) -> i32 {
        let list = if cash {
            &self.cash_gear_slots
        } else {
            &self.gear_slots
        };
        let max = match gear_type {
            RING => RING_COUNT,
            PENDANT => PENDANT_COUNT,
            _ => return 0,
        };
        for i in 0..max {
            let slot = Self::get_gear_slot(gear_type, i);
            if slot >= 0 && list[slot as usize].is_none() {
                return i;
            }
        }
        0
    }

    /// `getPreRemoveGears` 구현. `new_gear_type` 은 새로 넣은 장비 종류.
    ///
    /// `just_added` 는 방금 새 장비를 넣은 슬롯이다. 원본은 `slotList` 를
    /// 그대로 읽는데, 같은 슬롯을 읽는 분기는 없으므로 값은 달라지지 않는다.
    /// 음수 슬롯(원본의 `IndexOutOfRangeException`)은 충돌 없음으로 본다.
    ///
    /// 두 번째 `pants` 분기는 원본의 도달 불가능한 버그를 그대로 옮긴
    /// 것이므로 clippy 예외를 둔다.
    #[allow(clippy::ifs_same_cond, clippy::if_same_then_else)]
    pub fn pre_remove_gear(
        &self,
        new_gear_type: i32,
        cash: bool,
        just_added: usize,
    ) -> Option<(Gear, usize)> {
        let _ = just_added;
        let list = if cash {
            &self.cash_gear_slots
        } else {
            &self.gear_slots
        };
        let at = |gear_type: i32| -> Option<(Gear, usize)> {
            let slot = Self::get_gear_slot(gear_type, 0);
            if slot < 0 {
                return None;
            }
            list.get(slot as usize)
                .and_then(|g| g.as_ref())
                .map(|gear| (gear.clone(), slot as usize))
        };

        if wz_db::is_double_hand_weapon(new_gear_type) {
            // 원본은 `slotList[GetGearSlot(shield, 0)]` = `slotList[-1]` 로
            // 예외를 던진다. 이식본은 `None` (충돌 없음)으로 처리한다.
            at(SHIELD)
        } else if is_sub_weapon(new_gear_type) {
            at(OH_SWORD).filter(|(gear, _)| {
                wz_db::is_double_hand_weapon(gear.gear_type)
                    || (new_gear_type != MAGIC_ARROW && gear.gear_type == DUAL_BOW)
            })
        } else if new_gear_type == DUAL_BOW {
            at(MAGIC_ARROW).filter(|(gear, _)| gear.gear_type != MAGIC_ARROW)
        } else if new_gear_type == PANTS {
            at(LONGCOAT).filter(|(gear, _)| gear.gear_type == LONGCOAT)
        } else if new_gear_type == PANTS {
            // 원본 버그: `longcoat` 분기가 다시 `pants` 를 검사한다. 도달 불가.
            at(PANTS).filter(|(gear, _)| gear.gear_type == PANTS)
        } else {
            None
        }
    }

    /// 지정 슬롯을 비우고 장비를 돌려준다 (`GearSlots[i] = null` 대응).
    pub fn remove_slot(&mut self, slot: usize, cash: bool) -> Option<Gear> {
        if cash {
            self.cash_gear_slots.get_mut(slot)?.take()
        } else {
            self.gear_slots.get_mut(slot)?.take()
        }
    }
}

/// `Gear.IsSubWeapon` 의 지역 사본 — 충돌 판정에서 쓰는 상수만 본다.
///
/// 원본 `Gear.IsSubWeapon` 과 같은 조건이다.
fn is_sub_weapon(gear_type: i32) -> bool {
    matches!(
        gear_type,
        SUB_WEAPON | 134 | DEMON_SHIELD | SOUL_SHIELD | HOUR_GLASS | MAGIC_QUILL
    ) || gear_type / 1000 == 135
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gear::{Gear, GearState};

    fn gear(id: i32, gear_type: i32) -> Gear {
        Gear {
            item_id: id,
            gear_type,
            state: GearState::Enable,
            ..Gear::default()
        }
    }

    #[test]
    fn slot_mapping_matches_original() {
        assert_eq!(CharaEquip::get_gear_slot(CAP, 0), 1);
        assert_eq!(CharaEquip::get_gear_slot(RING, 0), 8);
        assert_eq!(CharaEquip::get_gear_slot(RING, 2), 23);
        assert_eq!(CharaEquip::get_gear_slot(RING, 5), 7);
        assert_eq!(CharaEquip::get_gear_slot(RING, 6), -1);
        assert_eq!(CharaEquip::get_gear_slot(PENDANT, 0), 17);
        assert_eq!(CharaEquip::get_gear_slot(PENDANT, 1), 12);
        assert_eq!(CharaEquip::get_gear_slot(COAT, 0), 16);
        assert_eq!(CharaEquip::get_gear_slot(LONGCOAT, 0), 16);
        assert_eq!(CharaEquip::get_gear_slot(OH_SWORD, 0), 18);
        assert_eq!(CharaEquip::get_gear_slot(152, 0), 18);
        assert_eq!(CharaEquip::get_gear_slot(MAGIC_ARROW, 0), 19);
        assert_eq!(CharaEquip::get_gear_slot(SHIELD, 0), -1);
        assert_eq!(CharaEquip::get_gear_slot(TOTEM, 2), 46);
        assert_eq!(CharaEquip::get_gear_slot(TOTEM, 3), -1);
    }

    #[test]
    fn ring_slots_fill_in_order() {
        let mut equip = CharaEquip::new();
        equip.add_gear(gear(1, RING)).unwrap();
        equip.add_gear(gear(2, RING)).unwrap();
        assert_eq!(equip.gear_slots[8].as_ref().unwrap().item_id, 1);
        assert_eq!(equip.gear_slots[9].as_ref().unwrap().item_id, 2);
        assert_eq!(equip.get_empty_slot_index(RING, false), 2);
    }

    #[test]
    fn same_slot_gear_is_reported_removed() {
        let mut equip = CharaEquip::new();
        equip.add_gear(gear(1, CAP)).unwrap();
        let outcome = equip.add_gear(gear(2, CAP)).unwrap();
        assert_eq!(outcome.removed.len(), 1);
        assert_eq!(outcome.removed[0].gear.item_id, 1);
        assert_eq!(equip.gear_slots[1].as_ref().unwrap().item_id, 2);
    }

    #[test]
    fn double_hand_equip_does_not_panic_on_shield_slot() {
        // 원본은 `slotList[-1]` 로 예외. 이식본은 충돌 없음으로 처리한다.
        let mut equip = CharaEquip::new();
        let outcome = equip.add_gear(gear(1, 140)).unwrap();
        assert!(outcome.removed.is_empty());
        assert_eq!(equip.gear_slots[18].as_ref().unwrap().item_id, 1);
    }

    #[test]
    fn pants_removes_longcoat_but_not_reverse() {
        let mut equip = CharaEquip::new();
        equip.add_gear(gear(1, LONGCOAT)).unwrap();
        let outcome = equip.add_gear(gear(2, PANTS)).unwrap();
        assert_eq!(outcome.removed.len(), 1);
        assert_eq!(outcome.removed[0].gear.item_id, 1);
        assert_eq!(outcome.removed[0].conflict_slot, Some(16));
        // 원본은 충돌 장비를 슬롯에서 지우지 않는다 (16 에 longcoat 유지).
        assert_eq!(equip.gear_slots[16].as_ref().unwrap().item_id, 1);
        assert_eq!(equip.gear_slots[21].as_ref().unwrap().item_id, 2);
    }
}
