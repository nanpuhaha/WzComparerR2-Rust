//! .NET 문자열/숫자 파싱 의미론 (`System.Int32.TryParse`, `char.IsWhiteSpace`,
//! `String.Split`).
//!
//! `MapRender` 의 채팅 명령 경로는 문자열을 **.NET 기본 규칙**으로만 자른다.
//! 따옴표/이스케이프 처리는 원본에 없다 (`FrmMapRender2.cs:692` 의
//! `command.Split((char[])null, StringSplitOptions.RemoveEmptyEntries)`).
//! 그래서 여기서 재현해야 하는 것은 셸 파서가 아니라 .NET 런타임의 규칙이다.
//!
//! - [`csharp_is_whitespace`] — `char.IsWhiteSpace` (Unicode White_Space 집합).
//! - [`split_whitespace_csharp`] — 구분자 `null` + `RemoveEmptyEntries`.
//! - [`int_try_parse`] — `int.TryParse(string, out int)`,
//!   `NumberStyles.Integer` (= 앞뒤 공백/선행 부호만 허용. 천 단위 구분자·소수점·
//!   후행 부호는 불허, 32비트 범위를 벗어나면 `false`).
//! - [`to_lower_invariant`] — `string.ToLower()` 의 명령 디스패치 용도.
//!
//! # 원본에서 고치는 것
//!
//! `string.ToLower()` 는 **현재 문화권**을 쓴다. 터키어 문화권에서는 `I` 가
//! `ı` 로 내려가 `/SKILL` 이 `/skıll` 이 된다. 명령 이름은 ASCII 이므로
//! 여기서는 문화권 무관 소문자화를 쓰고, 이 차이를 문서화한다.

/// `char.IsWhiteSpace` — 유니코드 White_Space 집합.
///
/// .NET (Core) 과 Rust `char::is_whitespace` 는 같은 집합을 쓴다.
/// `U+001C..U+001F` 는 .NET Framework 1.x 에서만 공백이었고 현대 .NET 은 아니다.
pub fn csharp_is_whitespace(c: char) -> bool {
    c.is_whitespace()
}

/// `String.Split((char[])null, StringSplitOptions.RemoveEmptyEntries)`.
pub fn split_whitespace_csharp(s: &str) -> Vec<String> {
    s.split(csharp_is_whitespace)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

/// `int.TryParse(s, out int)` — `NumberStyles.Integer`, 불변 문화권 가정.
pub fn int_try_parse(s: &str) -> Option<i32> {
    let trimmed = s.trim_matches(csharp_is_whitespace);
    let bytes = trimmed.as_bytes();
    let (negative, digits) = match bytes.first() {
        None => return None,
        Some(b'-') => (true, &trimmed[1..]),
        Some(b'+') => (false, &trimmed[1..]),
        Some(_) => (false, trimmed),
    };
    if digits.is_empty() {
        return None;
    }

    // 자릿수 상한을 두어 i128 조차 넘치지 않게 한다. 10자리를 넘으면 어떤
    // 경우에도 int32 범위 밖이고, 선행 0 은 허용되므로 길이로 자르지 않는다.
    let mut magnitude: i64 = 0;
    for b in digits.bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        magnitude = magnitude.checked_mul(10)?.checked_add((b - b'0') as i64)?;
        if magnitude > 9_999_999_999 {
            return None;
        }
    }

    if negative {
        if magnitude > 2_147_483_648 {
            return None;
        }
        Some((-magnitude) as i32)
    } else {
        if magnitude > 2_147_483_647 {
            return None;
        }
        Some(magnitude as i32)
    }
}

/// `string.ToLower()` — 명령 이름 비교용. 문화권 무관(로케일 비의존) 소문자화.
pub fn to_lower_invariant(s: &str) -> String {
    s.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_matches_dotnet_remove_empty_entries() {
        assert_eq!(
            split_whitespace_csharp("/summon   preset \t 1"),
            vec!["/summon", "preset", "1"]
        );
        // 따옴표는 **특별하지 않다** (원본도 그렇다).
        assert_eq!(
            split_whitespace_csharp(r#"/bgm "a b""#),
            vec!["/bgm", "\"a", "b\""]
        );
        // 역슬래시 이스케이프도 없다.
        assert_eq!(split_whitespace_csharp(r"/x a\ b"), vec!["/x", "a\\", "b"]);
        assert!(split_whitespace_csharp("   ").is_empty());
        // U+00A0 (NBSP) 도 공백이다.
        assert_eq!(split_whitespace_csharp("a\u{a0}b"), vec!["a", "b"]);
        // 한글 경계: 공백이 없으면 쪼개지 않는다.
        assert_eq!(
            split_whitespace_csharp("/소환 프리셋"),
            vec!["/소환", "프리셋"]
        );
    }

    #[test]
    fn int_try_parse_matches_number_styles_integer() {
        assert_eq!(int_try_parse("0"), Some(0));
        assert_eq!(int_try_parse("-0"), Some(0));
        assert_eq!(int_try_parse("+15"), Some(15));
        assert_eq!(int_try_parse("-15"), Some(-15));
        assert_eq!(int_try_parse("  42  "), Some(42));
        assert_eq!(int_try_parse("\t7\n"), Some(7));
        assert_eq!(int_try_parse("007"), Some(7));
        assert_eq!(int_try_parse("2147483647"), Some(i32::MAX));
        assert_eq!(int_try_parse("-2147483648"), Some(i32::MIN));
        // 범위 밖.
        assert_eq!(int_try_parse("2147483648"), None);
        assert_eq!(int_try_parse("-2147483649"), None);
        assert_eq!(int_try_parse("0000000000000000000001"), Some(1));
        // 천 단위/소수/지수/16진수 불가.
        assert_eq!(int_try_parse("1,000"), None);
        assert_eq!(int_try_parse("1_000"), None);
        assert_eq!(int_try_parse("1.0"), None);
        assert_eq!(int_try_parse("1e3"), None);
        assert_eq!(int_try_parse("0x10"), None);
        // 부호만/공백만/빈 문자열.
        assert_eq!(int_try_parse(""), None);
        assert_eq!(int_try_parse("   "), None);
        assert_eq!(int_try_parse("+"), None);
        assert_eq!(int_try_parse("-"), None);
        // 후행 부호는 불가.
        assert_eq!(int_try_parse("5-"), None);
        // 한글 숫자/전각 숫자는 불가.
        assert_eq!(int_try_parse("삼"), None);
        assert_eq!(int_try_parse("１２"), None);
    }

    #[test]
    fn lower_invariant_keeps_korean() {
        assert_eq!(to_lower_invariant("/Summon"), "/summon");
        assert_eq!(to_lower_invariant("/소환"), "/소환");
        // 터키어 문화권 차이를 문서화하는 지점: 여기서는 I → i.
        assert_eq!(to_lower_invariant("/SKILL"), "/skill");
    }
}
