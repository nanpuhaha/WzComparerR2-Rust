//! `WzComparerR2.Network.Contracts`의 타입/JSON 규칙.
//!
//! 원본은 Newtonsoft.Json을 다음 설정으로 쓴다
//! (`WcClient.DefaultSerializerSetting`).
//!
//! - `TypeNameHandling.Objects` → 클래스 객체마다 `$type`(첫 프로퍼티)
//! - `TypeNameBinder` → `$type`은 `[JsonObject("id")]`의 id (`"8A"` 같은 값)
//! - `ByteArrayConverter` → `byte[]`를 Base64 문자열로
//!
//! 프로퍼티 순서는 C# 선언 순서이며, `serde_json::Value`처럼 키를 정렬하지
//! 않도록 [`Json`]은 객체를 삽입 순서대로 보관한다. 이 모듈은 17개
//! `[JsonObject]` 타입(패킷 16 + `UserInfo`)의 타입명 표와
//! `UserInfo` 모델을 제공한다. 패킷 자체는 [`crate::pack::Packet`].

use std::fmt;

/// 직렬화/역직렬화 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractError(pub String);

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ContractError {}

impl From<String> for ContractError {
    fn from(value: String) -> Self {
        Self(value)
    }
}

/// 순서를 보존하는 JSON 값. Newtonsoft가 만드는 문자열을 바이트 단위로
/// 재현하기 위해 `serde_json::Value` 대신 쓴다(키 정렬 방지).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Json {
    #[default]
    Null,
    Bool(bool),
    /// 숫자 토큰을 그대로 보관한다. Newtonsoft의 정수 출력과 일치한다.
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn string(value: impl Into<String>) -> Self {
        Self::String(value.into())
    }

    pub fn number(value: impl Into<String>) -> Self {
        Self::Number(value.into())
    }

    pub fn int(value: i64) -> Self {
        Self::Number(value.to_string())
    }

    pub fn object(entries: Vec<(impl Into<String>, Json)>) -> Self {
        Self::Object(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Number(text) => text.parse().ok(),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Self::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        self.as_object()?
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// Newtonsoft와 같은 문자열 이스케이프로 쓴다. 비 ASCII는 그대로 둔다.
    pub fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out);
        out
    }

    fn write_to(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(true) => out.push_str("true"),
            Self::Bool(false) => out.push_str("false"),
            Self::Number(text) => out.push_str(text),
            Self::String(text) => write_json_string(text, out),
            Self::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write_to(out);
                }
                out.push(']');
            }
            Self::Object(entries) => {
                out.push('{');
                for (index, (key, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write_json_string(key, out);
                    out.push(':');
                    value.write_to(out);
                }
                out.push('}');
            }
        }
    }

    pub fn parse(text: &str) -> Result<Self, ContractError> {
        let mut parser = Parser {
            bytes: text.as_bytes(),
            pos: 0,
        };
        parser.skip_ws();
        let value = parser.value()?;
        parser.skip_ws();
        if parser.pos != parser.bytes.len() {
            return Err(ContractError(format!(
                "trailing JSON at offset {}",
                parser.pos
            )));
        }
        Ok(value)
    }
}

fn write_json_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while matches!(self.bytes.get(self.pos), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, byte: u8) -> Result<(), ContractError> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(ContractError(format!(
                "expected '{}' at offset {}",
                byte as char, self.pos
            )))
        }
    }

    fn value(&mut self) -> Result<Json, ContractError> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::String(self.string()?)),
            Some(b't') => {
                self.literal(b"true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.literal(b"false")?;
                Ok(Json::Bool(false))
            }
            Some(b'n') => {
                self.literal(b"null")?;
                Ok(Json::Null)
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(ContractError(format!("unexpected JSON at {}", self.pos))),
            None => Err(ContractError("unexpected end of JSON".into())),
        }
    }

    fn literal(&mut self, text: &[u8]) -> Result<(), ContractError> {
        if self.bytes.get(self.pos..self.pos + text.len()) == Some(text) {
            self.pos += text.len();
            Ok(())
        } else {
            Err(ContractError(format!("bad literal at {}", self.pos)))
        }
    }

    fn object(&mut self) -> Result<Json, ContractError> {
        self.expect(b'{')?;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            self.expect(b':')?;
            let value = self.value()?;
            entries.push((key, value));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Object(entries));
                }
                _ => return Err(ContractError(format!("bad object at {}", self.pos))),
            }
        }
    }

    fn array(&mut self) -> Result<Json, ContractError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(ContractError(format!("bad array at {}", self.pos))),
            }
        }
    }

    fn number(&mut self) -> Result<Json, ContractError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| ContractError("bad number".into()))?;
        if text.is_empty() || text == "-" {
            return Err(ContractError(format!("bad number at {start}")));
        }
        Ok(Json::Number(text.to_string()))
    }

    fn string(&mut self) -> Result<String, ContractError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let Some(byte) = self.peek() else {
                return Err(ContractError("unterminated string".into()));
            };
            self.pos += 1;
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let escape = self
                        .peek()
                        .ok_or_else(|| ContractError("bad escape".into()))?;
                    self.pos += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let first = self.hex4()?;
                            let ch = if (0xD800..=0xDBFF).contains(&first) {
                                if self.peek() != Some(b'\\') {
                                    return Err(ContractError("unpaired surrogate".into()));
                                }
                                self.pos += 1;
                                if self.peek() != Some(b'u') {
                                    return Err(ContractError("unpaired surrogate".into()));
                                }
                                self.pos += 1;
                                let second = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&second) {
                                    return Err(ContractError("unpaired surrogate".into()));
                                }
                                0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                            } else {
                                first
                            };
                            let ch = char::from_u32(ch)
                                .ok_or_else(|| ContractError("bad unicode escape".into()))?;
                            out.push(ch);
                        }
                        _ => return Err(ContractError("bad escape".into())),
                    }
                }
                byte if byte < 0x20 => {
                    return Err(ContractError("control character in string".into()));
                }
                byte if byte < 0x80 => out.push(byte as char),
                _ => {
                    // UTF-8 선두 바이트를 만났다. 남은 바이트까지 다시 읽는다.
                    self.pos -= 1;
                    let rest = std::str::from_utf8(&self.bytes[self.pos..])
                        .map_err(|_| ContractError("bad UTF-8".into()))?;
                    let ch = rest
                        .chars()
                        .next()
                        .ok_or_else(|| ContractError("bad UTF-8".into()))?;
                    self.pos += ch.len_utf8();
                    out.push(ch);
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, ContractError> {
        let text = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| ContractError("short unicode escape".into()))?;
        self.pos += 4;
        let text = std::str::from_utf8(text).map_err(|_| ContractError("bad unicode".into()))?;
        u32::from_str_radix(text, 16).map_err(|_| ContractError("bad unicode".into()))
    }
}

/// `[JsonObject("id")]`가 붙은 계약 타입 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContractType {
    /// `$type`으로 쓰이는 id.
    pub id: &'static str,
    /// C# 짧은 타입 이름.
    pub name: &'static str,
    /// C# 전체 이름 (하네스 `decoded_type` 비교용).
    pub full_name: &'static str,
}

/// 17개 계약 타입. `TypeNameBinder`가 등록하는 전체 목록이다.
pub const CONTRACT_TYPES: &[ContractType] = &[
    ContractType {
        id: "0",
        name: "PackHeartBeat",
        full_name: "WzComparerR2.Network.Contracts.PackHeartBeat",
    },
    ContractType {
        id: "1",
        name: "PackCryptReq",
        full_name: "WzComparerR2.Network.Contracts.PackCryptReq",
    },
    ContractType {
        id: "2",
        name: "PackCryptResp",
        full_name: "WzComparerR2.Network.Contracts.PackCryptResp",
    },
    ContractType {
        id: "3",
        name: "PackLoginReq",
        full_name: "WzComparerR2.Network.Contracts.PackLoginReq",
    },
    ContractType {
        id: "4",
        name: "PackLoginResp",
        full_name: "WzComparerR2.Network.Contracts.PackLoginResp",
    },
    ContractType {
        id: "5",
        name: "PackGetServerInfoReq",
        full_name: "WzComparerR2.Network.Contracts.PackGetServerInfoReq",
    },
    ContractType {
        id: "6",
        name: "PackGetServerInfoResp",
        full_name: "WzComparerR2.Network.Contracts.PackGetServerInfoResp",
    },
    ContractType {
        id: "7",
        name: "PackGetAllUsersReq",
        full_name: "WzComparerR2.Network.Contracts.PackGetAllUsersReq",
    },
    ContractType {
        id: "8",
        name: "PackGetAllUsersResp",
        full_name: "WzComparerR2.Network.Contracts.PackGetAllUsersResp",
    },
    ContractType {
        id: "8A",
        name: "UserInfo",
        full_name: "WzComparerR2.Network.Contracts.UserInfo",
    },
    ContractType {
        id: "9",
        name: "PackSendChat",
        full_name: "WzComparerR2.Network.Contracts.PackSendChat",
    },
    ContractType {
        id: "10",
        name: "PackOnChat",
        full_name: "WzComparerR2.Network.Contracts.PackOnChat",
    },
    ContractType {
        id: "11",
        name: "PackOnServerMessage",
        full_name: "WzComparerR2.Network.Contracts.PackOnServerMessage",
    },
    ContractType {
        id: "12",
        name: "PackCustomPackage",
        full_name: "WzComparerR2.Network.Contracts.PackCustomPackage",
    },
    ContractType {
        id: "13",
        name: "PackOnCustomPackage",
        full_name: "WzComparerR2.Network.Contracts.PackOnCustomPackage",
    },
    ContractType {
        id: "14",
        name: "PackOnUserUpdate",
        full_name: "WzComparerR2.Network.Contracts.PackOnUserUpdate",
    },
    ContractType {
        id: "15",
        name: "PackUserProfileUpdateReq",
        full_name: "WzComparerR2.Network.Contracts.PackUserProfileUpdateReq",
    },
];

pub fn contract_by_id(id: &str) -> Option<&'static ContractType> {
    CONTRACT_TYPES.iter().find(|item| item.id == id)
}

pub fn contract_by_name(name: &str) -> Option<&'static ContractType> {
    CONTRACT_TYPES.iter().find(|item| item.name == name)
}

/// 원본 `TypeNameBinder.BindToName`의 결과 (`assemblyName`은 null, `typeName`은 id).
pub fn bind_to_name(name: &str) -> Option<&'static str> {
    contract_by_name(name).map(|item| item.id)
}

/// 원본 `TypeNameBinder.BindToType`의 등록표 조회.
pub fn bind_to_type(id: &str) -> Option<&'static ContractType> {
    contract_by_id(id)
}

/// `PackGetAllUsersResp`/`PackOnUserUpdate`가 쓰는 사용자 정보.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UserInfo {
    pub client_type: i32,
    pub sid: Option<String>,
    pub uid: Option<String>,
    pub nick_name: Option<String>,
    /// `.NET DateTime`의 ISO 8601 텍스트. `2024-01-02T03:04:05Z` 형식.
    pub login_time_utc: String,
}

impl UserInfo {
    pub const TYPE_ID: &'static str = "8A";

    pub fn to_json_value(&self) -> Json {
        Json::object(vec![
            ("$type", Json::string(Self::TYPE_ID)),
            ("ClientType", Json::int(i64::from(self.client_type))),
            ("SID", option_string(&self.sid)),
            ("UID", option_string(&self.uid)),
            ("NickName", option_string(&self.nick_name)),
            ("LoginTimeUTC", Json::string(&self.login_time_utc)),
        ])
    }

    /// `UserInfo` 객체를 읽는다. `$type`이 있으면 `8A`인지 확인한다.
    pub fn from_json_value(value: &Json) -> Result<Self, ContractError> {
        let object = value
            .as_object()
            .ok_or_else(|| ContractError("UserInfo must be an object".into()))?;
        if let Some(id) = object
            .iter()
            .find(|(key, _)| key == "$type")
            .map(|(_, value)| value)
        {
            if id.as_str() != Some(Self::TYPE_ID) {
                return Err(ContractError(format!(
                    "expected UserInfo $type 8A, got {}",
                    id.to_json_string()
                )));
            }
        }
        Ok(Self {
            client_type: required_i32(object, "ClientType")?,
            sid: optional_string(object, "SID")?,
            uid: optional_string(object, "UID")?,
            nick_name: optional_string(object, "NickName")?,
            login_time_utc: required_string(object, "LoginTimeUTC")?,
        })
    }
}

pub(crate) fn option_string(value: &Option<String>) -> Json {
    match value {
        Some(text) => Json::string(text),
        None => Json::Null,
    }
}

pub(crate) fn required_string(
    object: &[(String, Json)],
    key: &str,
) -> Result<String, ContractError> {
    match find(object, key) {
        Some(Json::String(text)) => Ok(text.clone()),
        Some(_) => Err(ContractError(format!("{key} must be a string"))),
        None => Err(ContractError(format!("missing {key}"))),
    }
}

pub(crate) fn optional_string(
    object: &[(String, Json)],
    key: &str,
) -> Result<Option<String>, ContractError> {
    match find(object, key) {
        Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(ContractError(format!("{key} must be a string or null"))),
        None => Ok(None),
    }
}

pub(crate) fn required_i32(object: &[(String, Json)], key: &str) -> Result<i32, ContractError> {
    match find(object, key) {
        Some(Json::Number(text)) => text
            .parse()
            .map_err(|_| ContractError(format!("{key} must be an integer"))),
        Some(_) => Err(ContractError(format!("{key} must be an integer"))),
        None => Err(ContractError(format!("missing {key}"))),
    }
}

pub(crate) fn find<'a>(object: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    object
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trips_ordered_objects() {
        let text = r#"{"b":1,"a":[true,null,"한"],"o":{"x":2}}"#;
        let value = Json::parse(text).unwrap();
        assert_eq!(value.to_json_string(), text);
        assert_eq!(value.get("b").and_then(Json::as_i64), Some(1));
    }

    #[test]
    fn json_decodes_escapes_and_surrogates() {
        let value = Json::parse(r#""\ud14c\uc2a4\ud130\n""#).unwrap();
        assert_eq!(value.as_str(), Some("테스터\n"));
    }

    #[test]
    fn binder_has_all_17_types() {
        assert_eq!(CONTRACT_TYPES.len(), 17);
        assert_eq!(bind_to_name("PackOnChat"), Some("10"));
        assert_eq!(bind_to_type("8A").map(|item| item.name), Some("UserInfo"));
    }
}
