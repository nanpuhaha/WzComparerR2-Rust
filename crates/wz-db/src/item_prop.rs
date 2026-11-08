//! `ItemPropType` / `ItemSpecType` / `ItemCoreSpecType` — 아이템 속성 enum.
//!
//! 원본 `WzComparerR2.Common/CharaSim/ItemPropType.cs` · `ItemSpecType.cs` ·
//! `ItemCoreSpecType.cs` 의 **이름/값 표**를 그대로 옮겼다. `Item.cs` 는 이
//! 셋을 `Enum.TryParse` (대소문자 구분) 로 읽고, 툴팁 렌더러는
//! `Enum.Parse(..., true)` (대소문자 무시) 를 쓰는 곳도 있다.
//!
//! # 왜 문자열이 아니라 newtype 인가
//!
//! C# `Enum.Parse`/`TryParse` 는 **정의되지 않은 숫자 문자열도** 받아들인다
//! (`"9999"` → `(ItemPropType)9999`). 이름 있는 variant 만 가진 Rust enum
//! 으로는 이 동작을 재현할 수 없어 `i32` newtype 으로 둔다
//! (`wz_db::gear_prop::GearPropType` 과 같은 규칙).
//!
//! # `Enum.Parse` 재현 범위
//!
//! - 앞뒤 공백 제거 (C# `NumberStyles.Integer` 의 AllowLeading/TrailingWhite)
//! - 첫 글자가 `+`/`-`/숫자면 정수 파싱 (정의되지 않은 값 허용)
//! - 그 외에는 이름 매칭 (대소문자 무시 여부는 인자)
//!
//! `[Flags]` 가 아니므로 `"1,2"` 같은 조합 문자열은 받지 않는다.

use serde::{Deserialize, Serialize};

/// 세 enum 의 공통 구현.
///
/// C# 이름 표를 `NAMES` 로 따로 두는 이유는 Rust variant 이름을 idiomatic
/// 으로 바꿨기 때문이다 (`Ctrl_mobLv` → `CtrlMobLv`). `Enum.GetName` 이
/// 필요한 곳은 `csharp_name` 을 쓴다.
macro_rules! item_enum {
    (
        $(#[$meta:meta])*
        $name:ident, $all:ident, $names:ident,
        [$($variant:ident = $value:literal),+ $(,)?]
    ) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub i32);

        impl $name {
            $(#[allow(non_upper_case_globals)] pub const $variant: Self = Self($value);)+

            /// 원본 숫자 값.
            pub fn value(self) -> i32 {
                self.0
            }

            /// `Enum.GetName(typeof(...), value)` — **Rust** variant 이름.
            ///
            /// C# 선언 이름이 필요하면 [`Self::csharp_name`] 을 쓴다.
            pub fn name(self) -> Option<&'static str> {
                $all
                    .iter()
                    .find(|(_, value)| *value == self.0)
                    .map(|(name, _)| *name)
            }

            /// `Enum.GetName(typeof(...), value)` — C# 선언 이름.
            ///
            /// 선언 순서가 곧 값 순서라 `ALL`/`NAMES` 의 같은 인덱스가 짝이다.
            pub fn csharp_name(self) -> Option<&'static str> {
                $all
                    .iter()
                    .position(|(_, value)| *value == self.0)
                    .and_then(|index| $names.get(index).copied())
            }

            /// `Enum.Parse(typeof(...), text, ignoreCase)`.
            ///
            /// 실패(정의되지 않은 이름, 숫자 파싱 실패)하면 `None`.
            pub fn parse(text: &str, ignore_case: bool) -> Option<Self> {
                let text = text.trim();
                if text.is_empty() {
                    return None;
                }
                let first = text.as_bytes()[0];
                if first == b'+' || first == b'-' || first.is_ascii_digit() {
                    return text.parse::<i32>().ok().map(Self);
                }
                $names
                    .iter()
                    .position(|name| {
                        if ignore_case {
                            name.eq_ignore_ascii_case(text)
                        } else {
                            *name == text
                        }
                    })
                    .map(|index| Self($all[index].1))
            }

            /// `Enum.TryParse(text, out _)` / `Enum.Parse(..., ignoreCase: false)`.
            pub fn parse_exact(text: &str) -> Option<Self> {
                Self::parse(text, false)
            }

            /// `Enum.Parse(..., ignoreCase: true)`.
            pub fn parse_ci(text: &str) -> Option<Self> {
                Self::parse(text, true)
            }
        }

        /// 원본 선언 순서의 **(Rust 변형 이름, 값)** 표.
        pub const $all: &[(&str, i32)] = &[$( (stringify!($variant), $value) ),+];
    };
}

item_enum! {
    /// `ItemPropType` — `info` 하위 속성과 `exp_*` 파생 속성.
    ItemPropType, ITEM_PROP_ALL, ITEM_PROP_NAMES,
    [
        Price = 1,
        Lv = 2,
        ReqLevel = 3,
        Cash = 4,
        Quest = 5,
        Pquest = 6,
        TradeBlock = 7,
        NotSale = 8,
        Only = 9,
        TradeAvailable = 10,
        AccountSharable = 11,
        ExchangeableOnce = 12,
        AccountSharableAfterExchange = 13,
        TimeLimited = 14,
        SetItemID = 15,
        CharismaEXP = 16,
        SenseEXP = 17,
        InsightEXP = 18,
        WillEXP = 19,
        CraftEXP = 20,
        CharmEXP = 21,
        NickTag = 22,
        WonderGrade = 23,
        Life = 24,
        Permanent = 25,
        MultiPet = 26,
        LimitedLife = 27,
        FlatRate = 28,
        NoMoveToLocker = 29,
        ExpMinLev = 30,
        ExpMaxLev = 31,
        DressUpgrade = 32,
        OnlyCash = 33,
        NoScroll = 34,
        NoRevive = 35,
        PickupItem = 36,
        LongRange = 37,
        SweepForDrop = 38,
        PickupAll = 39,
        ConsumeHp = 40,
        ConsumeMp = 41,
        AutoBuff = 42,
        GiantPet = 43,
        UseTradeBlock = 44,
        Level = 45,
        SharableOnce = 46,
        BtsLabel = 47,
        BlackpinkLabel = 48,
        AddTooltipTuc = 49,
        AddTooltipTucCnt = 50,
        PointCost = 51,
        TamingMob = 52,
        CashTradeBlock = 53,
        NoPetEquipCoupon = 54,
        Mintable = 55,
    ]
}

/// `ItemPropType` 의 C# 선언 이름 표 (`ALL` 과 같은 순서).
pub const ITEM_PROP_NAMES: &[&str] = &[
    "price",
    "lv",
    "reqLevel",
    "cash",
    "quest",
    "pquest",
    "tradeBlock",
    "notSale",
    "only",
    "tradeAvailable",
    "accountSharable",
    "exchangeableOnce",
    "accountSharableAfterExchange",
    "timeLimited",
    "setItemID",
    "charismaEXP",
    "senseEXP",
    "insightEXP",
    "willEXP",
    "craftEXP",
    "charmEXP",
    "nickTag",
    "wonderGrade",
    "life",
    "permanent",
    "multiPet",
    "limitedLife",
    "flatRate",
    "noMoveToLocker",
    "exp_minLev",
    "exp_maxLev",
    "dressUpgrade",
    "onlyCash",
    "noScroll",
    "noRevive",
    "pickupItem",
    "longRange",
    "sweepForDrop",
    "pickupAll",
    "consumeHP",
    "consumeMP",
    "autoBuff",
    "giantPet",
    "useTradeBlock",
    "level",
    "sharableOnce",
    "BTSLabel",
    "BLACKPINKLabel",
    "addTooltip_tuc",
    "addTooltip_tucCnt",
    "pointCost",
    "tamingMob",
    "cashTradeBlock",
    "noPetEquipCoupon",
    "mintable",
];

item_enum! {
    /// `ItemSpecType` — `spec` 하위 속성.
    ItemSpecType, ITEM_SPEC_ALL, ITEM_SPEC_NAMES,
    [
        Recipe = 100,
        ReqSkill = 101,
        ReqSkillLevel = 102,
        ReqSkillProficiency = 103,
        RecipeValidDay = 104,
        RecipeUseCount = 105,
        Cosmetic = 106,
        Morph = 107,
    ]
}

/// `ItemSpecType` 의 C# 선언 이름 표 (`ALL` 과 같은 순서).
pub const ITEM_SPEC_NAMES: &[&str] = &[
    "recipe",
    "reqSkill",
    "reqSkillLevel",
    "reqSkillProficiency",
    "recipeValidDay",
    "recipeUseCount",
    "cosmetic",
    "morph",
];

item_enum! {
    /// `ItemCoreSpecType` — `corespec` 하위 속성.
    ItemCoreSpecType, ITEM_CORE_SPEC_ALL, ITEM_CORE_SPEC_NAMES,
    [
        CtrlMobLv = 0,
        CtrlMobHpRate = 1,
        CtrlMobRate = 2,
        CtrlMobRateSpecial = 3,
        CtrlChangeMob = 4,
        CtrlChangeBgm = 5,
        CtrlChangeBackGrnd = 6,
        CtrlPartyExp = 7,
        CtrlPartyExpSpecial = 8,
        CtrlAddMob = 9,
        CtrlDropRate = 10,
        CtrlDropRateSpecial = 11,
        CtrlDropRateHerb = 12,
        CtrlDropRateMineral = 13,
        CtrlDropRareEquip = 14,
        CtrlReward = 15,
        CtrlAddMission = 16,
    ]
}

/// `ItemCoreSpecType` 의 C# 선언 이름 표 (`ALL` 과 같은 순서).
pub const ITEM_CORE_SPEC_NAMES: &[&str] = &[
    "Ctrl_mobLv",
    "Ctrl_mobHPRate",
    "Ctrl_mobRate",
    "Ctrl_mobRateSpecial",
    "Ctrl_change_Mob",
    "Ctrl_change_BGM",
    "Ctrl_change_BackGrnd",
    "Ctrl_partyExp",
    "Ctrl_partyExpSpecial",
    "Ctrl_addMob",
    "Ctrl_dropRate",
    "Ctrl_dropRateSpecial",
    "Ctrl_dropRate_Herb",
    "Ctrl_dropRate_Mineral",
    "Ctrl_dropRareEquip",
    "Ctrl_reward",
    "Ctrl_addMission",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_prop_table_and_parse_semantics() {
        assert_eq!(ITEM_PROP_ALL.len(), 55);
        assert_eq!(
            ItemPropType::parse_exact("price"),
            Some(ItemPropType::Price)
        );
        assert_eq!(ItemPropType::parse_exact("Price"), None, "정확 일치");
        assert_eq!(ItemPropType::parse_ci("Price"), Some(ItemPropType::Price));
        assert_eq!(ItemPropType::parse_exact(" 7 "), Some(ItemPropType(7)));
        assert_eq!(ItemPropType::parse_exact("9999"), Some(ItemPropType(9999)));
        assert_eq!(ItemPropType::parse_exact("-1"), Some(ItemPropType(-1)));
        assert_eq!(ItemPropType::parse_exact("1,2"), None);
        assert_eq!(ItemPropType::parse_exact(""), None);
        assert_eq!(ItemPropType(0).name(), None);
        assert_eq!(ItemPropType(55).csharp_name(), Some("mintable"));
        assert_eq!(ItemPropType(9999).csharp_name(), None);
    }

    #[test]
    fn item_spec_table_and_names() {
        assert_eq!(ITEM_SPEC_ALL.len(), 8);
        assert_eq!(ItemSpecType::parse_exact("recipe"), Some(ItemSpecType(100)));
        assert_eq!(ItemSpecType::parse_ci("Recipe"), Some(ItemSpecType(100)));
        assert_eq!(ItemSpecType::parse_exact("Recipe"), None);
        assert_eq!(ItemSpecType(107).csharp_name(), Some("morph"));
        assert_eq!(ItemSpecType(99).name(), None);
        assert_eq!(ItemSpecType(99).csharp_name(), None);
    }

    #[test]
    fn item_core_spec_table_and_names() {
        assert_eq!(ITEM_CORE_SPEC_ALL.len(), 17);
        assert_eq!(
            ItemCoreSpecType::parse_exact("Ctrl_addMission"),
            Some(ItemCoreSpecType(16))
        );
        assert_eq!(
            ItemCoreSpecType::parse_exact("ctrl_addmission"),
            None,
            "Item.cs 는 대소문자를 구분한다"
        );
        assert_eq!(ItemCoreSpecType(9).csharp_name(), Some("Ctrl_addMob"));
        assert_eq!(ItemCoreSpecType(17).csharp_name(), None);
    }

    #[test]
    fn tables_match_declared_names() {
        for (index, (name, value)) in ITEM_PROP_ALL.iter().enumerate() {
            let csharp = ITEM_PROP_NAMES[index];
            assert_eq!(ItemPropType(*value).csharp_name(), Some(csharp));
            assert_eq!(
                ItemPropType::parse_exact(csharp),
                Some(ItemPropType(*value))
            );
            assert!(!name.is_empty());
        }
        for (index, (name, value)) in ITEM_SPEC_ALL.iter().enumerate() {
            let csharp = ITEM_SPEC_NAMES[index];
            assert_eq!(ItemSpecType(*value).csharp_name(), Some(csharp));
            assert_eq!(
                ItemSpecType::parse_exact(csharp),
                Some(ItemSpecType(*value))
            );
            assert!(!name.is_empty());
        }
        for (index, (name, value)) in ITEM_CORE_SPEC_ALL.iter().enumerate() {
            let csharp = ITEM_CORE_SPEC_NAMES[index];
            assert_eq!(ItemCoreSpecType(*value).csharp_name(), Some(csharp));
            assert_eq!(
                ItemCoreSpecType::parse_exact(csharp),
                Some(ItemCoreSpecType(*value))
            );
            assert!(!name.is_empty());
        }
    }
}
