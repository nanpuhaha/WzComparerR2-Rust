//! JSON-RPC 2.0 메시지와 이 프로토콜의 메서드·오류 코드.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// IPC 프로토콜 버전. 메시지 모양이 바뀌면 올린다. `hello` 에서 서로 다르면 연결을 쓰지 않는다.
pub const PROTOCOL_VERSION: u32 = 1;

/// 메서드 이름.
pub mod method {
    /// 버전·레지스트리 해시 확인. 연결마다 처음 한 번.
    pub const HELLO: &str = "hello";
    /// 연산 실행. 결과는 연산 출력 JSON 그대로.
    pub const CALL: &str = "call";
    /// 진행 중인 `call` 취소(알림).
    pub const CANCEL: &str = "cancel";
    /// 데몬 → 클라이언트 진행률·하트비트(알림).
    pub const PROGRESS: &str = "$/progress";
    /// 엔진 통계.
    pub const STATS: &str = "stats";
    /// 진행 중인 호출이 끝나길 기다린 뒤 열린 아카이브를 모두 닫는다.
    pub const RELOAD: &str = "reload";
    /// 데몬 종료.
    pub const SHUTDOWN: &str = "shutdown";
    /// 클라이언트 → 데몬: 이 연결을 더 쓰지 않는다(알림). 수신기는 연결을 닫는다.
    pub const BYE: &str = "$/bye";
}

/// 오류 코드. -32768..=-32000 은 JSON-RPC 예약 범위이고, 이 프로토콜 몫은 -32000 아래다.
pub mod error_code {
    /// JSON 이 아니다.
    pub const PARSE_ERROR: i64 = -32700;
    /// JSON-RPC 요청 모양이 아니다.
    pub const INVALID_REQUEST: i64 = -32600;
    /// 모르는 메서드.
    pub const METHOD_NOT_FOUND: i64 = -32601;
    /// 매개변수가 틀렸다.
    pub const INVALID_PARAMS: i64 = -32602;
    /// 데몬 내부 오류.
    pub const INTERNAL_ERROR: i64 = -32603;
    /// 한 줄이 [`crate::MAX_FRAME`] 을 넘었다. 보낸 뒤 연결을 닫는다.
    pub const FRAME_TOO_LARGE: i64 = -32001;
    /// `hello` 에서 프로토콜 버전이나 레지스트리 해시가 다르다.
    pub const VERSION_MISMATCH: i64 = -32002;
    /// `hello` 전에 다른 메서드를 불렀다.
    pub const NOT_INITIALIZED: i64 = -32003;
    /// 연산이 오류로 끝났다. `data` 에 `wz-app` 의 `AppError` JSON 이 있다.
    pub const OPERATION_FAILED: i64 = -32010;
    /// 결과가 한 줄 상한을 넘어 파일로 넘겼다. `data.path` 의 JSON 이 결과이고, 클라이언트가 읽고 지운다.
    pub const RESULT_IN_FILE: i64 = -32011;
}

/// 요청(또는 `id` 가 없으면 알림).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// 항상 `"2.0"`.
    pub jsonrpc: String,
    /// 요청 식별자. 알림이면 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    /// 메서드 이름.
    pub method: String,
    /// 매개변수.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub params: Value,
}

impl Request {
    /// `id` 가 있는 요청.
    #[must_use]
    pub fn new(id: u64, method: &str, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: Some(Value::from(id)),
            method: method.into(),
            params,
        }
    }

    /// 응답을 기대하지 않는 알림.
    #[must_use]
    pub fn notification(method: &str, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: None,
            method: method.into(),
            params,
        }
    }
}

/// 응답. `result` 와 `error` 중 하나만 있다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// 항상 `"2.0"`.
    pub jsonrpc: String,
    /// 요청의 `id`. 요청을 읽지 못했으면 `null`.
    pub id: Value,
    /// 성공 결과.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// 실패.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    /// 성공 응답.
    #[must_use]
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// 실패 응답.
    #[must_use]
    pub fn err(id: Value, error: RpcError) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(error),
        }
    }
}

/// JSON-RPC 오류 객체.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcError {
    /// [`error_code`] 의 값.
    pub code: i64,
    /// 사람이 읽는 설명.
    pub message: String,
    /// 덧붙일 자료.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    /// 자료 없는 오류.
    #[must_use]
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// 자료를 붙인다.
    #[must_use]
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

/// 받은 한 줄을 요청·알림·응답으로 나눈다.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// `method` 가 있는 메시지(요청 또는 알림).
    Request(Request),
    /// `result` 나 `error` 가 있는 메시지.
    Response(Response),
}

impl Incoming {
    /// 한 줄을 해석한다. JSON 이 아니면 [`error_code::PARSE_ERROR`],
    /// JSON-RPC 모양이 아니면 [`error_code::INVALID_REQUEST`] 오류다.
    ///
    /// # Errors
    /// 위 두 경우.
    pub fn parse(line: &[u8]) -> Result<Self, RpcError> {
        let value: Value = serde_json::from_slice(line)
            .map_err(|err| RpcError::new(error_code::PARSE_ERROR, err.to_string()))?;
        let Value::Object(object) = &value else {
            return Err(invalid("메시지는 JSON 객체여야 한다"));
        };
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Err(invalid("jsonrpc 는 \"2.0\" 이어야 한다"));
        }
        if object.contains_key("method") {
            serde_json::from_value(value)
                .map(Incoming::Request)
                .map_err(|err| invalid(&err.to_string()))
        } else if object.contains_key("result") || object.contains_key("error") {
            serde_json::from_value(value)
                .map(Incoming::Response)
                .map_err(|err| invalid(&err.to_string()))
        } else {
            Err(invalid("method·result·error 가 모두 없다"))
        }
    }
}

fn invalid(message: &str) -> RpcError {
    RpcError::new(error_code::INVALID_REQUEST, message)
}

/// `hello` 매개변수.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloParams {
    /// [`PROTOCOL_VERSION`].
    pub protocol: u32,
    /// 클라이언트가 아는 연산 레지스트리의 해시(`wz ops --json` 의 sha256).
    pub registry_hash: String,
    /// 클라이언트 프로그램 버전(로그용).
    pub client_version: String,
}

/// `hello` 결과.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloResult {
    /// 데몬의 [`PROTOCOL_VERSION`].
    pub protocol: u32,
    /// 데몬 레지스트리의 해시.
    pub registry_hash: String,
    /// 데몬 프로그램 버전.
    pub daemon_version: String,
    /// 데몬 프로세스 ID.
    pub pid: u32,
}

/// `call` 매개변수.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallParams {
    /// 연산 이름(`node.get`).
    pub op: String,
    /// 연산 입력 JSON.
    #[serde(default = "empty_object")]
    pub input: Value,
    /// 큰 산출물을 쓸 디렉터리. 없으면 데몬의 기본 위치.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_dir: Option<String>,
}

fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// `cancel` 매개변수.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CancelParams {
    /// 취소할 `call` 요청의 `id`.
    pub id: Value,
}

/// `$/progress` 매개변수. 하트비트는 `message` 가 없다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressParams {
    /// 진행 중인 `call` 요청의 `id`.
    pub id: Value,
    /// 진행 상황 설명.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_requests_notifications_and_responses() {
        let req = Incoming::parse(br#"{"jsonrpc":"2.0","id":1,"method":"hello","params":{}}"#);
        assert!(matches!(
            req,
            Ok(Incoming::Request(Request { id: Some(_), .. }))
        ));
        let note = Incoming::parse(br#"{"jsonrpc":"2.0","method":"cancel","params":{"id":1}}"#);
        assert!(matches!(
            note,
            Ok(Incoming::Request(Request { id: None, .. }))
        ));
        let resp = Incoming::parse(br#"{"jsonrpc":"2.0","id":1,"result":{"a":1}}"#);
        assert!(matches!(resp, Ok(Incoming::Response(_))));
    }

    #[test]
    fn rejects_bad_messages_with_jsonrpc_codes() {
        let code = |line: &[u8]| Incoming::parse(line).err().map(|e| e.code);
        assert_eq!(code(b"{not json"), Some(error_code::PARSE_ERROR));
        assert_eq!(code(b"[1]"), Some(error_code::INVALID_REQUEST));
        assert_eq!(
            code(br#"{"jsonrpc":"1.0","method":"x"}"#),
            Some(error_code::INVALID_REQUEST)
        );
        assert_eq!(
            code(br#"{"jsonrpc":"2.0"}"#),
            Some(error_code::INVALID_REQUEST)
        );
    }

    #[test]
    fn serializes_without_empty_fields() {
        let note = Request::notification(method::CANCEL, json!({ "id": 3 }));
        assert_eq!(
            serde_json::to_value(&note).ok(),
            Some(json!({ "jsonrpc": "2.0", "method": "cancel", "params": { "id": 3 } }))
        );
        let ok = Response::ok(json!(1), json!(null));
        assert_eq!(
            serde_json::to_value(&ok).ok(),
            Some(json!({ "jsonrpc": "2.0", "id": 1, "result": null }))
        );
    }
}
