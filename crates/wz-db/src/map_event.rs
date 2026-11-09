//! `MapEvent.cs` — 맵 이벤트 레코드와 `MapEventType` 파싱.
//!
//! `MapData.LoadMapEvents` 가 `effect` 노드마다 `type`/`defaultAnimation`/
//! `changedAnimation`/`tags` 를 읽어 `new MapEvent(...)` 를 만든다. 파싱한
//! 문자열을 `Enum.TryParse<MapEventType>` 으로 해석하고, 실패하면 `Unknown`.
//!
//! # `Enum.TryParse` 의미론
//!
//! 이 부분이 이 파일의 핵심이다. C# 은 단순한 이름 비교가 아니다.
//!
//! - 앞뒤 공백(`char.IsWhiteSpace`)은 무시한다.
//! - 이름은 **대소문자 구분**(`TryParse(value, out result)` 는 `ignoreCase: false`).
//! - 첫 글자가 숫자/`+`/`-` 이면 **정수 파싱 경로**다. `NumberStyles.Integer`
//!   규칙(선행 부호, 앞뒤 공백)이고 범위를 벗어나면 `false`.
//! - 그 외에는 쉼표로 나눈 각 조각을 **이름으로만** 해석하고 비트 OR 한다.
//!   `[Flags]` 가 없어도 OR 한다. 실측(.NET 10, 하네스 `map_event` 절):
//!   `"Unknown,SetAnimationOnceAndReturn"` → `1`, `"Unknown,2"` → **실패**,
//!   `"0,1"`/`"1,2"` → **실패**(첫 글자가 숫자라 정수 경로로 빠지고 전체가
//!   정수가 아니므로 실패). 즉 쉼표 목록에 숫자를 섞을 수 없다.
//! - 정수 경로/조합 결과는 **열거형에 없는 값도 그대로** 받는다. C# 필드는
//!   `int` 이므로 `Type = (MapEventType)3` 이 유효한 상태다. 그래서 Rust 에서도
//!   `enum` 이 아니라 값을 감싼 [`MapEventType`] 으로 둔다.
//!
//! 이 모든 경계는 C# 하네스(`mapmisc` 의 `map_event` 절)가 실제
//! `new MapEvent(...)` 를 실행한 결과와 대조한다.

use crate::dotnet_text::int_try_parse;

/// C# `MapEventType` 값. 0/1 만 이름이 있고 나머지는 정의되지 않은 값이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord, Hash)]
pub struct MapEventType(pub i32);

impl MapEventType {
    pub const UNKNOWN: Self = Self(0);
    pub const SET_ANIMATION_ONCE_AND_RETURN: Self = Self(1);

    /// 이름 표 (C# `Enum.GetNames` 순서).
    pub const NAMES: [(&'static str, i32); 2] = [("Unknown", 0), ("SetAnimationOnceAndReturn", 1)];

    pub fn value(self) -> i32 {
        self.0
    }

    /// 값에 대응하는 이름. 정의되지 않은 값이면 `None`.
    pub fn name(self) -> Option<&'static str> {
        Self::NAMES
            .iter()
            .find(|(_, value)| *value == self.0)
            .map(|(name, _)| *name)
    }
}

/// `Enum.TryParse<MapEventType>` — 실패하면 `None`.
pub fn try_parse_map_event_type(text: &str) -> Option<MapEventType> {
    let trimmed = text.trim_matches(crate::dotnet_text::csharp_is_whitespace);
    if trimmed.is_empty() {
        return None;
    }

    let bytes = trimmed.as_bytes();
    let looks_numeric = bytes[0].is_ascii_digit() || bytes[0] == b'-' || bytes[0] == b'+';
    if looks_numeric {
        // 정수 경로: 문자열 전체가 정수여야 한다 (쉼표 불가).
        return int_try_parse(trimmed).map(MapEventType);
    }

    // 이름 경로: 쉼표로 나눈 각 조각은 **이름이어야 한다** (숫자 불가).
    let mut combined: i32 = 0;
    for part in trimmed.split(',') {
        let part = part.trim_matches(crate::dotnet_text::csharp_is_whitespace);
        if part.is_empty() {
            return None;
        }
        let (_, value) = MapEventType::NAMES.iter().find(|(name, _)| *name == part)?;
        combined |= *value;
    }
    Some(MapEventType(combined))
}

/// `Enum.TryParse` 실패 시 `Unknown` — `MapEvent` 생성자 동작.
pub fn parse_map_event_type(text: Option<&str>) -> MapEventType {
    text.and_then(try_parse_map_event_type)
        .unwrap_or(MapEventType::UNKNOWN)
}

/// `MapEvent` — WZ `effect/{index}` 한 노드의 값.
///
/// `Option<String>` 은 C# `GetValueEx<string>(null)` 의 null 대응.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapEventRecord {
    pub index: String,
    pub event_type: MapEventType,
    pub default_animation: Option<String>,
    pub changed_animation: Option<String>,
    pub tags: Option<String>,
}

impl MapEventRecord {
    /// `new MapEvent(index, type, defaultAnimation, changedAnimation, tags)`.
    pub fn new(
        index: &str,
        event_type: Option<&str>,
        default_animation: Option<&str>,
        changed_animation: Option<&str>,
        tags: Option<&str>,
    ) -> Self {
        Self {
            index: index.to_string(),
            event_type: parse_map_event_type(event_type),
            default_animation: default_animation.map(str::to_string),
            changed_animation: changed_animation.map(str::to_string),
            tags: tags.map(str::to_string),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_case_sensitive() {
        assert_eq!(parse_map_event_type(Some("Unknown")), MapEventType::UNKNOWN);
        assert_eq!(
            parse_map_event_type(Some("SetAnimationOnceAndReturn")),
            MapEventType::SET_ANIMATION_ONCE_AND_RETURN
        );
        // 소문자/대문자 변형은 이름이 아니다 (C# TryParse 기본값은 ignoreCase:false).
        assert_eq!(parse_map_event_type(Some("unknown")), MapEventType::UNKNOWN);
        assert_eq!(
            parse_map_event_type(Some("setanimationonceandreturn")),
            MapEventType::UNKNOWN
        );
        assert_eq!(try_parse_map_event_type("setanimationonceandreturn"), None);
        // 공백은 다듬는다.
        assert_eq!(
            try_parse_map_event_type("  SetAnimationOnceAndReturn \t"),
            Some(MapEventType::SET_ANIMATION_ONCE_AND_RETURN)
        );
    }

    #[test]
    fn numeric_values_are_accepted_even_if_undefined() {
        assert_eq!(try_parse_map_event_type("0"), Some(MapEventType(0)));
        assert_eq!(try_parse_map_event_type("1"), Some(MapEventType(1)));
        assert_eq!(try_parse_map_event_type("01"), Some(MapEventType(1)));
        assert_eq!(try_parse_map_event_type("+1"), Some(MapEventType(1)));
        assert_eq!(try_parse_map_event_type(" 1 "), Some(MapEventType(1)));
        assert_eq!(try_parse_map_event_type("-1"), Some(MapEventType(-1)));
        assert_eq!(try_parse_map_event_type("3"), Some(MapEventType(3)));
        // 이름이 없는 값 → `name()` 은 None.
        assert_eq!(try_parse_map_event_type("3").unwrap().name(), None);
        // 정수지만 범위 밖/형식 위반.
        assert_eq!(try_parse_map_event_type("2147483648"), None);
        assert_eq!(try_parse_map_event_type("1.0"), None);
        assert_eq!(try_parse_map_event_type("0x1"), None);
        assert_eq!(try_parse_map_event_type(""), None);
        assert_eq!(try_parse_map_event_type("   "), None);
    }

    #[test]
    fn comma_separated_values_are_ored() {
        // 숫자로 시작하면 정수 경로이고 전체가 정수여야 한다 → 실패.
        assert_eq!(try_parse_map_event_type("0,1"), None);
        assert_eq!(try_parse_map_event_type("1,2"), None);
        assert_eq!(
            try_parse_map_event_type("Unknown,SetAnimationOnceAndReturn"),
            Some(MapEventType(1))
        );
        // 이름 경로에서 숫자 조각/공백 포함 숫자는 실패 (.NET 실측).
        assert_eq!(try_parse_map_event_type("Unknown,2"), None);
        assert_eq!(
            try_parse_map_event_type("SetAnimationOnceAndReturn , 0"),
            None
        );
        // 빈 조각/잘못된 이름은 실패.
        assert_eq!(try_parse_map_event_type("1,"), None);
        assert_eq!(try_parse_map_event_type(",1"), None);
        assert_eq!(try_parse_map_event_type("1,,2"), None);
        assert_eq!(try_parse_map_event_type("Unknown,Nope"), None);
        // 같은 이름 반복은 OR 이라 값이 그대로.
        assert_eq!(
            try_parse_map_event_type("SetAnimationOnceAndReturn,SetAnimationOnceAndReturn"),
            Some(MapEventType(1))
        );
    }

    #[test]
    fn missing_type_becomes_unknown() {
        assert_eq!(parse_map_event_type(None), MapEventType::UNKNOWN);
        assert_eq!(parse_map_event_type(Some("Nope")), MapEventType::UNKNOWN);
    }

    #[test]
    fn record_copies_all_fields() {
        let record = MapEventRecord::new(
            "01",
            Some("SetAnimationOnceAndReturn"),
            Some("default"),
            Some("changed"),
            Some("tag1,tag2"),
        );
        assert_eq!(record.index, "01");
        assert_eq!(
            record.event_type,
            MapEventType::SET_ANIMATION_ONCE_AND_RETURN
        );
        assert_eq!(record.default_animation.as_deref(), Some("default"));
        assert_eq!(record.changed_animation.as_deref(), Some("changed"));
        assert_eq!(record.tags.as_deref(), Some("tag1,tag2"));

        let empty = MapEventRecord::new("02", None, None, None, None);
        assert_eq!(empty.event_type, MapEventType::UNKNOWN);
        assert_eq!(empty.default_animation, None);
    }
}
