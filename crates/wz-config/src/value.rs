//! 설정 값 스칼라 모델과 System.Configuration 타입 변환.
//!
//! 변환 규칙은 macOS .NET 10 에서 `ConfigurationManager` 로 실측했다
//! (`tools/csharp-worldmap` 의 `config` 모드):
//!
//! | 타입 | XML 표기 | 읽기 규칙 |
//! |---|---|---|
//! | `bool` | `true`/`false` | 대소문자 무시(`TRUE`, `True` 허용), `1`/`0` 불가 |
//! | `int`/`long` | 10진 | 앞뒤 공백 허용, 32비트 범위 검사 |
//! | `float` | 불변 문화권 | 지수 표기 허용, 단정밀도로 반올림 |
//! | enum | 멤버 이름 | **대소문자 구분**, 숫자 불가 |
//! | `Color` | `color.rs` 참고 | |
//! | `int?` | 없으면 null | 빈 값은 null |
//! | `int[]` | `"1,2,3"` | `TypeConverter` 가 쉼표로 분리 |

use crate::color::ConfigColor;

/// 하나의 스칼라 설정 값.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `ConfigItem<string>` / 단순 string. Setting.config 에서 null 과 "" 는
    /// 구분되지 않으므로 빈 문자열로 통일한다.
    String(String),
    Bool(bool),
    Int(i32),
    Long(i64),
    Float(f32),
    Enum(String),
    /// `Color.Empty` 는 `None`.
    Color(Option<ConfigColor>),
    NullableInt(Option<i32>),
    /// `PatcherSetting.Versions` 같은 `int[]`.
    IntArray(Vec<i32>),
}

/// 값의 직렬화 타입.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarKind {
    Str,
    Bool,
    Int,
    Long,
    Float,
    /// 허용되는 멤버 이름(원본 enum 선언 순서). System.Configuration 은
    /// 숫자도, 다른 대소문자도 받지 않는다.
    Enum(&'static [&'static str]),
    Color,
    NullableInt,
    IntArray,
}

impl ScalarKind {
    /// XML 문자열 하나를 값으로 변환한다. `None` 은 "속성/원소 없음"이다.
    pub fn parse(self, raw: &str) -> Result<Value, String> {
        match self {
            ScalarKind::Str => Ok(Value::String(raw.to_string())),
            ScalarKind::Bool => {
                let t = raw.trim();
                if t.eq_ignore_ascii_case("true") {
                    Ok(Value::Bool(true))
                } else if t.eq_ignore_ascii_case("false") {
                    Ok(Value::Bool(false))
                } else {
                    Err(format!("bool 값이 아니다: {raw:?}"))
                }
            }
            ScalarKind::Int => {
                let t = raw.trim();
                let v: i32 = t
                    .parse()
                    .map_err(|_| format!("Int32 값이 아니다: {raw:?}"))?;
                Ok(Value::Int(v))
            }
            ScalarKind::Long => {
                let t = raw.trim();
                let v: i64 = t
                    .parse()
                    .map_err(|_| format!("Int64 값이 아니다: {raw:?}"))?;
                Ok(Value::Long(v))
            }
            ScalarKind::Float => match raw.trim() {
                "Infinity" => Ok(Value::Float(f32::INFINITY)),
                "-Infinity" => Ok(Value::Float(f32::NEG_INFINITY)),
                "NaN" => Ok(Value::Float(f32::NAN)),
                t => t
                    .parse()
                    .map(Value::Float)
                    .map_err(|_| format!("Single 값이 아니다: {raw:?}")),
            },
            ScalarKind::Enum(members) => {
                let t = raw.trim();
                if members.contains(&t) {
                    Ok(Value::Enum(t.to_string()))
                } else {
                    Err(format!(
                        "enum 멤버가 아니다: {raw:?} (가능: {})",
                        members.join(", ")
                    ))
                }
            }
            ScalarKind::Color => ConfigColor::parse(raw).map(Value::Color),
            ScalarKind::NullableInt => {
                let t = raw.trim();
                if t.is_empty() {
                    Ok(Value::NullableInt(None))
                } else {
                    let v: i32 = t
                        .parse()
                        .map_err(|_| format!("Int32? 값이 아니다: {raw:?}"))?;
                    Ok(Value::NullableInt(Some(v)))
                }
            }
            ScalarKind::IntArray => {
                let mut out = Vec::new();
                for part in raw.split(',') {
                    let part = part.trim();
                    let v: i32 = part
                        .parse()
                        .map_err(|_| format!("Int32[] 값이 아니다: {part:?}"))?;
                    out.push(v);
                }
                Ok(Value::IntArray(out))
            }
        }
    }

    /// XML 에 쓰는 문자열. `None` 이 되는 값(빈 Color, null int?)은 호출자가 처리한다.
    pub fn to_config_string(&self, value: &Value) -> Result<String, String> {
        if !self.accepts(value) {
            return Err(format!(
                "스칼라 타입 불일치: {self:?} vs {:?}",
                value.kind_name()
            ));
        }
        Ok(match value {
            Value::String(s) => s.clone(),
            Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            Value::Int(v) => v.to_string(),
            Value::Long(v) => v.to_string(),
            Value::Float(v) => format_dotnet_f32(*v),
            Value::Enum(s) => s.clone(),
            Value::Color(Some(c)) => c.to_config_string(),
            Value::Color(None) => String::new(),
            Value::NullableInt(Some(v)) => v.to_string(),
            Value::NullableInt(None) => String::new(),
            Value::IntArray(arr) => arr
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
        })
    }

    pub fn accepts(&self, value: &Value) -> bool {
        matches!(
            (self, value),
            (ScalarKind::Str, Value::String(_))
                | (ScalarKind::Bool, Value::Bool(_))
                | (ScalarKind::Int, Value::Int(_))
                | (ScalarKind::Long, Value::Long(_))
                | (ScalarKind::Float, Value::Float(_))
                | (ScalarKind::Enum(_), Value::Enum(_))
                | (ScalarKind::Color, Value::Color(_))
                | (ScalarKind::NullableInt, Value::NullableInt(_))
                | (ScalarKind::IntArray, Value::IntArray(_))
        )
    }
}

impl Value {
    /// CLI 표시용. XML 에 다시 넣을 수 있는 형태를 유지한다.
    pub fn display(&self) -> String {
        match self {
            Value::String(s) => s.clone(),
            Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            Value::Int(v) => v.to_string(),
            Value::Long(v) => v.to_string(),
            Value::Float(v) => format_dotnet_f32(*v),
            Value::Enum(s) => s.clone(),
            Value::Color(Some(c)) => c.to_config_string(),
            Value::Color(None) => String::new(),
            Value::NullableInt(Some(v)) => v.to_string(),
            Value::NullableInt(None) => String::new(),
            Value::IntArray(arr) => arr
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    /// C# 하네스 `FlattenScalar` 와 같은 JSON 표현.
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::Value as J;
        match self {
            Value::String(s) => J::String(s.clone()),
            Value::Bool(b) => J::Bool(*b),
            Value::Int(v) => J::from(*v),
            Value::Long(v) => J::from(*v),
            // .NET "R" 서식과의 파리티를 검증하려고 float 는 문자열로 내보낸다.
            Value::Float(v) => J::String(format_dotnet_f32(*v)),
            Value::Enum(s) => J::String(s.clone()),
            Value::Color(Some(c)) => J::String(c.to_hex()),
            Value::Color(None) => J::Null,
            Value::NullableInt(Some(v)) => J::from(*v),
            Value::NullableInt(None) => J::Null,
            Value::IntArray(arr) => J::Array(arr.iter().map(|v| J::from(*v)).collect()),
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Value::String(_) => "string",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Long(_) => "long",
            Value::Float(_) => "float",
            Value::Enum(_) => "enum",
            Value::Color(_) => "color",
            Value::NullableInt(_) => "int?",
            Value::IntArray(_) => "int[]",
        }
    }
}

/// .NET Core 의 `float.ToString()` (불변 문화권) 을 모사한다.
///
/// 실측(macOS .NET 10):
/// - `0.0001` -> `"0.0001"`, `1E-05` -> `"1E-05"` (지수 < -4 일 때 과학 표기)
/// - `1E+07` -> `"10000000"`, `1.5E+10` -> `"1.5E+10"` (지수 >= 9 일 때 과학 표기)
/// - `float.MaxValue` -> `"3.4028235E+38"`
///
/// 즉 "가장 짧은 왕복 표현" + (지수 < -4 또는 >= 9) 일 때 `E±NN` 형식이다.
pub fn format_dotnet_f32(v: f32) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0" } else { "0" }.to_string();
    }

    let abs = v.abs();
    // Rust 의 `{:e}` 는 "1.5e10" 형태 — 지수부만 뽑아 .NET 임계값과 비교한다.
    let sci = format!("{abs:e}");
    let exp: i32 = sci
        .split_once('e')
        .and_then(|(_, e)| e.parse().ok())
        .unwrap_or(0);

    if !(-4..9).contains(&exp) {
        let (mantissa, exp) = sci.split_once('e').unwrap();
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let sign = if v < 0.0 { "-" } else { "" };
        let exp: i32 = exp.parse().unwrap();
        format!(
            "{sign}{mantissa}E{}{:02}",
            if exp >= 0 { '+' } else { '-' },
            exp.abs()
        )
    } else {
        // Rust 의 Display 도 "가장 짧은 왕복" 이므로 .NET 과 자릿수가 같다.
        let mut s = format!("{v}");
        if let Some(stripped) = s.strip_suffix(".0") {
            s = stripped.to_string();
            s
        } else {
            s
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_format_matches_dotnet_samples() {
        let cases: &[(f32, &str)] = &[
            (0.0, "0"),
            (1.0, "1"),
            (0.5, "0.5"),
            (0.75, "0.75"),
            (0.1, "0.1"),
            (0.001, "0.001"),
            (0.0001, "0.0001"),
            (0.00001, "1E-05"),
            (0.000001, "1E-06"),
            (10_000_000.0, "10000000"),
            (100_000_000.0, "100000000"),
            (1.5e10, "1.5E+10"),
            (f32::MAX, "3.4028235E+38"),
            (f32::from_bits(1), "1E-45"),
            (123_456.79, "123456.79"),
        ];
        for (value, expected) in cases {
            assert_eq!(&format_dotnet_f32(*value), expected, "value={value}");
        }
    }

    #[test]
    fn bool_parsing_is_case_insensitive() {
        assert_eq!(ScalarKind::Bool.parse("TRUE").unwrap(), Value::Bool(true));
        assert_eq!(ScalarKind::Bool.parse("False").unwrap(), Value::Bool(false));
        assert!(ScalarKind::Bool.parse("1").is_err());
    }

    #[test]
    fn enum_parsing_is_case_sensitive() {
        let kind = ScalarKind::Enum(&["Level0", "Level1", "LevelMax"]);
        assert_eq!(
            kind.parse("LevelMax").unwrap(),
            Value::Enum("LevelMax".to_string())
        );
        assert!(kind.parse("levelmax").is_err());
        assert!(kind.parse("2").is_err());
    }

    #[test]
    fn int_parsing_trims_but_rejects_empty() {
        assert_eq!(ScalarKind::Int.parse(" 5 ").unwrap(), Value::Int(5));
        assert!(ScalarKind::Int.parse("").is_err());
        assert!(ScalarKind::NullableInt.parse("").unwrap() == Value::NullableInt(None));
    }

    #[test]
    fn string_is_never_null() {
        assert_eq!(
            ScalarKind::Str.parse("").unwrap(),
            Value::String(String::new())
        );
    }
}
