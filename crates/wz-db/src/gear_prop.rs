//! `GearPropType` — CharaSim 장비 속성 enum.
//!
//! 원본 `WzComparerR2.Common/CharaSim/GearPropType.cs` 의 **이름/값 표**를
//! 그대로 옮겼다(seotbeo `a718a32`, 2026-10-24 기준 194개. 릴리스 `m26111600` 과 같다).
//! 원본은 값을 선언 순서로 매기므로 중간에 항목이 들어가면 뒤 번호가 모두 밀린다. 코드에서는
//! 번호를 숫자로 적지 말고 [`GearPropType::named`] 로 이름에서 얻는다. 값은 이름 조회(`Enum.GetName`)와 정렬(`List.Sort`)에 쓰이므로
//! 생략할 수 없다. 원본과 마찬가지로 이 enum 은 `[Flags]` 가 아니다.
//!
//! # 왜 문자열이 아니라 newtype 인가
//!
//! C# `Enum.Parse`/`TryParse` 는 **정의되지 않은 숫자 문자열도** 받아들인다
//! (`"9999"` → `(GearPropType)9999`). 또 `(GearPropType)0` 은 이름이 없는
//! 기본값이다. 이름 있는 variant 만 가진 Rust enum 으로는 이 두 동작을
//! 재현할 수 없어 `i32` newtype 으로 둔다.
//!
//! # `Enum.Parse` 재현 범위
//!
//! - 앞뒤 공백 제거
//! - 첫 글자가 `+`/`-`/숫자면 정수 파싱 (정의되지 않은 값 허용, 파싱 실패는 `None`)
//! - 그 외에는 이름 매칭 (대소문자 무시 여부는 인자)
//!
//! `[Flags]` 가 아니므로 `"1,2"` 같은 조합 문자열은 받지 않는다 (원본도 예외).

use serde::{Deserialize, Serialize};

/// `GearPropType` 값. `0` 은 원본에서 이름 없는 기본값이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GearPropType(pub i32);

impl GearPropType {
    /// `(GearPropType)0` — 이름 없는 기본값.
    pub const NONE: Self = Self(0);
    pub const REQ_LEVEL: Self = Self(1000);
    pub const REQ_JOB: Self = Self(1005);
    pub const REQ_CRAFT: Self = Self(203);
    pub const REQ_WEEK_DAY: Self = Self(1008);

    /// 표의 이름으로 값을 얻는다. `const` 항목에서만 쓴다: 없는 이름이면 아래 색인이 표 끝을 넘어
    /// 상수 평가가 실패하므로 컴파일 오류가 된다. 실행 중 이름 조회는 [`Self::parse_exact`] 를 쓴다.
    #[must_use]
    pub const fn named(name: &str) -> Self {
        let mut i = 0;
        while i < ALL.len() && !const_str_eq(ALL[i].0, name) {
            i += 1;
        }
        Self(ALL[i].1)
    }

    /// 원본 숫자 값.
    pub fn value(self) -> i32 {
        self.0
    }

    /// `Enum.GetName(typeof(GearPropType), value)` — 정의되지 않은 값이면 `None`.
    pub fn name(self) -> Option<&'static str> {
        ALL.iter()
            .find(|(_, value)| *value == self.0)
            .map(|(name, _)| *name)
    }

    /// `Enum.Parse(typeof(GearPropType), text, ignoreCase)`.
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
        ALL.iter()
            .find(|(name, _)| {
                if ignore_case {
                    name.eq_ignore_ascii_case(text)
                } else {
                    *name == text
                }
            })
            .map(|(_, value)| Self(*value))
    }

    /// `Enum.Parse(..., ignoreCase: false)` / `Enum.TryParse(..., out _)`.
    pub fn parse_exact(text: &str) -> Option<Self> {
        Self::parse(text, false)
    }

    /// `Enum.Parse(..., ignoreCase: true)`.
    pub fn parse_ci(text: &str) -> Option<Self> {
        Self::parse(text, true)
    }
}

const fn const_str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// 원본 `GearPropType` 의 전체 이름/값 표 (선언 순서).
pub const ALL: &[(&str, i32)] = &[
    ("incARC", 1),
    ("incAUT", 2),
    ("incSTR", 3),
    ("incSTRr", 4),
    ("incDEX", 5),
    ("incDEXr", 6),
    ("incINT", 7),
    ("incINTr", 8),
    ("incLUK", 9),
    ("incLUKr", 10),
    ("incAllStat_incMHP", 11),
    ("incAllStat_incMHP_incMMP", 12),
    ("incAllStat_incMHP25", 13),
    ("incAllStat_incMHP50_incMMP50", 14),
    ("incAllStat", 15),
    ("statR", 16),
    ("incMHP_incMMP", 17),
    ("incMHPr_incMMPr", 18),
    ("incMHP", 19),
    ("incMHPr", 20),
    ("incMMP", 21),
    ("incMMPr", 22),
    ("incMDF", 23),
    ("incPAD_incMAD", 24),
    ("incPAD", 25),
    ("incWAT", 26),
    ("incMAD", 27),
    ("incAD", 28),
    ("incPDD_incMDD", 29),
    ("incPDD", 30),
    ("incMDD", 31),
    ("incACC_incEVA", 32),
    ("incACC", 33),
    ("incEVA", 34),
    ("incSpeed", 35),
    ("incJump", 36),
    ("incCraft", 37),
    ("attackSpeed", 38),
    ("knockback", 39),
    ("incPVPDamage", 40),
    ("damR", 41),
    ("bdR", 42),
    ("incBDR", 43),
    ("imdR", 44),
    ("incIMDR", 45),
    ("nbdR", 46),
    ("incCHUC", 47),
    ("incPQEXPr", 48),
    ("incEXPr", 49),
    ("incCRT", 50),
    ("incCRD", 51),
    ("incPADr", 100),
    ("incMADr", 101),
    ("incPDDr", 102),
    ("incMDDr", 103),
    ("incACCr", 104),
    ("incEVAr", 105),
    ("incCr", 106),
    ("incCDr", 107),
    ("incDAMr", 108),
    ("RecoveryHP", 109),
    ("RecoveryMP", 110),
    ("face", 111),
    ("prop", 112),
    ("time", 113),
    ("HP", 114),
    ("MP", 115),
    ("attackType", 116),
    ("ignoreTargetDEF", 117),
    ("ignoreDAM", 118),
    ("ignoreDAMr", 119),
    ("DAMreflect", 120),
    ("mpconReduce", 121),
    ("mpRestore", 122),
    ("incMesoProp", 123),
    ("incRewardProp", 124),
    ("incAllskill", 125),
    ("RecoveryUP", 126),
    ("boss", 127),
    ("level", 128),
    ("incTerR", 129),
    ("incAsrR", 130),
    ("reduceCooltime", 131),
    ("incCriticaldamageMax", 132),
    ("incCriticaldamageMin", 133),
    ("sealed", 134),
    ("incSTRlv", 135),
    ("incDEXlv", 136),
    ("incINTlv", 137),
    ("incLUKlv", 138),
    ("incMaxDamage", 139),
    ("incMHPlv", 140),
    ("incPADlv", 141),
    ("incMADlv", 142),
    ("incCriticaldamage", 143),
    ("incCriticaldamageF", 144),
    ("Option", 145),
    ("OptionToMob", 146),
    ("activeSkill", 147),
    ("bonusByTime", 148),
    ("tuc", 200),
    ("setItemID", 201),
    ("durability", 202),
    ("reqCraft", 203),
    ("cash", 204),
    ("royalSpecial", 205),
    ("masterSpecial", 206),
    ("reduceReq", 207),
    ("mastery", 300),
    ("criticaldamage", 301),
    ("epad", 302),
    ("emad", 303),
    ("epdd", 304),
    ("emdd", 305),
    ("emhp", 306),
    ("emmp", 307),
    ("smartpad", 308),
    ("smartacc", 309),
    ("smarteva", 310),
    ("reqLevel", 1000),
    ("reqSTR", 1001),
    ("reqDEX", 1002),
    ("reqINT", 1003),
    ("reqLUK", 1004),
    ("reqJob", 1005),
    ("reqPOP", 1006),
    ("reqSpecJob", 1007),
    ("reqWeekDay", 1008),
    ("grade", 1009),
    ("only", 1100),
    ("tradeBlock", 1101),
    ("accountSharable", 1102),
    ("accountSharableAfterExchange", 1103),
    ("onlyEquip", 1104),
    ("tradeAvailable", 1105),
    ("equipTradeBlock", 1106),
    ("sharableOnce", 1107),
    ("notExtend", 1108),
    ("epicItem", 1109),
    ("charismaEXP", 1110),
    ("senseEXP", 1111),
    ("insightEXP", 1112),
    ("willEXP", 1113),
    ("craftEXP", 1114),
    ("charmEXP", 1115),
    ("cashForceCharmExp", 1116),
    ("accountShareTag", 1117),
    ("noPotential", 1118),
    ("fixedPotential", 1119),
    ("timeLimited", 1120),
    ("specialGrade", 1121),
    ("fixedGrade", 1122),
    ("unchangeable", 1123),
    ("superiorEqp", 1124),
    ("limitBreak", 1125),
    ("nActivatedSocket", 1126),
    ("jokerToSetItem", 1127),
    ("medalTag", 1128),
    ("chatBalloon", 1129),
    ("nameTag", 1130),
    ("ringOptionSkill", 1131),
    ("ringOptionSkillLv", 1132),
    ("abilityTimeLimited", 1133),
    ("blockGoldHammer", 1134),
    ("exceptUpgrade", 1135),
    ("colorvar", 1136),
    ("noMoveToLocker", 1137),
    ("onlyUpgrade", 1138),
    ("cantRepair", 1139),
    ("noPetEquipStatMoveItem", 1140),
    ("BTSLabel", 1141),
    ("BLACKPINKLabel", 1142),
    ("android", 1143),
    ("noLookChange", 1144),
    ("tucIgnoreForPotential", 1145),
    ("Etuc", 1146),
    ("CuttableCount", 1147),
    ("illusionGrade", 1148),
    ("limitedLabel", 1149),
    ("noPrism", 1150),
    ("noTradeLimitCash", 1151),
    ("magicLayerWz2", 1152),
    ("setExtraOption", 1153),
    ("reissueBan", 1154),
    ("collabo", 1155),
    ("isAbleCustomIllust", 1156),
    ("activeSkillRing", 1157),
    ("blockUpgradeExtraOption", 1158),
    ("blockUpgradeStarforce", 1159),
    ("mintable", 1160),
    ("gatherTool_incSkillLevel", 2000),
    ("gatherTool_incSpeed", 2001),
    ("gatherTool_incNum", 2002),
    ("gatherTool_reqSkillLevel", 2003),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_and_numbers_like_enum_parse() {
        assert_eq!(GearPropType::parse_exact("incSTR"), Some(GearPropType(3)));
        assert_eq!(
            GearPropType::parse_exact("IncStr"),
            None,
            "정확 일치는 대소문자 구분"
        );
        assert_eq!(GearPropType::parse_ci("IncStr"), Some(GearPropType(3)));
        assert_eq!(GearPropType::parse_exact("sealed"), Some(GearPropType(134)));
        assert_eq!(
            GearPropType::parse_exact(" 9999 "),
            Some(GearPropType(9999))
        );
        assert_eq!(GearPropType::parse_exact("-1"), Some(GearPropType(-1)));
        assert_eq!(GearPropType::parse_exact("1,2"), None);
        assert_eq!(GearPropType::parse_exact(""), None);
        assert_eq!(GearPropType::parse_exact("incNBDR"), None);
    }

    #[test]
    fn named_matches_the_table() {
        const INC_MHP: GearPropType = GearPropType::named("incMHP");
        assert_eq!(INC_MHP, GearPropType(19));
        for (name, value) in ALL {
            assert_eq!(GearPropType::named(name), GearPropType(*value), "{name}");
        }
    }

    /// 원본 seotbeo `a718a32`(릴리스 `m26111600`) 이 `incLUKr` 뒤에 두 속성을 넣어 뒤 값이 2씩 밀렸다(#222).
    #[test]
    fn values_follow_the_release_table() {
        assert_eq!(ALL.len(), 194);
        for (name, value) in [
            ("incLUKr", 10),
            ("incAllStat_incMHP", 11),
            ("incAllStat_incMHP_incMMP", 12),
            ("incAllStat_incMHP25", 13),
            ("incAllStat", 15),
            ("incPAD", 25),
            ("incCRD", 51),
            ("incPADr", 100),
        ] {
            assert_eq!(
                GearPropType::parse_exact(name),
                Some(GearPropType(value)),
                "{name}"
            );
        }
    }

    #[test]
    fn names_round_trip() {
        for (name, value) in ALL {
            assert_eq!(GearPropType(*value).name(), Some(*name));
            assert_eq!(GearPropType::parse_exact(name), Some(GearPropType(*value)));
        }
        assert_eq!(GearPropType::NONE.name(), None);
    }
}
