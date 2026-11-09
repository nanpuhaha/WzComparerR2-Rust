//! `MobTooltipRenderer.cs` 의 **텍스트 블록**만 옮긴 것.
//!
//! 원본은 `Render(bool doHighlight, MobElemAttr comparisonTargetElemAttr)` 에서
//! GDI `PrepareText`/`DrawText` 로 줄을 그린다. 여기서는 색/폰트/좌표/비트맵을
//! 제외하고 **그려지는 문자열과 순서**만 만든다.
//!
//! # 순서 (원본 그대로)
//!
//! 1. 제목: `GetMobName(ID) ?? "(null)"`, 그리고 `ID > -1` 이면 `ID.ToString()`
//! 2. 속성 줄:
//!    - `[보스] [언데드] [선제공격] [바디어택] ...` (마지막 공백 제거)
//!    - `생성 N초 후 자동으로 사라짐`
//!    - `레벨: N`
//!    - `HP: ...` — `FinalMaxHP` 가 있으면 `AddCommaSeparators`, 없으면 `MaxHP.ToString("N0")`
//!    - `MP: ...`
//!    - `물리공격력: / 마법공격력:` (항상)
//!    - `물리방어력:/마법방어력:` (`>= 0` 일 때만. 기본값 -1)
//!    - `물리방어율:/마법방어율:` (`>= 0`, `%` 붙음)
//!    - `명중치: / 회피치:`
//!    - `넉백: / 경험치:` (`ToString("N0")`)
//!    - 속성 문자열 (항상, 두 줄)
//!    - `죽을 시 소환: ...` (`Revive` 가 있을 때)
//! 3. 위치 줄: `Etc/MobLocation.img/<id>` 의 자식마다 ` - 이름(맵ID)`
//!
//! # 원본 함정을 그대로 보존한 지점
//!
//! - `FinalMaxHP`/`FinalMaxMP` 는 **문자열**이고, 비어 있지 않으면 그대로
//!   `AddCommaSeparators` 를 탄다. 이 함수는 `^(\d+?)(\d{3})+$` 만 매치하므로
//!   4자리 미만/비숫자는 **그대로** 돌아온다.
//! - `ToString("N0")` 는 현재 문화권의 천 단위 구분자를 쓴다. CLI/테스트는
//!   불변 문화권(쉼표)으로 고정한다.
//! - 속성 문자열은 `얼번불독성암물` + `Environment.NewLine` + 7개 기호다.
//!   macOS 하네스에서는 `\n`.
//! - `Revive` 그룹은 `Dictionary<int,int>` 삽입 순서를 따른다. Rust 는 처음
//!   등장 순서를 유지한다.
//! - `revive` 이름은 `GetMobName` 이 null 이면 `String.Format` 이 빈 문자열로
//!   그린다 (`"(null)"` 이 아니다).
//! - `MobElemAttr` 의 정의되지 않은 값(4 이상)은 `GetElemAttrResistString` 의
//!   switch 에 걸리지 않아 `"  "` (공백 2칸) 이다.
//!
//! `doHighlight` 경로(`SetElemAttrPropBlocks`)는 비교 대상 속성과 색을 요구하는
//! **GDI 강조 전용**이라 옮기지 않았다. 강조는 문자열을 바꾸지 않는다.

use crate::mob::{ElemResistance, Mob, MobElemAttr};

/// `MobTooltipRenderer` 가 그리는 텍스트.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MobTooltip {
    /// `GetMobName(ID) ?? "(null)"`.
    pub name: String,
    /// `ID > -1` 이면 `Some(ID.ToString())`.
    pub id_text: Option<String>,
    /// 속성/스탯 블록 (그리는 순서대로).
    pub blocks: Vec<String>,
    /// `Etc/MobLocation.img` 위치 줄.
    pub locations: Vec<String>,
}

/// 위치 줄의 입력. `raw` 는 노드 이름 그대로, `map_id` 는 `GetValueEx<int>(-1)`.
pub type MobLocationEntry = (String, Option<i32>);

/// `MobTooltipRenderer` 의 텍스트 블록.
///
/// `mob_name` 은 `StringLinker.StringMob` 조회다. 제목과 `revive` 이름 모두
/// 같은 사전을 본다. `map_name` 은 `StringLinker.StringMap` (없으면 `"null"`).
pub fn mob_tooltip(
    mob: &Mob,
    mob_name: &dyn Fn(i32) -> Option<String>,
    locations: &[MobLocationEntry],
    map_name: &dyn Fn(i32) -> Option<String>,
) -> MobTooltip {
    let mut tooltip = MobTooltip {
        name: mob_name(mob.id).unwrap_or_else(|| "(null)".to_string()),
        id_text: (mob.id > -1).then(|| mob.id.to_string()),
        ..MobTooltip::default()
    };

    let mut ext = String::new();
    if mob.boss {
        ext.push_str("[보스] ");
    }
    if mob.undead {
        ext.push_str("[언데드] ");
    }
    if mob.first_attack {
        ext.push_str("[선제공격] ");
    }
    if !mob.body_attack {
        ext.push_str("[바디어택] ");
    }
    if mob.damaged_by_mob {
        ext.push_str("[몬스터의 데미지를 받음] ");
    }
    if mob.invincible {
        ext.push_str("[무적] ");
    }
    if mob.not_attack {
        ext.push_str("[공격하지 않음] ");
    }
    if mob.fixed_damage > 0 {
        ext.push_str(&format!("[{}의 고정 데미지를 받음] ", mob.fixed_damage));
    }
    if ext.len() > 1 {
        // 원본 `sbExt.Remove(sbExt.Length - 1, 1)` — 마지막 공백 하나.
        ext.pop();
        tooltip.blocks.push(ext);
    }

    if mob.remove_after > 0 {
        tooltip
            .blocks
            .push(format!("생성 {}초 후 자동으로 사라짐", mob.remove_after));
    }

    tooltip.blocks.push(format!("레벨: {}", mob.level));

    let hp = match mob.final_max_hp.as_deref() {
        Some(value) if !value.is_empty() => add_comma_separators(value),
        _ => n0(mob.max_hp),
    };
    tooltip.blocks.push(format!("HP: {hp}"));

    let mp = match mob.final_max_mp.as_deref() {
        Some(value) if !value.is_empty() => add_comma_separators(value),
        _ => n0(mob.max_mp),
    };
    tooltip.blocks.push(format!("MP: {mp}"));

    tooltip
        .blocks
        .push(format!("물리공격력: {}", mob.pa_damage));
    tooltip
        .blocks
        .push(format!("마법공격력: {}", mob.ma_damage));

    if mob.pd_damage >= 0 {
        tooltip
            .blocks
            .push(format!("물리방어력: {}", mob.pd_damage));
    }
    if mob.md_damage >= 0 {
        tooltip
            .blocks
            .push(format!("마법방어력: {}", mob.md_damage));
    }
    if mob.pd_rate >= 0 {
        tooltip.blocks.push(format!("물리방어율: {}%", mob.pd_rate));
    }
    if mob.md_rate >= 0 {
        tooltip.blocks.push(format!("마법방어율: {}%", mob.md_rate));
    }

    tooltip.blocks.push(format!("명중치: {}", mob.acc));
    tooltip.blocks.push(format!("회피치: {}", mob.eva));
    tooltip
        .blocks
        .push(format!("넉백: {}", n0(i64::from(mob.pushed))));
    tooltip
        .blocks
        .push(format!("경험치: {}", n0(i64::from(mob.exp))));

    tooltip.blocks.push(elem_attr_string(&mob.elem_attr));

    if !mob.revive.is_empty() {
        let mut order: Vec<i32> = Vec::new();
        let mut counts: Vec<(i32, i32)> = Vec::new();
        for &id in &mob.revive {
            if let Some(index) = order.iter().position(|&seen| seen == id) {
                counts[index].1 += 1;
            } else {
                order.push(id);
                counts.push((id, 1));
            }
        }

        let mut text = String::from("죽을 시 소환: ");
        for (row, (id, count)) in counts.iter().enumerate() {
            if row > 0 {
                text.push('\n');
                text.push_str("       ");
            }
            // `GetMobName` 은 StringLinker 만 본다. null 이면 빈 문자열.
            let mob_name = mob_name(*id).unwrap_or_default();
            text.push_str(&format!("{mob_name}({id:07})"));
            if *count > 1 {
                text.push('*');
                text.push_str(&count.to_string());
            }
        }
        tooltip.blocks.push(text);
    }

    for (raw, map_id) in locations {
        let resolved = map_id
            .map(|id| map_name(id).unwrap_or_else(|| "null".to_string()))
            .unwrap_or_else(|| "null".to_string());
        tooltip.locations.push(format!(" - {resolved}({raw})"));
    }

    tooltip
}

/// `GetElemAttrString` — `얼번불독성암물\n` + 7개 기호.
pub fn elem_attr_string(attr: &MobElemAttr) -> String {
    let mut text = String::from("얼번불독성암물\n");
    for value in [attr.i, attr.l, attr.f, attr.s, attr.h, attr.d, attr.p] {
        text.push_str(elem_resist_string(value));
    }
    text
}

/// `GetElemAttrResistString` — 정의되지 않은 값은 공백 2칸.
pub fn elem_resist_string(code: u8) -> &'static str {
    match ElemResistance::from_code(code) {
        Some(ElemResistance::Immune) => "×",
        Some(ElemResistance::Resist) => "△",
        Some(ElemResistance::Normal) => "○",
        Some(ElemResistance::Weak) => "◎",
        None => "  ",
    }
}

/// `Regex.Replace(number, @"^(\d+?)(\d{3})+$", ...)`.
///
/// 게으른 첫 그룹이라 `len % 3 == 0` 이면 3, 아니면 `len % 3` 자리를 먼저
/// 떼어낸다. 4자리 미만/비숫자는 매치가 없어 입력 그대로다.
pub fn add_comma_separators(number: &str) -> String {
    let bytes = number.as_bytes();
    if bytes.len() < 4 || !bytes.iter().all(u8::is_ascii_digit) {
        return number.to_string();
    }
    let first = if bytes.len().is_multiple_of(3) {
        3
    } else {
        bytes.len() % 3
    };
    let mut out = String::with_capacity(number.len() + number.len() / 3);
    out.push_str(&number[..first]);
    for chunk in number.as_bytes()[first..].chunks(3) {
        out.push(',');
        out.push_str(std::str::from_utf8(chunk).expect("ASCII digits"));
    }
    out
}

/// `int.ToString("N0")` / `long.ToString("N0")` (불변 문화권).
pub fn n0(value: i64) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let first = if digits.len().is_multiple_of(3) {
        3
    } else {
        digits.len() % 3
    };
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if negative {
        out.push('-');
    }
    out.push_str(&digits[..first]);
    for chunk in digits.as_bytes()[first..].chunks(3) {
        out.push(',');
        out.push_str(std::str::from_utf8(chunk).expect("ASCII digits"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comma_separators_match_csharp_regex() {
        assert_eq!(add_comma_separators("123"), "123");
        assert_eq!(add_comma_separators("1234"), "1,234");
        assert_eq!(add_comma_separators("12345"), "12,345");
        assert_eq!(add_comma_separators("123456"), "123,456");
        assert_eq!(add_comma_separators("1234567"), "1,234,567");
        assert_eq!(add_comma_separators("0012345"), "0,012,345");
        assert_eq!(add_comma_separators("12a45"), "12a45");
        assert_eq!(add_comma_separators(""), "");
    }

    #[test]
    fn n0_groups_thousands_for_signed_values() {
        assert_eq!(n0(0), "0");
        assert_eq!(n0(999), "999");
        assert_eq!(n0(1000), "1,000");
        assert_eq!(n0(-1234567), "-1,234,567");
    }

    #[test]
    fn elem_attr_default_is_normal_row() {
        let attr = MobElemAttr::default();
        assert_eq!(elem_attr_string(&attr), "얼번불독성암물\n○○○○○○○");
    }

    #[test]
    fn elem_attr_maps_resistances_and_unknown_codes() {
        let attr = MobElemAttr::parse(Some("I1L2F3S0H2D1P9"));
        assert_eq!(elem_attr_string(&attr), "얼번불독성암물\n×△◎○△×  ");
        assert_eq!(elem_resist_string(9), "  ");
    }
}
