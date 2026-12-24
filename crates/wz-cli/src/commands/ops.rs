//! `wz ops`, `wz call` — `wz-app` 연산 레지스트리를 그대로 노출한다(ADR-0007).
//!
//! MCP 도구와 데몬 IPC 가 같은 이름·스키마를 쓰므로, 에이전트는 `wz ops --json` 하나로 무엇을
//! 부를 수 있는지 알 수 있다.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use wz_app::{AppError, ArtifactPolicy, Engine, OpContext, Registry};

use super::daemon::{self, DaemonMode};

/// `wz ops`: 연산 목록. `--json` 이면 이름·메타·입력/출력 JSON Schema.
pub fn cmd_ops(json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let described = Registry::builtin().describe()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&described)?);
    } else {
        let width = described.iter().map(|d| d.name.len()).max().unwrap_or(0);
        for d in &described {
            println!("{:width$}  {}", d.name, d.meta.summary);
        }
    }
    Ok(())
}

/// `wz call <op> --input <json>`: 연산 하나를 실행하고 결과 JSON 을 출력한다.
///
/// `--input` 은 JSON 문자열, `@파일`, 또는 `-`(표준 입력). 실패하면 `{"error": {...}}` 를
/// 표준 출력에 쓰고 오류 코드에 맞는 종료 코드(2 입력, 3 없음, 1 기타)로 끝낸다.
/// 데몬이 필요한데(`--daemon require`) 쓸 수 없으면 종료 코드 4.
pub fn cmd_call(op: &str, input: &str, artifact_dir: Option<&Path>, mode: DaemonMode) -> ! {
    let outcome = match parse_input(input) {
        Ok(value) => {
            let dir = artifact_dir.map_or_else(default_artifact_dir, Path::to_path_buf);
            daemon::run_op(mode, op, value, &dir, |value| call_local(op, value, &dir))
        }
        Err(err) => daemon::Outcome::Done(Err(err)),
    };
    let code = match outcome {
        daemon::Outcome::Done(Ok(value)) => {
            println!("{}", pretty(&value));
            0
        }
        daemon::Outcome::Done(Err(err)) => {
            println!("{}", pretty(&serde_json::json!({ "error": err })));
            err.code.exit_code()
        }
        daemon::Outcome::DaemonRequired(why) => {
            eprintln!("wz: 데몬이 필요하다(--daemon require): {why}");
            daemon::EXIT_DAEMON_REQUIRED
        }
    };
    std::process::exit(code)
}

fn parse_input(input: &str) -> Result<serde_json::Value, AppError> {
    let text = read_input(input)?;
    serde_json::from_str(&text)
        .map_err(|err| AppError::invalid_input(format!("--input 이 JSON 이 아니다: {err}")))
}

fn call_local(
    op: &str,
    value: serde_json::Value,
    dir: &Path,
) -> Result<serde_json::Value, AppError> {
    let cx = OpContext::new(Arc::new(AtomicBool::new(false)), ArtifactPolicy::new(dir));
    Registry::builtin().dispatch(&Engine::default(), op, value, &cx)
}

#[cfg(test)]
fn call(op: &str, input: &str, artifact_dir: Option<&Path>) -> Result<serde_json::Value, AppError> {
    let dir = artifact_dir.map_or_else(default_artifact_dir, Path::to_path_buf);
    call_local(op, parse_input(input)?, &dir)
}

fn read_input(input: &str) -> Result<String, AppError> {
    if input == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|err| AppError::invalid_input(format!("표준 입력을 읽지 못했다: {err}")))?;
        return Ok(text);
    }
    if let Some(path) = input.strip_prefix('@') {
        return std::fs::read_to_string(path)
            .map_err(|err| AppError::invalid_input(format!("{path}: {err}")));
    }
    Ok(input.to_owned())
}

/// 기존 명령이 `wz-app` 연산을 프로세스 안에서 부를 때 쓰는 문맥(취소 없음, 기본 산출물 위치).
pub(crate) fn local_context() -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(default_artifact_dir()),
    )
}

pub(crate) fn default_artifact_dir() -> PathBuf {
    std::env::temp_dir().join("wzcr-artifacts")
}

fn pretty(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_app::ErrorCode;

    #[test]
    fn unknown_operation_is_a_usage_error() {
        let err = call("nope", "{}", None).unwrap_err();
        assert_eq!(err.code, ErrorCode::UnknownOperation);
        assert_eq!(err.code.exit_code(), 2);
    }

    #[test]
    fn bad_json_is_invalid_input() {
        let err = call("engine.stats", "{", None).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }

    #[test]
    fn engine_stats_runs() {
        let value = call("engine.stats", "{}", None).unwrap();
        assert_eq!(value["open_archives"], 0);
    }
}
