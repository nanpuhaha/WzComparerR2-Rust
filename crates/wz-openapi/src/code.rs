//! AvatarForm 이 `LoadCode` 에 넘기는 아바타 코드(#112).
//!
//! - [`equip_avatar_codes`]: `Type2`(장비창 기준) 코드. 이름→ID 는 호출자가 String WZ 로 찾는다.
//! - [`parse_load_code`]: `LoadCode` 의 정규식 해석. CLI 는 코드를 그대로 찍고, GUI 아바타 창은
//!   이 결과로 파츠를 고른다.

use crate::equipment::LoadedAvatarData;
use std::collections::BTreeMap;

/// `AvatarCanvas.HairColor` (`wz_db::cosmetic_eulo::HAIR_COLORS` 와 같다).
pub const HAIR_COLORS: [&str; 8] = [
    "검은색",
    "빨간색",
    "주황색",
    "노란색",
    "초록색",
    "파란색",
    "보라색",
    "갈색",
];

/// `AvatarCanvas.FaceColor`.
pub const FACE_COLORS: [&str; 8] = [
    "검은색",
    "파란색",
    "빨간색",
    "초록색",
    "갈색",
    "에메랄드",
    "보라색",
    "자수정",
];

/// C# `Array.IndexOf` — 없으면 -1.
fn index_of(table: &[&str; 8], name: &str) -> i32 {
    table
        .iter()
        .position(|c| *c == name)
        .map_or(-1, |i| i as i32)
}

/// C# `s.Remove(at, 1).Insert(at, value)` (ASCII 숫자 ID 에만 쓴다).
fn replace_digit(id: &str, at: usize, value: i32) -> String {
    format!("{}{}{}", &id[..at], value, &id[at + 1..])
}

/// AvatarForm `Type2`(장비창 기준)가 `LoadCode` 에 넘기는 코드들.
///
/// `find(name, gender)` 는 AvatarForm `FindIDFromString` 이다(못 찾으면 빈 문자열). 첫 코드는
/// 피부·얼굴·헤어(모드 0), 뒤는 비어 있지 않은 장비·캐시·프리셋 목록(모드 1)이다.
///
/// # Errors
///
/// 피부를 찾지 못하면 원본과 같은 안내 문장.
pub fn equip_avatar_codes(
    loaded: &LoadedAvatarData,
    find: impl Fn(&str, i32) -> String,
) -> Result<Vec<String>, String> {
    let info =
        |map: &BTreeMap<String, String>, key: &str| map.get(key).cloned().unwrap_or_default();
    let skin = find(&info(&loaded.skin_info, "SkinName"), 2);
    let mut face = find(&info(&loaded.face_info, "FaceName"), loaded.gender);
    let mut hair = find(&info(&loaded.hair_info, "HairName"), loaded.gender);
    if skin.is_empty() {
        return Err("캐릭터를 접속해서 갱신해주세요.".into());
    }
    if face.len() == 5 && face.is_ascii() {
        face = replace_digit(
            &face,
            2,
            index_of(&FACE_COLORS, &info(&loaded.face_info, "BaseColor")),
        );
    }
    if hair.len() == 5 && hair.is_ascii() {
        hair = replace_digit(
            &hair,
            4,
            index_of(&HAIR_COLORS, &info(&loaded.hair_info, "BaseColor")),
        );
    }
    let mix = |table: &[&str; 8], map: &BTreeMap<String, String>| {
        let color = info(map, "MixColor");
        if color.is_empty() {
            String::new()
        } else {
            format!("+{}*{}", index_of(table, &color), info(map, "MixRate"))
        }
    };
    let mut codes = vec![format!(
        "{skin},{face}{},{hair}{}",
        mix(&FACE_COLORS, &loaded.face_info),
        mix(&HAIR_COLORS, &loaded.hair_info)
    )];
    for list in [
        &loaded.item_list,
        &loaded.cash_base_item_list,
        &loaded.cash_preset_item_list,
    ] {
        if !list.is_empty() {
            codes.push(list.join(","));
        }
    }
    Ok(codes)
}

/// `LoadCode` 정규식이 잡은 한 조각.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeToken {
    /// `s?<id>[+<색>*<비율>][+<프리즘>]{0,2}`.
    Gear {
        /// `Int32.TryParse` 가 실패하면(범위 밖) `None`. 원본은 그 조각을 건너뛴다.
        id: Option<i32>,
        /// `s` 로 시작(스킬 탈것 후보).
        skill: bool,
        /// 믹스 색(0~8)과 비율(0~99).
        mix: Option<(i32, i32)>,
        /// `+3h10s100v100` 같은 프리즘 0~2개, 원문 그대로.
        prism: String,
    },
    /// `co<n>x<x>y<y>` 사용자 원점.
    CustomOrigin { index: i32, x: i32, y: i32 },
}

fn digits(b: &[u8], at: usize) -> usize {
    b[at..].iter().take_while(|c| c.is_ascii_digit()).count()
}

/// 앞읽기 `(?=[,\s]|$)`.
fn boundary(s: &str, at: usize) -> bool {
    s[at..]
        .chars()
        .next()
        .is_none_or(|c| c == ',' || c.is_whitespace())
}

/// `\+\d+h\d+s\d+v\d+(?:PB)?` 한 번. 끝 위치.
fn prism_at(b: &[u8], at: usize) -> Option<usize> {
    let mut i = at;
    if b.get(i) != Some(&b'+') {
        return None;
    }
    i += 1;
    for sep in *b"hsv" {
        let n = digits(b, i);
        if n == 0 || b.get(i + n) != Some(&sep) {
            return None;
        }
        i += n + 1;
    }
    let n = digits(b, i);
    if n == 0 {
        return None;
    }
    i += n;
    if b[i..].starts_with(b"PB") {
        i += 2;
    }
    Some(i)
}

/// 첫 갈래 `s?(?<id>\d+)(?<mix>…)?(?<prism>…{0,2})`. 이 문법은 되돌아가도 다른 답이 없어서
/// 욕심껏 읽고 앞읽기만 본다.
fn gear_at(s: &str, at: usize) -> Option<(usize, CodeToken)> {
    let b = s.as_bytes();
    let mut i = at;
    let skill = b.get(i) == Some(&b's');
    if skill {
        i += 1;
    }
    let n = digits(b, i);
    if n == 0 {
        return None;
    }
    let id = s[i..i + n].parse::<i32>().ok();
    i += n;
    let mut mix = None;
    if b.get(i) == Some(&b'+')
        && b.get(i + 1).is_some_and(|c| (b'0'..=b'8').contains(c))
        && b.get(i + 2) == Some(&b'*')
    {
        let rate_len = digits(b, i + 3).min(2);
        if rate_len > 0 {
            let color = i32::from(b[i + 1] - b'0');
            let rate = s[i + 3..i + 3 + rate_len].parse::<i32>().ok()?;
            mix = Some((color, rate));
            i += 3 + rate_len;
        }
    }
    let prism_start = i;
    for _ in 0..2 {
        match prism_at(b, i) {
            Some(end) => i = end,
            None => break,
        }
    }
    let prism = s[prism_start..i].to_string();
    boundary(s, i).then_some((
        i,
        CodeToken::Gear {
            id,
            skill,
            mix,
            prism,
        },
    ))
}

/// `-?\d+` 를 읽는다.
fn signed_at(s: &str, at: usize) -> Option<(usize, i32)> {
    let b = s.as_bytes();
    let neg = usize::from(b.get(at) == Some(&b'-'));
    let n = digits(b, at + neg);
    if n == 0 {
        return None;
    }
    let end = at + neg + n;
    Some((end, s[at..end].parse::<i32>().ok()?))
}

/// 둘째 갈래 `co(?<coID>\d+)x(?<coX>-?\d+)y(?<coY>-?\d+)`.
fn origin_at(s: &str, at: usize) -> Option<(usize, CodeToken)> {
    let b = s.as_bytes();
    if !b[at..].starts_with(b"co") {
        return None;
    }
    let i = at + 2;
    let n = digits(b, i);
    if n == 0 || b.get(i + n) != Some(&b'x') {
        return None;
    }
    let index = s[i..i + n].parse::<i32>().ok()?;
    let (i, x) = signed_at(s, i + n + 1)?;
    if b.get(i) != Some(&b'y') {
        return None;
    }
    let (i, y) = signed_at(s, i + 1)?;
    boundary(s, i).then_some((i, CodeToken::CustomOrigin { index, x, y }))
}

/// `+<색>h<색조>s<채도>v<명도>[PB]` 프리즘 한 개(AvatarForm `LoadCode_ApplyPrism`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrismCode {
    pub color_type: i32,
    pub hue: i32,
    pub saturation: i32,
    pub brightness: i32,
    /// `PB` — 순수 검정도 바꾼다.
    pub pure_black: bool,
}

/// [`CodeToken::Gear::prism`] 원문을 나눈다. 첫째는 기본 프리즘, 둘째는 무기 이펙트 프리즘.
/// 원본처럼 숫자가 `int` 범위를 넘는 조각은 건너뛴다.
#[must_use]
pub fn parse_prisms(prism: &str) -> Vec<PrismCode> {
    let b = prism.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(end) = prism_at(b, at) {
        let body = &prism[at + 1..end];
        let pure_black = body.ends_with("PB");
        let body = body.trim_end_matches("PB");
        let nums: Vec<Option<i32>> = body
            .split(['h', 's', 'v'])
            .map(|n| n.parse::<i32>().ok())
            .collect();
        if let [Some(color_type), Some(hue), Some(saturation), Some(brightness)] = nums[..] {
            out.push(PrismCode {
                color_type,
                hue,
                saturation,
                brightness,
                pure_black,
            });
        }
        at = end;
    }
    out
}

/// AvatarForm `LoadCode` 의 `Regex.Matches` — 앞에서부터 겹치지 않게 찾는다.
///
/// 원본처럼 조각 시작을 가리지 않는다: `170-10-1` 에서는 끝의 `1` 만 잡힌다.
#[must_use]
pub fn parse_load_code(code: &str) -> Vec<CodeToken> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < code.len() {
        if let Some((end, token)) = gear_at(code, at).or_else(|| origin_at(code, at)) {
            tokens.push(token);
            at = end;
        } else {
            at += code[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gear(id: i32) -> CodeToken {
        CodeToken::Gear {
            id: Some(id),
            skill: false,
            mix: None,
            prism: String::new(),
        }
    }

    fn finder(rows: &'static [(&'static str, &'static str)]) -> impl Fn(&str, i32) -> String {
        move |name, _| {
            rows.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, id)| (*id).to_string())
                .unwrap_or_default()
        }
    }

    #[test]
    fn type2_needs_a_known_skin() {
        let loaded = LoadedAvatarData::default();
        assert_eq!(
            equip_avatar_codes(&loaded, finder(&[])).unwrap_err(),
            "캐릭터를 접속해서 갱신해주세요."
        );
    }

    #[test]
    fn unknown_colour_inserts_minus_one_like_array_index_of() {
        let mut loaded = LoadedAvatarData {
            gender: 1,
            ..Default::default()
        };
        loaded.skin_info.insert("SkinName".into(), "피부".into());
        loaded.face_info.insert("FaceName".into(), "얼굴".into());
        loaded.face_info.insert("BaseColor".into(), "없는색".into());
        loaded.face_info.insert("MixColor".into(), "자수정".into());
        loaded.face_info.insert("MixRate".into(), "50".into());
        let codes =
            equip_avatar_codes(&loaded, finder(&[("피부", "2000"), ("얼굴", "21041")])).unwrap();
        // 얼굴 셋째 자리가 "-1" 로 바뀌고, 믹스 자수정은 FaceColor 7. 헤어는 찾지 못해 빈칸.
        assert_eq!(codes, vec!["2000,21-141+7*50,".to_string()]);
    }

    #[test]
    fn parses_mix_prism_skill_and_origin() {
        let tokens = parse_load_code(
            "2000, 12000, 21041+3*50, s80001000, 1002140+3h10s100v100+0h0s100v100PB, co2x-5y7",
        );
        assert_eq!(
            tokens,
            vec![
                gear(2000),
                gear(12000),
                CodeToken::Gear {
                    id: Some(21041),
                    skill: false,
                    mix: Some((3, 50)),
                    prism: String::new(),
                },
                CodeToken::Gear {
                    id: Some(80001000),
                    skill: true,
                    mix: None,
                    prism: String::new(),
                },
                CodeToken::Gear {
                    id: Some(1002140),
                    skill: false,
                    mix: None,
                    prism: "+3h10s100v100+0h0s100v100PB".into(),
                },
                CodeToken::CustomOrigin {
                    index: 2,
                    x: -5,
                    y: 7
                },
            ]
        );
    }

    #[test]
    fn matches_anywhere_like_regex_matches() {
        // 앞읽기를 못 채우는 조각은 건너뛰고, 그 안의 뒷부분이 맞으면 잡힌다.
        assert_eq!(parse_load_code("170-10-1,"), vec![gear(1)]);
        assert_eq!(parse_load_code("-1,-1"), vec![gear(1), gear(1)]);
        assert_eq!(parse_load_code("abc"), vec![]);
        // 믹스 색은 0~8 만: 9 는 믹스가 아니어서 앞읽기에 걸린다. 뒤의 9*50 은 \d+ 뒤가 `*` 라 실패,
        // 50 만 잡힌다.
        assert_eq!(parse_load_code("30000+9*50"), vec![gear(50)]);
        // 비율은 두 자리까지: 세 자리면 앞 조각이 실패하고 마지막 숫자들이 잡힌다.
        assert_eq!(parse_load_code("30000+1*100"), vec![gear(100)]);
    }

    #[test]
    fn out_of_range_id_is_kept_as_none() {
        assert_eq!(
            parse_load_code("99999999999"),
            vec![CodeToken::Gear {
                id: None,
                skill: false,
                mix: None,
                prism: String::new()
            }]
        );
    }

    #[test]
    fn look_avatar_code_round_trips_through_the_parser() {
        let code = "2000, 12000+0h0s100v100, 21041+1*50, 30020, 1002140,";
        let ids: Vec<i32> = parse_load_code(code)
            .into_iter()
            .filter_map(|t| match t {
                CodeToken::Gear { id, .. } => id,
                CodeToken::CustomOrigin { .. } => None,
            })
            .collect();
        assert_eq!(ids, vec![2000, 12000, 21041, 30020, 1002140]);
    }

    #[test]
    fn prisms_split_default_and_weapon_effect() {
        assert_eq!(
            parse_prisms("+3h10s100v100+0h0s100v120PB"),
            vec![
                PrismCode {
                    color_type: 3,
                    hue: 10,
                    saturation: 100,
                    brightness: 100,
                    pure_black: false
                },
                PrismCode {
                    color_type: 0,
                    hue: 0,
                    saturation: 100,
                    brightness: 120,
                    pure_black: true
                },
            ]
        );
        assert!(parse_prisms("").is_empty());
        assert!(parse_prisms("+99999999999h0s1v1").is_empty());
    }
}
