//! 기존 명령을 `--daemon`/`WZ_DAEMON` 에 따라 데몬으로 돌리는 공통 길(#234).
//!
//! 명령은 [`relay`] 로 같은 이름의 `wz-app` 연산을 데몬에 맡긴다. `None` 이 오면(꺼짐, 데몬 없음,
//! `auto` 에서 쓰지 못함) 지금까지처럼 `wz-app` 함수를 프로세스 안에서 부른다. 두 길의 결과를 같은
//! 값으로 모은 뒤 한 곳에서 출력하므로 표준 출력과 저장하는 파일이 같다.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde_json::Value;
use wz_app::AppError;

use super::daemon::{relay_op, warn, DaemonMode, Relayed};

/// 데몬에 맡긴 연산의 실패.
#[derive(Debug)]
pub enum RelayError {
    /// 연산 오류. 프로세스 안에서 돌렸을 때와 같은 문장이다.
    App(AppError),
    /// `require` 인데 데몬으로 돌릴 수 없다. 종료 코드 4([`super::daemon::EXIT_DAEMON_REQUIRED`]).
    DaemonRequired(String),
}

impl std::fmt::Display for RelayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::App(err) => write!(f, "{err}"),
            Self::DaemonRequired(why) => write!(f, "데몬이 필요하다(--daemon require): {why}"),
        }
    }
}

impl std::error::Error for RelayError {}

impl From<AppError> for RelayError {
    fn from(err: AppError) -> Self {
        Self::App(err)
    }
}

/// 연산을 데몬에 맡기고 출력을 `read` 로 읽는다. 데몬을 쓰지 않으면 `None`.
///
/// `paths` 는 입력에 넣을 실제 파일·폴더 필드다. JSON 은 UTF-8 이 아닌 경로를 담지 못하므로 그런
/// 경로는 보내지 않는다(`auto` 는 프로세스 안에서 돈다).
///
/// 큰 산출물은 데몬이 이 호출 전용 임시 폴더에 쓰고, `read` 가 끝나면 그 폴더를 지운다. 산출물 파일을
/// 쓰거나 읽지 못하면 연산이 실패한 것이 아니므로 `auto` 는 프로세스 안에서 다시 한다. 데몬의 크기
/// 한도를 넘은 것도 같다.
pub fn relay<T>(
    mode: DaemonMode,
    op: &str,
    paths: &[(&str, &Path)],
    mut input: Value,
    read: impl FnOnce(Value) -> Result<T, AppError>,
) -> Result<Option<T>, RelayError> {
    if mode == DaemonMode::Off {
        return Ok(None);
    }
    for (field, path) in paths {
        // 데몬은 작업 폴더가 다르다. 상대 경로는 절대 경로로 푼 뒤에 본다(작업 폴더 이름이 UTF-8 이
        // 아닐 수도 있다).
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let Some(text) = path.to_str() else {
            let why = format!(
                "UTF-8 이 아닌 경로는 데몬에 보낼 수 없다: {}",
                path.display()
            );
            return fall_back(mode, why);
        };
        input[*field] = text.into();
    }
    let dir = ScratchDir::new();
    let output = match relay_op(mode, op, &input, &dir.0, &AtomicBool::new(false)) {
        Relayed::Done(Ok(output)) => output,
        // 산출물 파일을 쓰지 못했거나, 연산의 크기 한도가 이 명령의 한도보다 작다.
        Relayed::Done(Err(err)) if err.is_artifact_io() || err.is_over_limit() => {
            return fall_back(mode, err.message)
        }
        Relayed::Done(Err(err)) => return Err(err.into()),
        Relayed::Required(why) => return Err(RelayError::DaemonRequired(why)),
        Relayed::Local => return Ok(None),
    };
    match read(output) {
        Ok(value) => Ok(Some(value)),
        Err(err) => fall_back(mode, err.message),
    }
}

/// 데몬 결과를 쓰지 못한다. `auto` 는 까닭을 알리고 프로세스 안에서, `require` 는 멈춘다.
pub fn fall_back<T>(mode: DaemonMode, why: String) -> Result<Option<T>, RelayError> {
    if mode == DaemonMode::Require {
        return Err(RelayError::DaemonRequired(why));
    }
    warn(&format!("데몬을 쓰지 않고 실행한다: {why}"));
    Ok(None)
}

/// 연산 출력에서 산출물 `field` 를 떼어 바이트로 읽는다. 나머지 출력은 그대로 둔다.
pub fn take_artifact(output: &mut Value, field: &str) -> Result<Vec<u8>, AppError> {
    let artifact = output
        .as_object_mut()
        .and_then(|map| map.remove(field))
        .ok_or_else(|| AppError::internal(format!("데몬 응답에 {field} 가 없다")))?;
    wz_app::read_artifact(&artifact)
}

/// 출력 하나와 산출물 하나로 된 연산을 읽는다: 산출물을 뗀 출력과 그 바이트.
pub fn with_artifact(field: &str) -> impl FnOnce(Value) -> Result<(Value, Vec<u8>), AppError> + '_ {
    move |mut output| {
        let bytes = take_artifact(&mut output, field)?;
        Ok((output, bytes))
    }
}

/// 연산 출력을 `wz-app` 의 출력 타입으로 읽는다. 필드 순서와 `f32` 표기를 그대로 살려야 할 때 쓴다.
pub fn typed<T: serde::de::DeserializeOwned>(output: Value) -> Result<T, AppError> {
    serde_json::from_value(output)
        .map_err(|err| AppError::internal(format!("데몬 응답을 읽지 못했다: {err}")))
}

/// 호출마다 다른 임시 폴더 이름. 폴더는 데몬이 큰 산출물을 쓸 때만 만들고, 버릴 때 지운다.
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        Self(std::env::temp_dir().join(format!(
            "wzcr-cli-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 데몬 응답의 실수는 읽었다가 다시 써도 같은 글자여야 한다(serde_json `float_roundtrip`).
    #[test]
    fn floats_survive_a_json_round_trip() {
        let text = "1011883.7002186365";
        let value: Value = serde_json::from_str(text).unwrap();
        assert_eq!(value.to_string(), text);
    }

    /// 산출물을 읽지 못하면 `auto` 는 프로세스 안에서 다시 하고, `require` 는 종료 코드 4 로 멈춘다.
    #[test]
    fn unusable_results_follow_the_mode() {
        let auto = fall_back::<()>(DaemonMode::Auto, "까닭".into());
        assert!(matches!(auto, Ok(None)));
        let required = fall_back::<()>(DaemonMode::Require, "까닭".into());
        assert!(matches!(required, Err(RelayError::DaemonRequired(why)) if why == "까닭"));
    }
}
