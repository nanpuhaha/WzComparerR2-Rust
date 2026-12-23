//! TextAsset JSON 을 마디 트리로 읽는다(원본 `UnityLib/Classic/UnityJson.cs`).
//!
//! 원본처럼 `//` 줄 주석을 건너뛰고, 객체 키는 나온 순서대로 자식이 되고, 배열은
//! `0`, `1` … 자식이 된다. `true`/`false` 는 정수 1/0, `null` 은 값이 없다. 정수는 `i32` 에 들면
//! `Int`, 아니면 `Long`, 소수점·지수가 있으면 `Double` 이다. 원본과 달리 서로 다른 본문이 같은 트리가
//! 되는 입력은 받지 않는다: JSON 문법이 아닌 수(`01`·`+1`·`1.`), 담을 수 없는 수(`i64` 를 넘는 정수,
//! 무한대로 넘치거나 0 으로 사라지는 실수), 짝 없는 대리 문자, 네 자리 16진수가 아닌 `\u`, 따옴표 안의
//! 날 제어 문자, 한 객체 안의 같은 키(원본은 둘 다 둔다). 그런 본문은
//! 본문 한 마디로 비교된다.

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
    let mut parser = Parser { text, index: 0 };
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

/// `&str` 위 바이트 위치로 읽는다(입력을 글자 배열로 복제하지 않는다). 구분 글자는 모두 ASCII 라
/// 바이트 위치는 늘 글자 경계에 있다.
struct Parser<'a> {
    text: &'a str,
    index: usize,
}

impl Parser<'_> {
    fn end(&self) -> bool {
        self.index >= self.text.len()
    }

    fn peek(&self) -> u8 {
        self.text.as_bytes().get(self.index).copied().unwrap_or(0)
    }

    fn error(&self, message: &str) -> String {
        format!("JSON 을 읽지 못했다: {message} (위치 {})", self.index)
    }

    fn skip_whitespace(&mut self) {
        let bytes = self.text.as_bytes();
        while let Some(&c) = bytes.get(self.index) {
            if c == b'/' && bytes.get(self.index + 1) == Some(&b'/') {
                self.index += 2;
                while bytes
                    .get(self.index)
                    .is_some_and(|c| *c != b'\r' && *c != b'\n')
                {
                    self.index += 1;
                }
                continue;
            }
            if !matches!(c, b' ' | b'\t' | b'\r' | b'\n') {
                return;
            }
            self.index += 1;
        }
    }

    fn expect(&mut self, expected: u8) -> Result<(), String> {
        self.skip_whitespace();
        if self.peek() != expected {
            return Err(self.error(&format!("'{}' 가 와야 한다", char::from(expected))));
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
        node.value = match self.peek() {
            b'{' => return self.object(node, depth),
            b'[' => return self.array(node, depth),
            b'"' => Some(JsonValue::Str(self.string()?)),
            b't' => {
                self.literal("true")?;
                Some(JsonValue::Int(1))
            }
            b'f' => {
                self.literal("false")?;
                Some(JsonValue::Int(0))
            }
            b'n' => {
                self.literal("null")?;
                None
            }
            _ => Some(self.number()?),
        };
        Ok(())
    }

    fn object(&mut self, parent: &mut JsonNode, depth: usize) -> Result<(), String> {
        self.expect(b'{')?;
        self.skip_whitespace();
        if self.peek() == b'}' {
            self.index += 1;
            return Ok(());
        }
        let mut seen = std::collections::HashSet::new();
        loop {
            self.skip_whitespace();
            let name = self.string()?;
            // 원본은 같은 키를 둘 다 자식으로 두지만, 비교 트리는 같은 이름의 첫 마디만 보므로
            // 뒤쪽 값의 바뀜이 숨는다. 같은 키가 있으면 JSON 으로 읽지 않고 본문으로 비교한다.
            if !seen.insert(name.clone()) {
                return Err(self.error("같은 키가 두 번 나온다"));
            }
            self.expect(b':')?;
            let mut child = JsonNode {
                name,
                ..JsonNode::default()
            };
            self.value(&mut child, depth + 1)?;
            parent.children.push(child);
            self.skip_whitespace();
            match self.peek() {
                b',' => self.index += 1,
                b'}' => {
                    self.index += 1;
                    return Ok(());
                }
                _ => return Err(self.error("객체 속성 사이에 ',' 나 '}' 가 없다")),
            }
        }
    }

    fn array(&mut self, parent: &mut JsonNode, depth: usize) -> Result<(), String> {
        self.expect(b'[')?;
        self.skip_whitespace();
        if self.peek() == b']' {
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
                b',' => self.index += 1,
                b']' => {
                    self.index += 1;
                    return Ok(());
                }
                _ => return Err(self.error("배열 원소 사이에 ',' 나 ']' 가 없다")),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let bytes = self.text.as_bytes();
        let mut out = String::new();
        let mut run = self.index;
        while let Some(&c) = bytes.get(self.index) {
            match c {
                b'"' => {
                    out.push_str(&self.text[run..self.index]);
                    self.index += 1;
                    return Ok(out);
                }
                // JSON 은 따옴표 안의 제어 문자(줄바꿈·탭 등)를 이스케이프로만 받는다. 날 글자를 받으면
                // `\n` 이스케이프 본문과 같아지므로 JSON 이 아니라 본문으로 비교한다.
                0..=0x1f => return Err(self.error("따옴표 안에 이스케이프하지 않은 제어 문자")),
                b'\\' => {
                    out.push_str(&self.text[run..self.index]);
                    self.index += 1;
                    self.escape(&mut out)?;
                    run = self.index;
                }
                _ => self.index += 1,
            }
        }
        Err(self.error("문자열이 끝나지 않았다"))
    }

    /// `\` 뒤 한 이스케이프.
    fn escape(&mut self, out: &mut String) -> Result<(), String> {
        let escape = self.peek();
        if self.end() {
            return Err(self.error("이스케이프가 끝나지 않았다"));
        }
        self.index += 1;
        let c = match escape {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let code = self.hex4()?;
                if (0xD800..0xDC00).contains(&code) {
                    // 높은 대리 문자는 바로 뒤 `\uDC00–\uDFFF` 와 한 글자가 된다.
                    if self.text.as_bytes().get(self.index..self.index + 2) != Some(b"\\u") {
                        return Err(self.error("짝 없는 대리 문자 이스케이프"));
                    }
                    self.index += 2;
                    let low = self.hex4()?;
                    if !(0xDC00..0xE000).contains(&low) {
                        return Err(self.error("짝 없는 대리 문자 이스케이프"));
                    }
                    char::from_u32(0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00))
                        .ok_or_else(|| self.error("대리 문자 짝"))?
                } else {
                    // 원본(.NET 문자열)은 짝 없는 대리 문자도 그대로 두지만 Rust 문자열에는 담을 수
                    // 없다. 다른 글자로 바꾸면 서로 다른 본문이 같아지므로 JSON 으로 읽지 않는다.
                    char::from_u32(code)
                        .ok_or_else(|| self.error("짝 없는 대리 문자 이스케이프"))?
                }
            }
            _ => return Err(self.error("모르는 이스케이프")),
        };
        out.push(c);
        Ok(())
    }

    /// `\u` 뒤 16진수 네 자리.
    fn hex4(&mut self) -> Result<u32, String> {
        let hex = self
            .text
            .get(self.index..self.index + 4)
            .filter(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| self.error("\\u 뒤에 16진수 네 자리가 와야 한다"))?;
        let code = u32::from_str_radix(hex, 16)
            .map_err(|_| self.error("\\u 이스케이프가 16진수가 아니다"))?;
        self.index += 4;
        Ok(code)
    }

    fn number(&mut self) -> Result<JsonValue, String> {
        let bytes = self.text.as_bytes();
        let start = self.index;
        while bytes
            .get(self.index)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E'))
        {
            self.index += 1;
        }
        let token = &self.text[start..self.index];
        // 원본은 .NET 수 읽기가 받는 `01`·`+1`·`1.` 도, 넘치는 수(`1e999` → 무한대)도 받지만, 그러면
        // 서로 다른 본문이 같은 값으로 보인다. JSON 수 문법이고 값이 그대로 담기는 수만 받는다.
        let bad = || self.error("JSON 수가 아니거나 담을 수 없는 수");
        if !is_json_number(token) {
            return Err(bad());
        }
        if !token.contains(['.', 'e', 'E']) {
            // `i64` 를 넘는 정수는 실수로 바꾸면 자릿수를 잃는다.
            let value = token.parse::<i64>().map_err(|_| bad())?;
            return Ok(match i32::try_from(value) {
                Ok(value) => JsonValue::Int(value),
                Err(_) => JsonValue::Long(value),
            });
        }
        let value = token.parse::<f64>().map_err(|_| bad())?;
        // 무한대로 넘치거나, 0 이 아닌 수가 0 으로 사라지면 받지 않는다.
        let nonzero = token
            .split(['e', 'E'])
            .next()
            .is_some_and(|mantissa| mantissa.bytes().any(|b| matches!(b, b'1'..=b'9')));
        if !value.is_finite() || (value == 0.0 && nonzero) {
            return Err(bad());
        }
        Ok(JsonValue::Double(value))
    }

    fn literal(&mut self, literal: &str) -> Result<(), String> {
        if self.text.get(self.index..self.index + literal.len()) != Some(literal) {
            return Err(self.error("true·false·null 이 아니다"));
        }
        self.index += literal.len();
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
            ("1e+5", JsonValue::Double(100_000.0)),
            ("0e-999", JsonValue::Double(0.0)),
            ("-9223372036854775808", JsonValue::Long(i64::MIN)),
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
        let root = parse("x", br#"{"a": "\ud83d\ude00", "b": "\ud83d\ude01"}"#).unwrap();
        let values: Vec<Option<&JsonValue>> =
            root.children.iter().map(|c| c.value.as_ref()).collect();
        assert_eq!(
            values,
            [
                Some(&JsonValue::Str("\u{1F600}".into())),
                Some(&JsonValue::Str("\u{1F601}".into())),
            ]
        );
        // 짝 없는 대리 문자는 담을 수 없어 JSON 으로 읽지 않는다(본문 비교로 남는다).
        for lone in [
            r#""\ud83d""#,
            r#""\ude00x""#,
            r#""\ud83dx""#,
            r#""\ud83d\ud83d\ude00""#,
        ] {
            assert!(parse("x", lone.as_bytes()).is_err(), "{lone}");
        }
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
            "1e999",
            "-1e999",
            "1e-999",
            "99999999999999999999",
            "\"a\nb\"",
            "\"a\tb\"",
            r#""\ud83d\u0041""#,
            r#""\u+123""#,
            r#""\u-123""#,
            r#""\u12""#,
            r#"{"a": 1, "a": 2}"#,
            "-",
            ".5",
        ] {
            assert!(parse("x", bad.as_bytes()).is_err(), "{bad:?}");
        }
        assert!(parse("x", &[0xff]).is_err());
    }
}
