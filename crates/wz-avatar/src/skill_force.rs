//! `Skill.cs:331-360` 의 **forceCon 아이콘 오버레이** 경로/존재 판정.
//!
//! 원본은 `Skill.CreateFromNode` 마지막에서 다음을 한다.
//!
//! ```text
//! if ((common.ContainsKey("forceCon") ||
//!      (levelCommon.Count > 0 && levelCommon[0].ContainsKey("forceCon")))
//!     && skill.Hyper == HyperSkillType.None)
//! {
//!     if (SkillID / 10000 is 3001, 3100, 3110, 3111 or 3112)
//!         forceNode = FindNode($"UI\\UIWindow2.img\\Skill\\main\\Force\\{(Int32.Parse(common["forceCon"]) - 1) / 30}");
//!     else if (SkillID / 10000 / 1000 == 10)
//!         forceNode = FindNode($"UI\\UIWindow2.img\\SkillZero\\main\\Alpha\\{SkillID / 1000 % 10}");
//!
//!     if (forceNode != null)
//!         // force 이미지를 icon/iconMouseOver/iconDisabled 위에 GDI 로 그린다.
//! }
//! ```
//!
//! macOS 에서는 GDI 합성을 할 수 없으므로 **경로 문자열과 존재 여부만** 남긴다.
//! 픽셀 합성은 `docs/parity-inventory.md` 에 의도된 차이로 기록한다.
//!
//! # 원본 함정을 그대로 보존한 지점
//!
//! - 조건은 `levelCommon[0]` 만 본다. `level` 2 이상에만 `forceCon` 이 있으면
//!   오버레이가 없다.
//! - 그런데 경로 계산은 **`common["forceCon"]` 만** 읽는다. `levelCommon` 에만
//!   값이 있으면 C# 은 `KeyNotFoundException` 으로 죽는다. 이 모듈은 그 경우를
//!   [`ForceOverlayOutcome::LevelCommonOnly`] 로 드러낸다 (조용히 `None` 이 아님).
//! - `Int32.Parse` 는 앞뒤 공백/부호를 허용하고, 실패하면 `FormatException`.
//! - id 그룹에 해당하지 않으면 `forceCon` 이 있어도 경로를 만들지 않는다.
//!   이때는 `levelCommon` 만 있는 경우에도 예외가 나지 않는다 (parse 전에 분기).
//! - C# 정수 나눗셈은 0 방향 절단이다. Rust `i32` 나눗셈도 같다.

use crate::chara_node::WzLookup;
use crate::skill::{HyperSkillType, Skill};

/// `UI\UIWindow2.img\Skill\main\Force`.
pub const FORCE_ROOT: &str = "UI\\UIWindow2.img\\Skill\\main\\Force";
/// `UI\UIWindow2.img\SkillZero\main\Alpha`.
pub const SKILL_ZERO_ROOT: &str = "UI\\UIWindow2.img\\SkillZero\\main\\Alpha";

/// forceCon 값이 어느 사전에서 발견됐는지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForceConSource<'a> {
    /// `common`/`levelCommon[0]` 어디에도 없다.
    Absent,
    /// `common["forceCon"]` — 원본이 실제로 읽는 곳.
    Common(&'a str),
    /// `levelCommon[0]["forceCon"]` 에만 있다. 원본은 조건만 통과하고
    /// 경로 계산에서 `common` 을 읽다가 `KeyNotFoundException`.
    LevelCommonOnly(&'a str),
}

/// `Force` / `SkillZero` 오버레이 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForceOverlayKind {
    /// `UI\UIWindow2.img\Skill\main\Force\<n>`.
    Force,
    /// `UI\UIWindow2.img\SkillZero\main\Alpha\<n>`.
    SkillZero,
}

impl ForceOverlayKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Force => "Force",
            Self::SkillZero => "SkillZero",
        }
    }
}

/// 계산된 오버레이 경로.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForceOverlay {
    pub kind: ForceOverlayKind,
    /// `Force` 는 `(forceCon - 1) / 30`, `SkillZero` 는 `SkillID / 1000 % 10`.
    pub index: i32,
    /// 원본 `string.Format` 과 같은 역슬래시 경로.
    pub path: String,
}

/// `forceCon` 오버레이 분기 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForceOverlayOutcome {
    /// `forceCon` 이 없거나 `Hyper != None`.
    NotApplicable,
    /// `forceCon` 은 있지만 이 스킬 ID 는 두 그룹에 속하지 않는다.
    NoPath,
    /// 경로가 계산됐다. 존재 여부는 [`force_icon_exists`] 로 확인한다.
    Ready(ForceOverlay),
    /// `common` 에 없고 `levelCommon[0]` 에만 있어 원본이 던진다.
    LevelCommonOnly(String),
    /// `common["forceCon"]` 이 `Int32.Parse` 로 읽히지 않는다.
    InvalidNumber(String),
}

/// `common["forceCon"]` 우선, 없으면 `levelCommon[0]["forceCon"]`.
pub fn force_con_source(skill: &Skill) -> ForceConSource<'_> {
    if let Some(value) = skill.common.get("forceCon") {
        return ForceConSource::Common(value);
    }
    if let Some(first) = skill.level_common.first() {
        if let Some(value) = first.get("forceCon") {
            return ForceConSource::LevelCommonOnly(value);
        }
    }
    ForceConSource::Absent
}

/// `Int32.Parse` 의 정수 부분집합 — 앞뒤 공백과 부호를 허용한다.
///
/// `NumberStyles.Integer` 는 자릿수 구분자/소수점을 허용하지 않으므로
/// [`str::trim`] + `i32::from_str` 이 같은 결과를 낸다. 범위를 넘으면
/// `OverflowException` 인데, 여기서는 [`ForceOverlayOutcome::InvalidNumber`] 로
/// 합친다 (둘 다 원본에서는 예외).
fn parse_force_con(value: &str) -> Option<i32> {
    value.trim().parse::<i32>().ok()
}

/// `Skill.CreateFromNode` 의 forceCon 블록을 값으로 재현한다.
pub fn force_overlay_outcome(skill: &Skill) -> ForceOverlayOutcome {
    if skill.hyper() != Some(HyperSkillType::None) {
        return ForceOverlayOutcome::NotApplicable;
    }

    let source = force_con_source(skill);
    if matches!(source, ForceConSource::Absent) {
        return ForceOverlayOutcome::NotApplicable;
    }

    let id = skill.skill_id;
    let kind = if matches!(id / 10000, 3001 | 3100 | 3110 | 3111 | 3112) {
        Some(ForceOverlayKind::Force)
    } else if id / 10000 / 1000 == 10 {
        Some(ForceOverlayKind::SkillZero)
    } else {
        None
    };

    let Some(kind) = kind else {
        return ForceOverlayOutcome::NoPath;
    };

    let text = match source {
        ForceConSource::Absent => unreachable!("위에서 걸러진다"),
        ForceConSource::Common(value) => value,
        ForceConSource::LevelCommonOnly(value) => {
            return ForceOverlayOutcome::LevelCommonOnly(value.to_string());
        }
    };

    let Some(force_con) = parse_force_con(text) else {
        return ForceOverlayOutcome::InvalidNumber(text.to_string());
    };

    let (index, path) = match kind {
        ForceOverlayKind::Force => {
            let index = (force_con - 1) / 30;
            (index, format!("{FORCE_ROOT}\\{index}"))
        }
        ForceOverlayKind::SkillZero => {
            let index = id / 1000 % 10;
            (index, format!("{SKILL_ZERO_ROOT}\\{index}"))
        }
    };

    ForceOverlayOutcome::Ready(ForceOverlay { kind, index, path })
}

/// 경로가 계산되면 [`ForceOverlay`], 아니면 `None`.
pub fn force_overlay(skill: &Skill) -> Option<ForceOverlay> {
    match force_overlay_outcome(skill) {
        ForceOverlayOutcome::Ready(overlay) => Some(overlay),
        _ => None,
    }
}

/// `FindNode(path) != null` — 실제 WZ 에 그 노드가 있는지.
pub fn force_icon_exists(overlay: &ForceOverlay, lookup: &dyn WzLookup) -> bool {
    lookup.find_node(&overlay.path).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn skill(id: i32) -> Skill {
        Skill {
            skill_id: id,
            hyper_value: 0,
            ..Skill::default()
        }
    }

    fn with_common(mut skill: Skill, value: &str) -> Skill {
        skill
            .common
            .insert("forceCon".to_string(), value.to_string());
        skill
    }

    fn with_level(mut skill: Skill, value: &str) -> Skill {
        let mut level = BTreeMap::new();
        level.insert("forceCon".to_string(), value.to_string());
        skill.level_common.push(level);
        skill
    }

    #[test]
    fn force_path_uses_common_con_minus_one_over_thirty() {
        let skill = with_common(skill(31_000_000), "61");
        assert_eq!(
            force_overlay(&skill),
            Some(ForceOverlay {
                kind: ForceOverlayKind::Force,
                index: 2,
                path: "UI\\UIWindow2.img\\Skill\\main\\Force\\2".to_string(),
            })
        );
    }

    #[test]
    fn skill_zero_path_uses_id_digit() {
        // SkillID / 10000 / 1000 == 10 이려면 9자리 id 여야 한다.
        let skill = with_common(skill(101_002_000), "999");
        assert_eq!(
            force_overlay(&skill),
            Some(ForceOverlay {
                kind: ForceOverlayKind::SkillZero,
                index: 2,
                path: "UI\\UIWindow2.img\\SkillZero\\main\\Alpha\\2".to_string(),
            })
        );
    }

    #[test]
    fn level_common_only_is_reported_not_silently_dropped() {
        let skill = with_level(skill(31_000_000), "31");
        assert_eq!(
            force_overlay_outcome(&skill),
            ForceOverlayOutcome::LevelCommonOnly("31".to_string())
        );
    }

    #[test]
    fn level_common_only_without_path_group_does_not_throw() {
        let skill = with_level(skill(1_001_005), "31");
        assert_eq!(force_overlay_outcome(&skill), ForceOverlayOutcome::NoPath);
    }

    #[test]
    fn hyper_skill_skips_overlay() {
        let mut skill = with_common(skill(31_000_000), "61");
        skill.hyper_value = 1;
        assert_eq!(
            force_overlay_outcome(&skill),
            ForceOverlayOutcome::NotApplicable
        );
    }

    #[test]
    fn id_outside_groups_has_no_path() {
        let skill = with_common(skill(1_001_005), "61");
        assert_eq!(force_overlay_outcome(&skill), ForceOverlayOutcome::NoPath);
    }

    #[test]
    fn invalid_number_is_reported() {
        let skill = with_common(skill(31_000_000), "abc");
        assert_eq!(
            force_overlay_outcome(&skill),
            ForceOverlayOutcome::InvalidNumber("abc".to_string())
        );
    }

    #[test]
    fn negative_division_truncates_toward_zero() {
        let skill = with_common(skill(31_000_000), "0");
        // (0 - 1) / 30 == 0 in C# (and Rust).
        assert_eq!(force_overlay(&skill).map(|o| o.index), Some(0));
    }

    #[test]
    fn parse_allows_surrounding_whitespace_and_sign() {
        assert_eq!(parse_force_con(" 61 "), Some(61));
        assert_eq!(parse_force_con("+61"), Some(61));
        assert_eq!(parse_force_con("-1"), Some(-1));
        assert_eq!(parse_force_con("1,000"), None);
    }
}
