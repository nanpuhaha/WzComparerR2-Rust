//! CLI·GUI 가 함께 쓰는 동기 데몬 클라이언트(ADR-0007, #182).
//!
//! 데몬은 선택이다. [`Mode::Auto`] 는 데몬이 떠 있으면 쓰고, 없으면 호출자가 프로세스 안에서
//! 돌린다. 데몬이 있는데 맞지 않으면(버전·연산 목록이 다르거나 응답이 없으면) 그 까닭을 돌려주고
//! 호출자가 프로세스 안에서 돈다. [`Mode::Require`] 는 그런 경우 실행하지 않는다. [`Mode::Off`] 는
//! 연결하지 않는다.
//!
//! tokio 를 쓰지 않는다. 연결 하나는 한 번에 요청 하나만 보내므로 호출마다 연결한다.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;
use wz_app::{filesystem_fields, AppError, Effect, ErrorCode, Registry};
use wz_ipc::{error_code, CallOptions, CallParams, HelloParams};
pub use wz_ipc::{Client, ClientError, Endpoint, HelloResult};

/// 데몬을 쓰는 방식(`--daemon`·`WZ_DAEMON`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// 떠 있으면 쓰고, 없으면 프로세스 안에서 실행
    Auto,
    /// 데몬으로만 실행. 쓸 수 없으면 실행하지 않는다
    Require,
    /// 데몬을 쓰지 않음
    Off,
}

impl Mode {
    /// `WZ_DAEMON` 값. 없거나 비었으면 `auto`.
    ///
    /// # Errors
    /// 모르는 값이면 사람이 읽을 설명.
    pub fn from_env() -> Result<Self, String> {
        match std::env::var("WZ_DAEMON").ok().as_deref().map(str::trim) {
            None | Some("" | "auto") => Ok(Self::Auto),
            Some("require") => Ok(Self::Require),
            Some("off") => Ok(Self::Off),
            Some(other) => Err(format!(
                "WZ_DAEMON 값 `{other}` 을 모른다(auto, require, off 중 하나)"
            )),
        }
    }
}

/// 데몬으로 실행하지 못한 이유.
#[derive(Debug)]
pub enum Unavailable {
    /// 데몬이 떠 있지 않다.
    NotRunning,
    /// 떠 있지만 쓸 수 없다(버전 불일치, 응답 없음, 폴더 권한 …).
    Unusable(ClientError),
}

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRunning => write!(f, "데몬이 실행 중이 아니다 (`wz daemon start`)"),
            Self::Unusable(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for Unavailable {}

/// 연산 목록이 다른(다른 빌드의) 데몬. 이 연결로는 `stats`·`shutdown` 만 쓸 수 있다.
#[derive(Debug)]
pub struct Mismatch {
    /// 데몬 프로그램 버전.
    pub daemon_version: String,
    /// 데몬 pid(알면).
    pub pid: Option<u64>,
}

/// 이 프로그램(클라이언트) 버전. `hello` 에 실어 데몬 로그에 남는다.
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

fn hello_params() -> Result<HelloParams, AppError> {
    Ok(HelloParams {
        protocol: wz_ipc::PROTOCOL_VERSION,
        registry_hash: Registry::builtin().fingerprint()?,
        client_version: CLIENT_VERSION.into(),
    })
}

/// 데몬에 연결하고 `hello` 까지 마친다.
///
/// # Errors
/// 데몬이 없으면 [`Unavailable::NotRunning`], 버전이 다르거나 응답이 없으면
/// [`Unavailable::Unusable`].
pub fn connect() -> Result<(Client, HelloResult), Unavailable> {
    match open()? {
        (client, Ok(info)) => Ok((client, info)),
        (_, Err(Mismatch { daemon_version, .. })) => {
            Err(Unavailable::Unusable(ClientError::VersionMismatch {
                ours: CLIENT_VERSION.into(),
                theirs: daemon_version,
            }))
        }
    }
}

/// 연결하고 `hello` 를 보낸다. 연산 목록만 다르면 연결을 돌려주고 `Err(Mismatch)` 로 알린다
/// (업그레이드한 `wz` 가 옛 데몬을 멈출 수 있게).
///
/// # Errors
/// [`connect`] 와 같다. 프로토콜 버전이 다르면 연결도 돌려주지 않는다.
pub fn open() -> Result<(Client, Result<HelloResult, Mismatch>), Unavailable> {
    let endpoint =
        Endpoint::for_current_user().map_err(|e| Unavailable::Unusable(ClientError::Connect(e)))?;
    let mut client = match Client::connect(&endpoint, Duration::from_secs(1)) {
        Ok(client) => client,
        Err(ClientError::Connect(err)) if is_absent(&err) => return Err(Unavailable::NotRunning),
        Err(err) => return Err(Unavailable::Unusable(err)),
    };
    let params =
        hello_params().map_err(|e| Unavailable::Unusable(ClientError::Protocol(e.message)))?;
    match client.hello(&params, Duration::from_secs(2)) {
        Ok(info) => Ok((client, Ok(info))),
        Err(ClientError::Rpc(err)) if err.code == error_code::VERSION_MISMATCH => {
            let data = err.data.unwrap_or(Value::Null);
            let protocol = data.get("protocol").and_then(Value::as_u64);
            if protocol != Some(u64::from(wz_ipc::PROTOCOL_VERSION)) {
                return Err(Unavailable::Unusable(ClientError::VersionMismatch {
                    ours: format!("protocol {}", wz_ipc::PROTOCOL_VERSION),
                    theirs: format!(
                        "protocol {}",
                        protocol.map_or("?".into(), |p| p.to_string())
                    ),
                }));
            }
            let mismatch = Mismatch {
                daemon_version: data
                    .get("daemon_version")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
                    .to_owned(),
                pid: data.get("pid").and_then(Value::as_u64),
            };
            Ok((client, Err(mismatch)))
        }
        Err(err) => Err(Unavailable::Unusable(err)),
    }
}

/// 데몬에 붙는다. 떠 있지 않으면 `wz daemon start` 로 띄운 뒤 붙는다(GUI 가 켜질 때, #183).
///
/// `wz` 는 이 프로그램 옆의 `wz`(Windows `wz.exe`)를 먼저 찾고, 없으면 `PATH` 의 `wz` 를 쓴다
/// ([`wz_program`]). 띄운 데몬은 이 프로세스가 끝나도 남는다(GUI 를 닫아도 에이전트가 계속 쓴다).
///
/// # Errors
/// 데몬이 다른 빌드이거나 응답이 없으면 [`Unavailable::Unusable`]. `wz` 를 실행하지 못했거나
/// 시작에 실패하면 그 까닭을 담은 [`Unavailable::Unusable`]
/// ([`ClientError::Connect`]).
pub fn ensure_running(wz: &Path) -> Result<HelloResult, Unavailable> {
    match connect() {
        Ok((_, info)) => return Ok(info),
        Err(Unavailable::NotRunning) => {}
        Err(other) => return Err(other),
    }
    let failed = |why: String| Unavailable::Unusable(ClientError::Connect(io::Error::other(why)));
    let output = std::process::Command::new(wz)
        .args(["daemon", "start"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|err| {
            failed(format!(
                "{} daemon start 를 실행하지 못했다: {err}",
                wz.display()
            ))
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed(format!(
            "`wz daemon start` 가 실패했다({}): {}",
            output.status,
            stderr.trim()
        )));
    }
    connect().map(|(_, info)| info)
}

/// 데몬 `stats` 를 묻는다.
///
/// # Errors
/// [`connect`] 와 같다. `stats` 요청이 실패하면 [`Unavailable::Unusable`].
pub fn daemon_stats() -> Result<Value, Unavailable> {
    let (mut client, _) = connect()?;
    client
        .request(wz_ipc::method::STATS, Value::Null, Duration::from_secs(5))
        .map_err(Unavailable::Unusable)
}

/// 데몬 안의 MCP Streamable HTTP 상태(`stats.services.mcp_http`, #185·#186).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpHttp {
    /// `daemon.toml` 의 `[mcp_http]` 가 꺼져 있다.
    Off,
    /// 켰고 데몬이 여는 중이다.
    Starting,
    /// 듣고 있다.
    Listening {
        /// `http://127.0.0.1:<포트>/mcp`.
        url: String,
        /// 토큰 파일.
        token_file: Option<String>,
    },
    /// 켰지만 열지 못했다(포트가 쓰이는 중 등).
    Failed(String),
}

impl McpHttp {
    /// 데몬 `stats` 에서 읽는다.
    #[must_use]
    pub fn from_stats(stats: &Value) -> Self {
        let http = &stats["services"]["mcp_http"];
        if http.is_null() {
            return Self::Off;
        }
        match (
            http["state"].as_str(),
            http["url"].as_str(),
            http["error"].as_str(),
        ) {
            (_, Some(url), _) => Self::Listening {
                url: url.to_owned(),
                token_file: http["token_file"].as_str().map(str::to_owned),
            },
            (_, None, Some(err)) => Self::Failed(err.to_owned()),
            (Some("starting"), None, None) => Self::Starting,
            (state, None, None) => {
                Self::Failed(format!("알 수 없는 상태 {}", state.unwrap_or("(없음)")))
            }
        }
    }

    /// `tailscale serve` 가 넘길 로컬 대상(`http://127.0.0.1:<포트>`). 듣고 있을 때만.
    #[must_use]
    pub fn serve_target(&self) -> Option<&str> {
        match self {
            Self::Listening { url, .. } => url.strip_suffix("/mcp"),
            _ => None,
        }
    }
}

/// `wz gui` 가 GUI 에 자기 실행 파일 경로를 알리는 환경 변수(#192). GUI 를 직접 실행하면 없다.
pub const CLI_PATH_ENV: &str = "WZ_CLI_PATH";

/// GUI 가 데몬을 띄울 때 쓰는 `wz` 프로그램. `WZ_CLI_PATH`(`wz gui` 가 넘긴 자기 경로)가 있는
/// 파일이면 그것, 아니면 이 프로그램과 같은 폴더의 `wz`(Windows `wz.exe`), 그것도 없으면 `PATH`
/// 에서 찾게 `wz` 를 돌려준다.
#[must_use]
pub fn wz_program() -> PathBuf {
    wz_program_from(
        std::env::var_os(CLI_PATH_ENV),
        std::env::current_exe().ok().as_deref(),
    )
}

/// [`wz_program`] 의 규칙(시험용으로 입력을 받는다).
#[must_use]
pub fn wz_program_from(
    cli_path: Option<std::ffi::OsString>,
    current_exe: Option<&Path>,
) -> PathBuf {
    if let Some(path) = cli_path
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return path;
    }
    let name = if cfg!(windows) { "wz.exe" } else { "wz" };
    current_exe
        .and_then(|exe| exe.parent().map(|dir| dir.join(name)))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// 소켓이 없거나 아무도 듣지 않는다(데몬이 없다는 평범한 경우).
fn is_absent(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::AddrNotAvailable
    )
}

/// [`relay_op`] 결과.
#[derive(Debug)]
pub enum Relayed {
    /// 데몬이 답했다(성공·연산 오류).
    Done(Result<Value, AppError>),
    /// [`Mode::Require`] 인데 데몬을 쓸 수 없다. 까닭.
    Required(String),
    /// 데몬을 쓰지 않는다. 호출자가 프로세스 안에서 돌린다. 데몬이 있었는데 쓰지 못했으면
    /// 사람에게 알릴 까닭이 들어 있다(데몬이 없을 뿐이거나 꺼짐이면 `None`).
    Local(Option<String>),
}

/// 데몬에 연산을 맡긴다. `cancel` 이 켜지면 데몬에 취소를 보낸다. 데몬을 쓰지 않을 때(꺼짐,
/// 떠 있지 않음, 읽기 전용 연산의 호출 실패)는 [`Relayed::Local`].
///
/// 파일·폴더 경로 입력([`filesystem_fields`])은 이 프로세스 기준 절대 경로로 바꿔 보낸다.
/// `artifact_dir` 은 데몬이 산출물을 쓸 폴더다.
pub fn relay_op(
    mode: Mode,
    op: &str,
    input: &Value,
    artifact_dir: &Path,
    cancel: &AtomicBool,
) -> Relayed {
    relay_op_traced(mode, op, input, artifact_dir, cancel).relayed
}

/// [`relay_op_traced`] 의 결과.
#[derive(Debug)]
pub struct Traced {
    /// 중계 결과.
    pub relayed: Relayed,
    /// 이 요청에 쓴 연결이 `hello` 로 받은 데몬 pid(연결하지 않았으면 `None`). 데몬이 바뀌었는지
    /// 따로 묻지 않고 알 수 있다.
    pub daemon_pid: Option<u32>,
}

/// [`relay_op`] 과 같고, 요청을 받은 데몬의 pid 도 돌려준다.
pub fn relay_op_traced(
    mode: Mode,
    op: &str,
    input: &Value,
    artifact_dir: &Path,
    cancel: &AtomicBool,
) -> Traced {
    // 읽기만 하는 연산은 다시 돌려도 안전하다. 파일을 쓰는 연산은 결과가 불확실하다.
    let read_only = Registry::builtin()
        .get(op)
        .is_some_and(|entry| entry.meta().effect == Effect::ReadOnly);
    let params = CallParams {
        op: op.into(),
        input: with_absolute_paths(op, input.clone()),
        artifact_dir: Some(absolute(artifact_dir).to_string_lossy().into_owned()),
    };
    let pid = std::cell::Cell::new(None);
    let relayed = relay_with(mode, &params, read_only, cancel, || {
        connect().map(|(client, info)| {
            pid.set(Some(info.pid));
            client
        })
    });
    Traced {
        relayed,
        daemon_pid: pid.get(),
    }
}

/// 연결 하나로 `call` 하나를 보내는 쪽. 시험에서는 가짜로 바꾼다.
trait Caller {
    fn call(&mut self, params: &CallParams, cancel: &AtomicBool) -> Result<Value, ClientError>;
}

impl Caller for Client {
    fn call(&mut self, params: &CallParams, cancel: &AtomicBool) -> Result<Value, ClientError> {
        self.call_cancellable(params, CallOptions::default(), cancel, |_| {})
    }
}

/// [`relay_op`] 의 규칙. 연결은 `connect` 로 한다(꺼짐이면 부르지 않는다).
fn relay_with<C: Caller>(
    mode: Mode,
    params: &CallParams,
    read_only: bool,
    cancel: &AtomicBool,
    connect: impl FnOnce() -> Result<C, Unavailable>,
) -> Relayed {
    if mode == Mode::Off {
        return Relayed::Local(None);
    }
    let mut client = match connect() {
        Ok(client) => client,
        Err(why) => {
            return match (mode, &why) {
                (Mode::Require, _) => Relayed::Required(why.to_string()),
                (_, Unavailable::NotRunning) => Relayed::Local(None),
                (_, Unavailable::Unusable(_)) => {
                    Relayed::Local(Some(format!("데몬을 쓰지 않고 실행한다: {why}")))
                }
            };
        }
    };
    match client.call(params, cancel) {
        Ok(value) => Relayed::Done(Ok(value)),
        Err(ClientError::Rpc(err)) if err.code == error_code::RESULT_IN_FILE => {
            Relayed::Done(read_result_file(err.data.as_ref()))
        }
        Err(ClientError::Rpc(err)) if err.code == error_code::OPERATION_FAILED => {
            let app = err
                .data
                .and_then(|d| serde_json::from_value::<AppError>(d).ok())
                .unwrap_or_else(|| AppError::internal(err.message));
            Relayed::Done(Err(app))
        }
        Err(err) if mode == Mode::Require => Relayed::Required(err.to_string()),
        Err(_) if cancel.load(Ordering::Relaxed) => {
            Relayed::Done(Err(AppError::new(ErrorCode::Cancelled, "취소됐다")))
        }
        Err(err) if read_only => Relayed::Local(Some(format!(
            "데몬 호출이 실패해 프로세스 안에서 다시 실행한다: {err}"
        ))),
        Err(err) => Relayed::Done(Err(AppError::internal(format!(
            "데몬 호출이 실패했다(결과가 불확실해 다시 실행하지 않는다): {err}"
        )))),
    }
}

/// 데몬은 작업 디렉터리가 다르다. 연산 입력 중 실제 파일·폴더 경로인 필드를 이 프로세스 기준
/// 절대 경로로 바꿔 보낸다. 가상 경로(`node.get` 의 `path` 등)는 건드리지 않는다.
#[must_use]
pub fn with_absolute_paths(op: &str, mut input: Value) -> Value {
    if let Value::Object(map) = &mut input {
        for field in filesystem_fields(op) {
            if let Some(Value::String(text)) = map.get_mut(*field) {
                let path = Path::new(text.as_str());
                if !text.is_empty() && path.is_relative() {
                    *text = absolute(path).to_string_lossy().into_owned();
                }
            }
        }
    }
    input
}

/// 데몬이 상한을 넘는 결과를 파일로 넘겼다. 읽고 지운다.
fn read_result_file(data: Option<&Value>) -> Result<Value, AppError> {
    let path = data
        .and_then(|d| d.get("path"))
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| AppError::internal("데몬이 결과 파일 경로를 주지 않았다"))?;
    let bytes = std::fs::read(&path)
        .map_err(|err| AppError::internal(format!("{}: {err}", path.display())))?;
    let _ = std::fs::remove_file(&path);
    serde_json::from_slice(&bytes)
        .map_err(|err| AppError::internal(format!("{}: {err}", path.display())))
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_filesystem_fields_become_absolute() {
        let out = with_absolute_paths(
            "node.get",
            serde_json::json!({ "root": "Data", "path": "Item/01000000.img" }),
        );
        assert!(Path::new(out["root"].as_str().unwrap()).is_absolute());
        assert_eq!(out["path"], "Item/01000000.img", "가상 경로는 그대로");
        // 이미 절대 경로인 값은 그대로 둔다(Windows 는 드라이브가 있어야 절대 경로다).
        let fixed = std::env::temp_dir().join("b.wz").display().to_string();
        let out = with_absolute_paths(
            "archive.diff",
            serde_json::json!({ "old": "a.wz", "new": fixed, "old_offset": 5 }),
        );
        assert!(Path::new(out["old"].as_str().unwrap()).is_absolute());
        assert_eq!(out["new"], fixed.as_str());
        assert_eq!(out["old_offset"], 5);
        let out = with_absolute_paths("archive.detect", serde_json::json!({ "path": "c.wz" }));
        assert!(Path::new(out["path"].as_str().unwrap()).is_absolute());
    }

    /// 연결 시도를 세고, 정한 오류(없으면 성공)를 돌려주는 가짜 데몬.
    struct Fake {
        calls: std::rc::Rc<std::cell::Cell<u32>>,
        fail: Option<fn() -> ClientError>,
    }

    impl Caller for Fake {
        fn call(&mut self, _: &CallParams, _: &AtomicBool) -> Result<Value, ClientError> {
            self.calls.set(self.calls.get() + 1);
            match self.fail {
                Some(err) => Err(err()),
                None => Ok(serde_json::json!({ "ok": true })),
            }
        }
    }

    fn params() -> CallParams {
        CallParams {
            op: "node.list".into(),
            input: serde_json::json!({}),
            artifact_dir: None,
        }
    }

    /// `relay_with` 를 돌리고 (결과, 연결 시도 수, call 수).
    fn run(mode: Mode, read_only: bool, fail: Option<fn() -> ClientError>) -> (Relayed, u32, u32) {
        let connects = std::cell::Cell::new(0);
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let fake_calls = calls.clone();
        let relayed = relay_with(mode, &params(), read_only, &AtomicBool::new(false), || {
            connects.set(connects.get() + 1);
            Ok(Fake {
                calls: fake_calls,
                fail,
            })
        });
        (relayed, connects.get(), calls.get())
    }

    #[test]
    fn off_never_connects_and_require_does() {
        let (relayed, connects, _) = run(Mode::Off, true, None);
        assert!(matches!(relayed, Relayed::Local(None)));
        assert_eq!(connects, 0, "꺼짐이면 연결하지 않는다");
        let (relayed, connects, calls) = run(Mode::Require, true, None);
        assert!(matches!(relayed, Relayed::Done(Ok(_))));
        assert_eq!((connects, calls), (1, 1));
    }

    /// 연결·hello 뒤 호출 응답을 받지 못했다: 읽기 전용은 프로세스 안에서 다시 돌리고(까닭과 함께),
    /// 쓰는 연산은 결과가 불확실해 다시 돌리지 않는다. require 는 다시 돌리지 않는다.
    #[test]
    fn failed_calls_rerun_only_read_only_ops() {
        let closed: fn() -> ClientError = || ClientError::Closed;
        let (relayed, _, calls) = run(Mode::Auto, true, Some(closed));
        assert!(matches!(relayed, Relayed::Local(Some(_))), "{relayed:?}");
        assert_eq!(calls, 1);
        let (relayed, _, _) = run(Mode::Auto, false, Some(closed));
        assert!(
            matches!(&relayed, Relayed::Done(Err(err)) if err.message.contains("다시 실행하지 않는다")),
            "{relayed:?}"
        );
        let (relayed, _, _) = run(Mode::Require, true, Some(closed));
        assert!(matches!(relayed, Relayed::Required(_)), "{relayed:?}");
    }

    /// 데몬이 없으면 auto 는 조용히 프로세스 안에서, require 는 실행하지 않는다.
    #[test]
    fn absent_daemon_by_mode() {
        let absent = |mode| {
            relay_with::<Fake>(mode, &params(), true, &AtomicBool::new(false), || {
                Err(Unavailable::NotRunning)
            })
        };
        assert!(matches!(absent(Mode::Auto), Relayed::Local(None)));
        assert!(matches!(absent(Mode::Require), Relayed::Required(_)));
        let unusable =
            relay_with::<Fake>(Mode::Auto, &params(), true, &AtomicBool::new(false), || {
                Err(Unavailable::Unusable(ClientError::Closed))
            });
        assert!(matches!(unusable, Relayed::Local(Some(_))));
    }

    #[test]
    fn mcp_http_state_from_stats() {
        use serde_json::json;
        assert_eq!(McpHttp::from_stats(&json!({})), McpHttp::Off);
        let on = McpHttp::from_stats(&json!({ "services": { "mcp_http": {
            "url": "http://127.0.0.1:52187/mcp", "token_file": "/t" } } }));
        assert_eq!(
            on,
            McpHttp::Listening {
                url: "http://127.0.0.1:52187/mcp".into(),
                token_file: Some("/t".into())
            }
        );
        assert_eq!(on.serve_target(), Some("http://127.0.0.1:52187"));
        let failed =
            McpHttp::from_stats(&json!({ "services": { "mcp_http": { "error": "busy" } } }));
        assert_eq!(failed, McpHttp::Failed("busy".into()));
        assert_eq!(failed.serve_target(), None);
        let starting =
            McpHttp::from_stats(&json!({ "services": { "mcp_http": { "state": "starting" } } }));
        assert_eq!(starting, McpHttp::Starting);
        assert_eq!(starting.serve_target(), None);
    }

    #[test]
    fn wz_program_prefers_the_launcher_path() {
        let dir = std::env::temp_dir().join(format!("wz-client-prog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = if cfg!(windows) { "wz.exe" } else { "wz" };
        let launcher = dir.join("launcher-wz");
        std::fs::write(&launcher, b"").unwrap();
        let gui_dir = dir.join("gui");
        std::fs::create_dir_all(&gui_dir).unwrap();
        let gui = gui_dir.join("wz-gui");
        // 런처가 알려 준 경로가 먼저다.
        assert_eq!(
            wz_program_from(Some(launcher.clone().into_os_string()), Some(&gui)),
            launcher
        );
        // 없는 파일·빈 값이면 GUI 옆, 그것도 없으면 이름만(PATH).
        assert_eq!(
            wz_program_from(Some(dir.join("nope").into_os_string()), Some(&gui)),
            PathBuf::from(name)
        );
        std::fs::write(gui_dir.join(name), b"").unwrap();
        assert_eq!(
            wz_program_from(Some(std::ffi::OsString::new()), Some(&gui)),
            gui_dir.join(name)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
