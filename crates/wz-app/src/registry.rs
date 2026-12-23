//! 이름으로 연산을 찾고 JSON 으로 호출하는 입구. 데몬과 MCP 는 이것만 쓴다.

use std::panic::{catch_unwind, AssertUnwindSafe};

use serde::Serialize;
use serde_json::Value;

use crate::{AppError, Engine, ErrorCode, OpContext, OpMeta, Operation};

/// 연산 입력 중 실제 파일·폴더 경로인 최상위 필드([`Operation::FILESYSTEM_FIELDS`]). 모르는 연산은
/// 빈 목록이다.
///
/// 데몬 중계는 이 필드를 호출한 프로세스 기준 절대 경로로 바꿔 보내고(작업 디렉터리가 다르다),
/// 원격 MCP 는 이 필드가 허용한 데이터 폴더 아래인지 본다.
#[must_use]
pub fn filesystem_fields(op: &str) -> &'static [&'static str] {
    Registry::builtin()
        .get(op)
        .map_or(&[], OpEntry::filesystem_fields)
}

/// 타입이 지워진 연산 하나.
#[derive(Debug, Clone, Copy)]
pub struct OpEntry {
    /// 안정 이름.
    pub name: &'static str,
    meta: fn() -> OpMeta,
    filesystem_fields: &'static [&'static str],
    input_schema: fn() -> Value,
    output_schema: fn() -> Value,
    run: fn(&Engine, Value, &OpContext) -> Result<Value, AppError>,
}

impl OpEntry {
    /// 연산 타입에서 만든다.
    #[must_use]
    pub const fn of<O: Operation>() -> Self {
        Self {
            name: O::NAME,
            meta: O::meta,
            filesystem_fields: O::FILESYSTEM_FIELDS,
            input_schema: schema::<O::Input>,
            output_schema: schema::<O::Output>,
            run: run_erased::<O>,
        }
    }

    /// 메타데이터.
    #[must_use]
    pub fn meta(&self) -> OpMeta {
        (self.meta)()
    }

    /// 입력 중 파일·폴더 경로인 최상위 필드([`Operation::FILESYSTEM_FIELDS`]).
    #[must_use]
    pub fn filesystem_fields(&self) -> &'static [&'static str] {
        self.filesystem_fields
    }

    /// 입력 JSON Schema(2020-12).
    #[must_use]
    pub fn input_schema(&self) -> Value {
        (self.input_schema)()
    }

    /// 출력 JSON Schema(2020-12).
    #[must_use]
    pub fn output_schema(&self) -> Value {
        (self.output_schema)()
    }
}

fn schema<T: schemars::JsonSchema>() -> Value {
    schemars::schema_for!(T).to_value()
}

fn run_erased<O: Operation>(
    engine: &Engine,
    input: Value,
    cx: &OpContext,
) -> Result<Value, AppError> {
    let input: O::Input = serde_json::from_value(input).map_err(|err| {
        AppError::invalid_input(format!("`{}` 입력이 스키마와 맞지 않다: {err}", O::NAME))
    })?;
    let output = O::run(engine, input, cx)?;
    serde_json::to_value(output)
        .map_err(|err| AppError::internal(format!("`{}` 출력 직렬화 실패: {err}", O::NAME)))
}

/// 연산 목록.
#[derive(Debug, Clone, Copy)]
pub struct Registry {
    entries: &'static [OpEntry],
}

/// `wz ops --json` 한 줄. 표면(CLI·MCP·IPC)이 도구 목록을 만들 때 쓴다.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpDescription {
    /// 안정 이름.
    pub name: &'static str,
    /// 메타데이터.
    pub meta: OpMeta,
    /// 입력 스키마.
    pub input_schema: Value,
    /// 출력 스키마.
    pub output_schema: Value,
}

impl Registry {
    /// 내장 연산 전부([`crate::ops::ALL`]).
    #[must_use]
    pub const fn builtin() -> Self {
        Self {
            entries: crate::ops::ALL,
        }
    }

    /// 주어진 목록으로 만든다(테스트·부분 노출용).
    #[must_use]
    pub const fn new(entries: &'static [OpEntry]) -> Self {
        Self { entries }
    }

    /// 모든 연산.
    #[must_use]
    pub fn entries(&self) -> &'static [OpEntry] {
        self.entries
    }

    /// 이름으로 찾는다.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&'static OpEntry> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    /// 이름·메타·스키마 목록.
    ///
    /// # Errors
    ///
    /// 어떤 연산의 메타·스키마 생성이 패닉하면 [`ErrorCode::Internal`]. 목록을 만들다 데몬이
    /// 죽지 않게 `dispatch` 와 같이 격리한다.
    pub fn describe(&self) -> Result<Vec<OpDescription>, AppError> {
        self.entries
            .iter()
            .map(|entry| {
                catch_unwind(AssertUnwindSafe(|| OpDescription {
                    name: entry.name,
                    meta: entry.meta(),
                    input_schema: entry.input_schema(),
                    output_schema: entry.output_schema(),
                }))
                .map_err(|payload| {
                    AppError::internal(format!(
                        "연산 `{}` 의 메타·스키마 생성이 패닉했다: {}",
                        entry.name,
                        panic_message(payload.as_ref())
                    ))
                })
            })
            .collect()
    }

    /// 연산 목록의 지문(`describe()` JSON 의 sha256, 16진수).
    ///
    /// 데몬과 클라이언트가 `hello` 에서 비교한다. 이름·메타·스키마 중 하나라도 다르면 값이 달라서,
    /// 다른 빌드의 데몬에 연산을 보내지 않는다.
    ///
    /// # Errors
    ///
    /// [`Registry::describe`] 와 같다.
    pub fn fingerprint(&self) -> Result<String, AppError> {
        use sha2::{Digest, Sha256};
        let described = self.describe()?;
        let bytes = serde_json::to_vec(&described)
            .map_err(|err| AppError::internal(format!("연산 목록 직렬화 실패: {err}")))?;
        Ok(Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }

    /// 이름과 JSON 입력으로 연산을 실행한다.
    ///
    /// 연산이 패닉하면 프로세스(데몬)를 죽이지 않고 [`ErrorCode::Internal`] 로 돌려준다.
    /// 이는 패닉이 unwind 될 때만 가능하다 — 워크스페이스 릴리스 프로필이 `panic = "unwind"` 인
    /// 이유다(ADR-0007).
    ///
    /// # Errors
    ///
    /// 이름이 없으면 [`ErrorCode::UnknownOperation`], 시작 전에 취소됐으면
    /// [`ErrorCode::Cancelled`], 그 밖에는 연산이 돌려준 오류.
    pub fn dispatch(
        &self,
        engine: &Engine,
        name: &str,
        input: Value,
        cx: &OpContext,
    ) -> Result<Value, AppError> {
        let entry = self.get(name).ok_or_else(|| {
            AppError::new(
                ErrorCode::UnknownOperation,
                format!("알 수 없는 연산 `{name}`"),
            )
        })?;
        cx.check_cancelled()?;
        match catch_unwind(AssertUnwindSafe(|| (entry.run)(engine, input, cx))) {
            Ok(result) => result,
            Err(payload) => Err(AppError::internal(format!(
                "연산 `{name}` 이 패닉했다: {}",
                panic_message(payload.as_ref())
            ))),
        }
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message
    } else {
        "(메시지 없음)"
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use serde::{Deserialize, Serialize};
    use serde_json::json;

    use super::*;
    use crate::{ArtifactPolicy, Cost, Effect, Needs, Surfaces};

    #[derive(Deserialize, schemars::JsonSchema)]
    struct EchoInput {
        text: String,
    }

    #[derive(Serialize, schemars::JsonSchema)]
    struct EchoOutput {
        text: String,
    }

    fn meta() -> OpMeta {
        OpMeta {
            summary: "test",
            effect: Effect::ReadOnly,
            cost: Cost::Instant,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    struct Echo;
    impl Operation for Echo {
        const NAME: &'static str = "test.echo";
        type Input = EchoInput;
        type Output = EchoOutput;
        fn meta() -> OpMeta {
            meta()
        }
        fn run(_: &Engine, input: EchoInput, _: &OpContext) -> Result<EchoOutput, AppError> {
            Ok(EchoOutput { text: input.text })
        }
    }

    struct Boom;
    impl Operation for Boom {
        const NAME: &'static str = "test.boom";
        type Input = EchoInput;
        type Output = EchoOutput;
        fn meta() -> OpMeta {
            meta()
        }
        fn run(_: &Engine, input: EchoInput, _: &OpContext) -> Result<EchoOutput, AppError> {
            panic!("일부러 낸 패닉: {}", input.text);
        }
    }

    static TEST_OPS: &[OpEntry] = &[OpEntry::of::<Echo>(), OpEntry::of::<Boom>()];

    fn cx(cancelled: bool) -> OpContext {
        OpContext::new(
            Arc::new(AtomicBool::new(cancelled)),
            ArtifactPolicy::new(std::env::temp_dir()),
        )
    }

    #[test]
    fn dispatches_by_name() {
        let registry = Registry::new(TEST_OPS);
        let out = registry
            .dispatch(
                &Engine::default(),
                "test.echo",
                json!({"text": "hi"}),
                &cx(false),
            )
            .unwrap();
        assert_eq!(out, json!({"text": "hi"}));
    }

    #[test]
    fn rejects_unknown_names_and_bad_input() {
        let registry = Registry::new(TEST_OPS);
        let engine = Engine::default();
        let err = registry
            .dispatch(&engine, "nope", json!({}), &cx(false))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::UnknownOperation);
        let err = registry
            .dispatch(&engine, "test.echo", json!({"text": 1}), &cx(false))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }

    #[test]
    fn panics_become_internal_errors_and_the_engine_keeps_working() {
        let registry = Registry::new(TEST_OPS);
        let engine = Engine::default();
        let err = registry
            .dispatch(&engine, "test.boom", json!({"text": "x"}), &cx(false))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert!(err.message.contains("일부러 낸 패닉: x"), "{}", err.message);
        // 같은 Engine 으로 다음 호출이 정상 동작한다.
        let out = registry
            .dispatch(&engine, "test.echo", json!({"text": "ok"}), &cx(false))
            .unwrap();
        assert_eq!(out, json!({"text": "ok"}));
        assert_eq!(engine.stats().open_archives, 0);
    }

    #[test]
    fn cancelled_calls_do_not_start() {
        let registry = Registry::new(TEST_OPS);
        let err = registry
            .dispatch(
                &Engine::default(),
                "test.echo",
                json!({"text": "hi"}),
                &cx(true),
            )
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Cancelled);
    }

    #[test]
    fn builtin_names_are_unique_and_dotted() {
        let entries = Registry::builtin().entries();
        assert!(!entries.is_empty());
        for (index, entry) in entries.iter().enumerate() {
            assert!(entry.name.contains('.'), "{}", entry.name);
            assert!(
                entries[index + 1..]
                    .iter()
                    .all(|other| other.name != entry.name),
                "중복 이름 {}",
                entry.name
            );
        }
    }

    struct BadMeta;
    impl Operation for BadMeta {
        const NAME: &'static str = "test.bad_meta";
        type Input = EchoInput;
        type Output = EchoOutput;
        fn meta() -> OpMeta {
            panic!("메타 패닉");
        }
        fn run(_: &Engine, input: EchoInput, _: &OpContext) -> Result<EchoOutput, AppError> {
            Ok(EchoOutput { text: input.text })
        }
    }

    #[test]
    fn describe_isolates_panicking_metadata() {
        static OPS: &[OpEntry] = &[OpEntry::of::<Echo>(), OpEntry::of::<BadMeta>()];
        let err = Registry::new(OPS).describe().unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert!(err.message.contains("test.bad_meta"), "{}", err.message);
    }

    #[test]
    fn describe_includes_schemas() {
        let described = Registry::new(TEST_OPS).describe().unwrap();
        let echo = &described[0];
        assert_eq!(echo.name, "test.echo");
        assert_eq!(echo.input_schema["properties"]["text"]["type"], "string");
        assert_eq!(echo.output_schema["required"], json!(["text"]));
    }

    /// 연산이 정한 파일 경로 필드는 입력 스키마의 문자열 필드다(이름이 틀리면 중계가 아무것도
    /// 바꾸지 않는다). 기본값 `root` 는 그 필드가 없는 연산(`engine.stats` 등)에서는 쓰이지 않는다.
    #[test]
    fn declared_filesystem_fields_are_string_inputs() {
        for entry in Registry::builtin().entries() {
            let schema = entry.input_schema();
            let props = schema.get("properties").and_then(Value::as_object);
            for field in entry.filesystem_fields() {
                let prop = props.and_then(|p| p.get(*field));
                if prop.is_none() && *field == "root" && entry.filesystem_fields() == ["root"] {
                    continue;
                }
                let prop = prop.unwrap_or_else(|| panic!("{}.{field} 가 입력에 없다", entry.name));
                assert_eq!(
                    prop.get("type"),
                    Some(&Value::from("string")),
                    "{}.{field} 는 문자열이어야 한다",
                    entry.name
                );
            }
        }
        assert_eq!(super::filesystem_fields("archive.diff"), ["old", "new"]);
        assert_eq!(super::filesystem_fields("node.get"), ["root"]);
        assert!(super::filesystem_fields("no.such").is_empty());
    }

    /// 새 연산이 파일 경로 필드를 더하면 `Operation::FILESYSTEM_FIELDS` 도 정해야 한다(안전망). 설명에 파일·폴더가
    /// 들어 있고 가상 경로·오프셋이 아닌 문자열 필드를 파일 경로로 본다.
    #[test]
    fn every_filesystem_input_is_listed() {
        for op in Registry::builtin().describe().unwrap() {
            let Some(props) = op.input_schema.get("properties").and_then(Value::as_object) else {
                continue;
            };
            for (name, schema) in props {
                let text = schema
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let is_string = schema.get("type") == Some(&Value::from("string"));
                let looks_like_fs = (text.contains("파일") || text.contains("폴더"))
                    && !text.contains("가상 경로")
                    && !text.contains("오프셋");
                if is_string && looks_like_fs {
                    assert!(
                        super::filesystem_fields(op.name).contains(&name.as_str()),
                        "{}.{name} 이 FILESYSTEM_FIELDS 에 없다",
                        op.name
                    );
                }
            }
        }
    }

    #[test]
    fn fingerprint_is_stable_and_tracks_the_op_list() {
        let builtin = Registry::builtin().fingerprint().unwrap();
        assert_eq!(builtin.len(), 64);
        assert_eq!(builtin, Registry::builtin().fingerprint().unwrap());
        let test_ops = Registry::new(&TEST_OPS[..1]).fingerprint().unwrap();
        assert_ne!(builtin, test_ops);
    }
}
