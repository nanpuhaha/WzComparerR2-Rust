//! `wz daemon run|start|stop|status` 와 `--daemon auto|require|off` 실행기(ADR-0007, #60).
//!
//! 데몬은 선택이다. `auto`(기본)는 데몬이 떠 있으면 쓰고, 없으면 조용히 프로세스 안에서 돈다.
//! 데몬이 있는데 맞지 않으면(버전·연산 목록이 다르거나 응답이 없으면) stderr 에 경고하고 프로세스
//! 안에서 돈다. `require` 는 그런 경우 실행하지 않고 종료 코드 4 로 끝낸다. `off` 는 연결하지 않는다.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::daemon_config::Overrides;
use serde_json::Value;
use wz_app::{AppError, Effect, Registry};
use wz_ipc::{
    error_code, method, CallOptions, CallParams, Client, ClientError, Endpoint, HelloParams,
    HelloResult,
};

/// 데몬이 필요하지만 쓸 수 없을 때의 종료 코드.
pub const EXIT_DAEMON_REQUIRED: i32 = 4;

/// `--daemon` 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum DaemonMode {
    /// 떠 있으면 쓰고, 없으면 프로세스 안에서 실행
    Auto,
    /// 데몬으로만 실행. 쓸 수 없으면 종료 코드 4
    Require,
    /// 데몬을 쓰지 않음
    Off,
}

impl DaemonMode {
    /// `--daemon` 이 없으면 `WZ_DAEMON`, 그것도 없으면 `auto`.
    pub fn resolve(flag: Option<Self>) -> Result<Self, String> {
        if let Some(mode) = flag {
            return Ok(mode);
        }
        match std::env::var("WZ_DAEMON").ok().as_deref().map(str::trim) {
            None | Some("") | Some("auto") => Ok(Self::Auto),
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

fn hello_params() -> Result<HelloParams, AppError> {
    Ok(HelloParams {
        protocol: wz_ipc::PROTOCOL_VERSION,
        registry_hash: Registry::builtin().fingerprint()?,
        client_version: env!("CARGO_PKG_VERSION").into(),
    })
}

/// 데몬에 연결하고 `hello` 까지 마친다.
pub fn connect() -> Result<(Client, HelloResult), Unavailable> {
    match open()? {
        (client, Ok(info)) => Ok((client, info)),
        (_, Err(Mismatch { daemon_version, .. })) => {
            Err(Unavailable::Unusable(ClientError::VersionMismatch {
                ours: env!("CARGO_PKG_VERSION").into(),
                theirs: daemon_version,
            }))
        }
    }
}

/// 연산 목록이 다른(다른 빌드의) 데몬. 이 연결로는 `stats`·`shutdown` 만 쓸 수 있다.
#[derive(Debug)]
pub struct Mismatch {
    /// 데몬 프로그램 버전.
    pub daemon_version: String,
    /// 데몬 pid(알면).
    pub pid: Option<u64>,
}

/// 연결하고 `hello` 를 보낸다. 연산 목록만 다르면 연결을 돌려주고 `Err(Mismatch)` 로 알린다
/// (업그레이드한 `wz` 가 옛 데몬을 멈출 수 있게).
fn open() -> Result<(Client, Result<HelloResult, Mismatch>), Unavailable> {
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

/// 소켓이 없거나 아무도 듣지 않는다(데몬이 없다는 평범한 경우).
fn is_absent(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::AddrNotAvailable
    )
}

/// `wz call` 실행 결과.
pub enum Outcome {
    /// 연산 결과(성공·연산 오류).
    Done(Result<Value, AppError>),
    /// `require` 인데 데몬을 쓸 수 없다.
    DaemonRequired(String),
}

/// 모드에 따라 데몬이나 프로세스 안에서 연산을 실행한다. `local` 은 프로세스 안 실행이다.
pub fn run_op(
    mode: DaemonMode,
    op: &str,
    input: Value,
    artifact_dir: &Path,
    local: impl Fn(Value) -> Result<Value, AppError>,
) -> Outcome {
    match relay_op(mode, op, &input, artifact_dir, &AtomicBool::new(false)) {
        Relayed::Done(result) => Outcome::Done(result),
        Relayed::Required(why) => Outcome::DaemonRequired(why),
        Relayed::Local => Outcome::Done(local(input)),
    }
}

/// [`relay_op`] 결과.
pub enum Relayed {
    /// 데몬이 답했다(성공·연산 오류).
    Done(Result<Value, AppError>),
    /// `require` 인데 데몬을 쓸 수 없다.
    Required(String),
    /// 데몬을 쓰지 않는다. 프로세스 안에서 돌린다.
    Local,
}

/// 데몬에 연산을 맡긴다. `cancel` 이 켜지면 데몬에 취소를 보낸다. 데몬을 쓰지 않을 때(꺼짐,
/// 떠 있지 않음, 읽기 전용 연산의 호출 실패)는 [`Relayed::Local`].
pub fn relay_op(
    mode: DaemonMode,
    op: &str,
    input: &Value,
    artifact_dir: &Path,
    cancel: &AtomicBool,
) -> Relayed {
    if mode == DaemonMode::Off {
        return Relayed::Local;
    }
    let (mut client, _) = match connect() {
        Ok(connected) => connected,
        Err(why) => {
            return match (mode, &why) {
                (DaemonMode::Require, _) => Relayed::Required(why.to_string()),
                (_, Unavailable::NotRunning) => Relayed::Local,
                (_, Unavailable::Unusable(_)) => {
                    warn(&format!("데몬을 쓰지 않고 실행한다: {why}"));
                    Relayed::Local
                }
            };
        }
    };
    let params = CallParams {
        op: op.into(),
        input: with_absolute_paths(op, input.clone()),
        artifact_dir: Some(absolute(artifact_dir).to_string_lossy().into_owned()),
    };
    match client.call_cancellable(&params, CallOptions::default(), cancel, |_| {}) {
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
        Err(err) if mode == DaemonMode::Require => Relayed::Required(err.to_string()),
        Err(_) if cancel.load(Ordering::Relaxed) => {
            Relayed::Done(Err(AppError::new(wz_app::ErrorCode::Cancelled, "취소됐다")))
        }
        Err(err) => {
            // 읽기만 하는 연산은 다시 돌려도 안전하다. 파일을 쓰는 연산은 결과가 불확실하다.
            let read_only = Registry::builtin()
                .get(op)
                .is_some_and(|entry| entry.meta().effect == Effect::ReadOnly);
            if read_only {
                warn(&format!(
                    "데몬 호출이 실패해 프로세스 안에서 다시 실행한다: {err}"
                ));
                Relayed::Local
            } else {
                Relayed::Done(Err(AppError::internal(format!(
                    "데몬 호출이 실패했다(결과가 불확실해 다시 실행하지 않는다): {err}"
                ))))
            }
        }
    }
}

/// `wz mcp` 가 도구 호출을 데몬에 맡기는 방법(#60). 호출마다 연결한다: 연결 하나는 한 번에
/// 요청 하나만 보내고, MCP 는 여러 도구를 함께 부를 수 있기 때문이다.
#[derive(Debug)]
pub struct McpRelay {
    /// `--daemon`/`WZ_DAEMON`.
    pub mode: DaemonMode,
}

impl wz_mcp::Relay for McpRelay {
    fn call(
        &self,
        op: &str,
        input: &Value,
        artifact_dir: &Path,
        cancel: &AtomicBool,
    ) -> Option<Result<Value, AppError>> {
        match relay_op(self.mode, op, input, artifact_dir, cancel) {
            Relayed::Done(result) => Some(result),
            // 연산 오류로 알린다: MCP 클라이언트(에이전트)가 읽고 `wz daemon start` 를 안내할 수 있다.
            Relayed::Required(why) => Some(Err(AppError::internal(format!(
                "데몬이 필요하다(--daemon require): {why}"
            )))),
            Relayed::Local => None,
        }
    }
}

/// 데몬은 작업 디렉터리가 다르다. 연산 입력 중 실제 파일·폴더 경로인 필드를 이 프로세스 기준
/// 절대 경로로 바꿔 보낸다. 가상 경로(`node.get` 의 `path` 등)는 건드리지 않는다.
fn with_absolute_paths(op: &str, mut input: Value) -> Value {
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

/// 연산 입력 중 파일 시스템 경로인 최상위 필드.
fn filesystem_fields(op: &str) -> &'static [&'static str] {
    match op {
        "archive.detect" | "archive.tree" => &["path"],
        "archive.diff" | "archive.easy_compare" | "unity.compare" | "unity.easy_compare" => {
            &["old", "new"]
        }
        _ => &["root"],
    }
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

fn warn(message: &str) {
    eprintln!("wz: 경고: {message}");
}

/// `wz daemon run`: 포그라운드로 데몬을 띄운다.
pub fn cmd_daemon_run(flags: &Overrides) -> Result<(), Box<dyn std::error::Error>> {
    let endpoint = Endpoint::for_current_user()?;
    // 명령줄 > `daemon.toml` > 기본값.
    let (file_path, file) = super::daemon_config::load()?;
    let effective = super::daemon_config::merge(file_path, &file, flags);
    // 로그 파일이 소켓 폴더 안이면 로그가 그 폴더를 먼저 일반 권한으로 만들어 버린다.
    // 사용자 전용(0700) 폴더를 먼저 준비한다.
    endpoint.prepare_for_listen()?;
    super::daemon_log::init(effective.log_level.filter(), effective.log_file.as_deref())?;
    if let Some(path) = &effective.file {
        tracing::info!("설정 {}", path.display());
    }
    let mut config = wz_daemon::DaemonConfig::new(endpoint, effective.artifact_dir.clone());
    effective.apply(&mut config);
    wz_daemon::run(config)?;
    Ok(())
}

/// `wz daemon start`: 백그라운드로 띄우고 응답할 때까지 기다린다.
///
/// 로그 파일은 명령줄 > `daemon.toml` > 사용자 임시 폴더의 `wzd.log`. 띄운 `daemon run` 에
/// `--log-file` 로 넘기고, 로그를 켜기 전에 끝나는 오류를 잃지 않게 stderr 도 같은 파일로 보낸다.
pub fn cmd_daemon_start(flags: &Overrides) -> Result<(), Box<dyn std::error::Error>> {
    match connect() {
        Ok((_, info)) => {
            println!("데몬이 이미 실행 중이다 (pid {})", info.pid);
            return Ok(());
        }
        Err(Unavailable::Unusable(err)) => {
            return Err(format!(
                "다른 데몬이 응답하지만 쓸 수 없다: {err}. `wz daemon stop` 뒤 다시 시작한다"
            )
            .into())
        }
        Err(Unavailable::NotRunning) => {}
    }
    let (file_path, file) = super::daemon_config::load()?;
    // 로그 파일이 소켓 폴더 안일 수 있으니 사용자 전용 폴더를 먼저 만든다(`cmd_daemon_run` 과 같은 이유).
    Endpoint::for_current_user()?.prepare_for_listen()?;
    let log = match super::daemon_config::merge(file_path, &file, flags).log_file {
        Some(path) => path,
        None => log_path()?,
    };
    if let Some(dir) = log.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let stderr = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)?;
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.args(["daemon", "run"]);
    command.arg("--log-file").arg(&log);
    if let Some(secs) = flags.idle_exit {
        command.arg("--idle-exit").arg(secs.to_string());
    }
    if let Some(secs) = flags.idle_release {
        command.arg("--idle-release").arg(secs.to_string());
    }
    if let Some(level) = flags.log_level {
        command
            .arg("--log-level")
            .arg(serde_json::to_value(level)?.as_str().unwrap_or("info"));
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr);
    detach(&mut command);
    // Windows 에서 데몬이 우리 출력 파이프를 물려받으면 호출자가 데몬이 끝날 때까지 기다린다(#89).
    super::detach::keep_std_handles_from_children();
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok((_, info)) = connect() {
            println!("데몬을 시작했다 (pid {}, 로그 {})", info.pid, log.display());
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            return Err(format!("데몬이 바로 끝났다({status}). 로그: {}", log.display()).into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("데몬이 10초 안에 응답하지 않았다. 로그: {}", log.display()).into())
}

#[cfg(unix)]
fn detach(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // 터미널의 Ctrl-C·종료가 데몬까지 가지 않게 새 프로세스 그룹으로 띄운다.
    command.process_group(0);
}

#[cfg(windows)]
fn detach(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

#[cfg(not(any(unix, windows)))]
fn detach(_: &mut std::process::Command) {}

/// 사용자별 로그 위치. Unix 는 소켓과 같은 사용자 전용(0700) 폴더, Windows 는 사용자 임시 폴더.
/// `/tmp/wzcr` 처럼 여러 사용자가 나눠 쓰는 곳에 두면 먼저 만든 사용자만 쓸 수 있다.
fn log_path() -> Result<PathBuf, Box<dyn std::error::Error>> {
    if cfg!(windows) {
        return Ok(std::env::temp_dir().join("wzcr").join("wzd.log"));
    }
    let endpoint = Endpoint::for_current_user()?;
    endpoint.prepare_for_listen()?;
    Ok(endpoint
        .path()
        .parent()
        .map_or_else(|| PathBuf::from("wzd.log"), |dir| dir.join("wzd.log")))
}

/// `wz daemon stop`. 다른 빌드의 데몬도 멈춘다.
pub fn cmd_daemon_stop() -> Result<(), Box<dyn std::error::Error>> {
    let (mut client, hello) = match open() {
        Ok(opened) => opened,
        Err(Unavailable::NotRunning) => {
            println!("데몬이 실행 중이 아니다");
            return Ok(());
        }
        Err(Unavailable::Unusable(err)) => return Err(err.to_string().into()),
    };
    let pid = match &hello {
        Ok(info) => Some(u64::from(info.pid)),
        Err(mismatch) => mismatch.pid,
    };
    client.request(method::SHUTDOWN, Value::Null, Duration::from_secs(5))?;
    drop(client);
    let pid = pid.map_or_else(|| "?".to_owned(), |p| p.to_string());
    // 소켓이 사라져도 데몬은 취소한 호출을 정리하는 동안 잠금을 쥐고 있다. 잠금이 풀려야
    // 끝난 것이다(그래야 바로 이어지는 `wz daemon start` 가 성공한다).
    let lock = wz_daemon::lock_path(&Endpoint::for_current_user()?);
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if matches!(open(), Err(Unavailable::NotRunning)) && lock_is_free(&lock) {
            println!("데몬을 멈췄다 (pid {pid})");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("데몬(pid {pid})이 15초 안에 끝나지 않았다").into())
}

/// 잠금 파일을 잠글 수 있으면(데몬이 놓았으면) 곧 풀고 true.
fn lock_is_free(path: &Path) -> bool {
    let Ok(file) = std::fs::OpenOptions::new().read(true).open(path) else {
        return true; // 파일이 없으면 쥔 데몬도 없다.
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            true
        }
        Err(_) => false,
    }
}

/// `wz daemon status`: 떠 있으면 0, 아니면 3.
pub fn cmd_daemon_status(json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (mut client, info) = match open() {
        Ok((client, Ok(info))) => (client, info),
        Ok((_, Err(mismatch))) => {
            let pid = mismatch
                .pid
                .map_or_else(|| "?".to_owned(), |p| p.to_string());
            if json {
                let report = serde_json::json!({
                    "running": true,
                    "compatible": false,
                    "pid": mismatch.pid,
                    "daemon_version": mismatch.daemon_version,
                });
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "다른 빌드의 데몬이 실행 중이다 (pid {pid}, 버전 {}). `wz daemon stop` 뒤 다시 시작한다",
                    mismatch.daemon_version
                );
            }
            std::process::exit(1);
        }
        Err(Unavailable::NotRunning) => {
            if json {
                println!("{}", serde_json::json!({ "running": false }));
            } else {
                println!("데몬이 실행 중이 아니다");
            }
            std::process::exit(3);
        }
        Err(Unavailable::Unusable(err)) => return Err(err.to_string().into()),
    };
    let stats = client.request(method::STATS, Value::Null, Duration::from_secs(5))?;
    if json {
        let report = serde_json::json!({ "running": true, "compatible": true, "hello": info, "stats": stats });
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "데몬 실행 중: pid {}, 버전 {}",
            info.pid, info.daemon_version
        );
        println!("  가동 시간: {}초", stats["uptime_secs"]);
        println!(
            "  열린 아카이브: {} (유휴 해제 {}회)",
            stats["engine"]["open_archives"], stats["idle_releases"]
        );
        println!(
            "  연결: {}, 진행 중 호출: {}",
            stats["connections"], stats["calls_in_flight"]
        );
    }
    Ok(())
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

    /// 새 연산이 파일 경로 필드를 더하면 `filesystem_fields` 도 고쳐야 한다. 설명에 파일·폴더가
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
                        filesystem_fields(op.name).contains(&name.as_str()),
                        "{}.{name} 이 filesystem_fields 에 없다",
                        op.name
                    );
                }
            }
        }
    }
}
