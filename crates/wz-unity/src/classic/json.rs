//! TextAsset JSON 을 마디 트리로 읽는다(원본 `UnityLib/Classic/UnityJson.cs`).
//!
//! 원본처럼 `//` 줄 주석을 건너뛰고, 객체 키는 나온 순서대로(같은 키도 그대로) 자식이 되고, 배열은
//! `0`, `1` … 자식이 된다. `true`/`false` 는 정수 1/0, `null` 은 값이 없다. 정수는 `i32` 에 들면
//! `Int`, 아니면 `Long`, 소수점·지수가 있거나 `i64` 를 넘으면 `Double` 이다. 원본과 달리 수는 JSON
//! 문법만 받는다(`01`·`+1`·`1.` 은 JSON 이 아니라 본문으로 비교된다).

use std::fmt::Write as _;

/// 값.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Str(String),
    Int(i32),
    Long(i64),
    Double(f64),
}

/// 마디.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JsonNode {
    pub name: String,
    pub value: Option<JsonValue>,
    pub children: Vec<JsonNode>,
}

/// 원본 `MaxDepth`.
const MAX_DEPTH: usize = 256;
/// 원본 `MaxLength`(바이트).
const MAX_LENGTH: usize = 512 * 1024 * 1024;

/// UTF-8 JSON 을 `root` 이름의 마디로 읽는다. 앞의 BOM 은 뗀다.
///
/// # Errors
///
/// 너무 크거나 UTF-8 이 아니거나 JSON 이 아니면 까닭.
pub fn parse(root: &str, utf8: &[u8]) -> Result<JsonNode, String> {
    if utf8.len() > MAX_LENGTH {
        return Err(format!("JSON 이 너무 크다: {} 바이트", utf8.len()));
    }
    let text = std::str::from_utf8(utf8).map_err(|err| format!("UTF-8 이 아니다: {err}"))?;
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut parser = Parser {
        chars: text.chars().collect(),
        index: 0,
    };
    let mut node = JsonNode {
        name: root.to_owned(),
        ..JsonNode::default()
    };
    parser.skip_whitespace();
    if parser.end() {
        return Err("JSON 이 비었다".into());
    }
    parser.value(&mut node, 0)?;
    parser.skip_whitespace();
    if !parser.end() {
        return Err(parser.error("뿌리 값 뒤에 읽지 않은 내용이 있다"));
    }
    Ok(node)
}

struct Parser {
    chars: Vec<char>,
    index: usize,
}

impl Parser {
    fn end(&self) -> bool {
        self.index >= self.chars.len()
    }

    fn peek(&self) -> char {
        self.chars.get(self.index).copied().unwrap_or('\0')
    }

    fn error(&self, message: &str) -> String {
        format!("JSON 을 읽지 못했다: {message} (위치 {})", self.index)
    }

    fn skip_whitespace(&mut self) {
        while let Some(&c) = self.chars.get(self.index) {
            if c == '/' && self.chars.get(self.index + 1) == Some(&'/') {
                self.index += 2;
                while self
                    .chars
                    .get(self.index)
                    .is_some_and(|c| *c != '\r' && *c != '\n')
                {
                    self.index += 1;
                }
                continue;
            }
            if !matches!(c, ' ' | '\t' | '\r' | '\n') {
                return;
            }
            self.index += 1;
        }
    }

    fn expect(&mut self, expected: char) -> Result<(), String> {
        self.skip_whitespace();
        if self.peek() != expected {
            return Err(self.error(&format!("'{expected}' 가 와야 하는데 '{}'", self.peek())));
        }
        self.index += 1;
        Ok(())
    }

    fn value(&mut self, node: &mut JsonNode, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err(self.error("너무 깊다"));
        }
        self.skip_whitespace();
        if self.end() {
            return Err(self.error("값이 끝나지 않았다"));
        }
        match self.peek() {
            '{' => self.object(node, depth),
            '[' => self.array(node, depth),
            '"' => {
                node.value = Some(JsonValue::Str(self.string()?));
                Ok(())
            }
            't' => {
                self.literal("true")?;
                node.value = Some(JsonValue::Int(1));
                Ok(())
            }
            'f' => {
                self.literal("false")?;
                node.value = Some(JsonValue::Int(0));
                Ok(())
            }
            'n' => {
                self.literal("null")?;
                node.value = None;
                Ok(())
            }
            _ => {
                node.value = Some(self.number()?);
                Ok(())
            }
        }
    }

    fn object(&mut self, parent: &mut JsonNode, depth: usize) -> Result<(), String> {
        self.expect('{')?;
        self.skip_whitespace();
        if self.peek() == '}' {
            self.index += 1;
            return Ok(());
        }
        loop {
            self.skip_whitespace();
            let name = self.string()?;
            self.expect(':')?;
            let mut child = JsonNode {
                name,
                ..JsonNode::default()
            };
            self.value(&mut child, depth + 1)?;
            parent.children.push(child);
            self.skip_whitespace();
            match self.peek() {
                ',' => self.index += 1,
                '}' => {
                    self.index += 1;
                    return Ok(());
                }
                _ => return Err(self.error("객체 속성 사이에 ',' 나 '}' 가 없다")),
            }
        }
    }

    fn array(&mut self, parent: &mut JsonNode, depth: usize) -> Result<(), String> {
        self.expect('[')?;
        self.skip_whitespace();
        if self.peek() == ']' {
            self.index += 1;
            return Ok(());
        }
        loop {
            let mut child = JsonNode {
                name: parent.children.len().to_string(),
                ..JsonNode::default()
            };
            self.value(&mut child, depth + 1)?;
            parent.children.push(child);
            self.skip_whitespace();
            match self.peek() {
                ',' => self.index += 1,
                ']' => {
                    self.index += 1;
                    return Ok(());
                }
                _ => return Err(self.error("배열 원소 사이에 ',' 나 ']' 가 없다")),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        while let Some(&c) = self.chars.get(self.index) {
            self.index += 1;
            if c == '"' {
                return Ok(out);
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            let Some(&escape) = self.chars.get(self.index) else {
                return Err(self.error("이스케이프가 끝나지 않았다"));
            };
            self.index += 1;
            match escape {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let code = self.hex4()?;
                    let high = (0xD800..0xDC00).contains(&code);
                    let low_follows = self.chars.get(self.index) == Some(&'\\')
                        && self.chars.get(self.index + 1) == Some(&'u');
                    if high && low_follows {
                        let save = self.index;
                        self.index += 2;
                        let low = self.hex4()?;
                        if (0xDC00..0xE000).contains(&low) {
                            let scalar = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                            out.push(char::from_u32(scalar).unwrap_or('\u{FFFD}'));
                            continue;
                        }
                        self.index = save;
                    }
                    match char::from_u32(code) {
                        Some(c) => out.push(c),
                        // 원본(.NET 문자열)은 짝 없는 대리 문자도 그대로 둔다. Rust 문자열에 담을 수
                        // 없으니 이스케이프 글자 그대로 남겨 서로 다른 값이 같아지지 않게 한다.
                        None => {
                            let _ = write!(out, "\\u{code:04x}");
                        }
                    }
                }
                other => return Err(self.error(&format!("모르는 이스케이프 '\\{other}'"))),
            }
        }
        Err(self.error("문자열이 끝나지 않았다"))
    }

    /// `\\u` 뒤 16진수 네 자리.
    fn hex4(&mut self) -> Result<u32, String> {
        let hex: String = self
            .chars
            .get(self.index..self.index + 4)
            .ok_or_else(|| self.error("\\u 이스케이프가 끝나지 않았다"))?
            .iter()
            .collect();
        let code = u32::from_str_radix(&hex, 16)
            .map_err(|_| self.error("\\u 이스케이프가 16진수가 아니다"))?;
        self.index += 4;
        Ok(code)
    }

    fn number(&mut self) -> Result<JsonValue, String> {
        let start = self.index;
        let mut real = false;
        while let Some(&c) = self.chars.get(self.index) {
            if c.is_ascii_digit() || c == '-' || c == '+' {
                self.index += 1;
            } else if matches!(c, '.' | 'e' | 'E') {
                real = true;
                self.index += 1;
            } else {
                break;
            }
        }
        if self.index == start {
            return Err(self.error("알 수 없는 값"));
        }
        let token: String = self.chars[start..self.index].iter().collect();
        // 원본은 .NET 수 읽기가 받는 `01`·`+1`·`1.` 도 받지만, 그러면 JSON 이 아닌 숫자 본문의
        // 바뀜(`01` → `1`)이 같은 값으로 보인다. JSON 수 문법만 받아 그런 본문은 본문 비교로 남긴다.
        if !is_json_number(&token) {
            return Err(self.error(&format!("JSON 수가 아니다 '{token}'")));
        }
        if !real {
            if let Ok(value) = token.parse::<i64>() {
                return Ok(match i32::try_from(value) {
                    Ok(value) => JsonValue::Int(value),
                    Err(_) => JsonValue::Long(value),
                });
            }
        }
        token
            .parse::<f64>()
            .map(JsonValue::Double)
            .map_err(|_| self.error(&format!("수가 아니다 '{token}'")))
    }

    fn literal(&mut self, literal: &str) -> Result<(), String> {
        let end = self.index + literal.chars().count();
        let found: String = self
            .chars
            .get(self.index..end)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        if found != literal {
            return Err(self.error(&format!("'{literal}' 가 와야 한다")));
        }
        self.index = end;
        Ok(())
    }
}

/// JSON 수 문법(`-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`).
fn is_json_number(token: &str) -> bool {
    let b = token.as_bytes();
    let mut i = usize::from(b.first() == Some(&b'-'));
    let digits = |i: &mut usize| {
        let start = *i;
        while b.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i - start
    };
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            digits(&mut i);
        }
        _ => return false,
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        if digits(&mut i) == 0 {
            return false;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == b.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_arrays_and_values_follow_the_original() {
        let json = "\u{FEFF}// 주석\n{\"Eqp\": {\"1302000\": {\"name\": \"검\", \"n\": 3, \"big\": 5000000000,\
            \"r\": 1.5, \"t\": true, \"f\": false, \"z\": null, \"a\": [1, \"x\"], \"e\": \"\\u00e9\\n\"}}}";
        let root = parse("Eqp.img", json.as_bytes()).unwrap();
        assert_eq!(root.name, "Eqp.img");
        let item = &root.children[0].children[0];
        assert_eq!(item.name, "1302000");
        let values: Vec<(&str, Option<&JsonValue>)> = item
            .children
            .iter()
            .map(|c| (c.name.as_str(), c.value.as_ref()))
            .collect();
        assert_eq!(
            values,
            [
                ("name", Some(&JsonValue::Str("검".into()))),
                ("n", Some(&JsonValue::Int(3))),
                ("big", Some(&JsonValue::Long(5_000_000_000))),
                ("r", Some(&JsonValue::Double(1.5))),
                ("t", Some(&JsonValue::Int(1))),
                ("f", Some(&JsonValue::Int(0))),
                ("z", None),
                ("a", None),
                ("e", Some(&JsonValue::Str("é\n".into()))),
            ]
        );
        let array = &item.children[7];
        assert_eq!(
            array
                .children
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["0", "1"]
        );
    }

    #[test]
    fn json_numbers_keep_their_kind() {
        for (text, value) in [
            ("0", JsonValue::Int(0)),
            ("-12", JsonValue::Int(-12)),
            ("1.5e3", JsonValue::Double(1500.0)),
            ("2E-1", JsonValue::Double(0.2)),
        ] {
            assert_eq!(
                parse("x", text.as_bytes()).unwrap().value,
                Some(value),
                "{text}"
            );
        }
    }

    #[test]
    fn surrogate_pairs_become_one_character() {
        let root = parse(
            "x",
            br#"{"a": "\ud83d\ude00", "b": "\ud83d\ude01", "c": "\ud83d", "d": "\ude00x"}"#,
        )
        .unwrap();
        let values: Vec<Option<&JsonValue>> =
            root.children.iter().map(|c| c.value.as_ref()).collect();
        assert_eq!(
            values,
            [
                Some(&JsonValue::Str("\u{1F600}".into())),
                Some(&JsonValue::Str("\u{1F601}".into())),
                Some(&JsonValue::Str("\\ud83d".into())),
                Some(&JsonValue::Str("\\ude00x".into())),
            ]
        );
    }

    #[test]
    fn broken_or_empty_json_is_an_error() {
        for bad in [
            "",
            "{",
            "{\"a\" 1}",
            "[1 2]",
            "{} x",
            "\"open",
            "tru",
            "01",
            "+1",
            "1.",
            "1e",
            "-",
            ".5",
        ] {
            assert!(parse("x", bad.as_bytes()).is_err(), "{bad:?}");
        }
        assert!(parse("x", &[0xff]).is_err());
    }
}
