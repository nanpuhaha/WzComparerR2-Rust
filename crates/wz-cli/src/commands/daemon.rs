//! `wz daemon run|start|stop|status` 와 `--daemon auto|require|off` 실행기(ADR-0007, #60).
//!
//! 데몬은 선택이다. `auto`(기본)는 데몬이 떠 있으면 쓰고, 없으면 조용히 프로세스 안에서 돈다.
//! 데몬이 있는데 맞지 않으면(버전·연산 목록이 다르거나 응답이 없으면) stderr 에 경고하고 프로세스
//! 안에서 돈다. `require` 는 그런 경우 실행하지 않고 종료 코드 4 로 끝낸다. `off` 는 연결하지 않는다.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
        Ok(info) => Ok((client, info)),
        Err(ClientError::Rpc(err)) if err.code == error_code::VERSION_MISMATCH => {
            let theirs = err
                .data
                .as_ref()
                .and_then(|d| d.get("daemon_version"))
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned();
            Err(Unavailable::Unusable(ClientError::VersionMismatch {
                ours: env!("CARGO_PKG_VERSION").into(),
                theirs,
            }))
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
    if mode == DaemonMode::Off {
        return Outcome::Done(local(input));
    }
    let (mut client, _) = match connect() {
        Ok(connected) => connected,
        Err(why) => {
            return match (mode, &why) {
                (DaemonMode::Require, _) => Outcome::DaemonRequired(why.to_string()),
                (_, Unavailable::NotRunning) => Outcome::Done(local(input)),
                (_, Unavailable::Unusable(_)) => {
                    warn(&format!("데몬을 쓰지 않고 실행한다: {why}"));
                    Outcome::Done(local(input))
                }
            };
        }
    };
    let params = CallParams {
        op: op.into(),
        input: input.clone(),
        artifact_dir: Some(absolute(artifact_dir).to_string_lossy().into_owned()),
    };
    match client.call(&params, CallOptions::default(), |_| {}) {
        Ok(value) => Outcome::Done(Ok(value)),
        Err(ClientError::Rpc(err)) if err.code == error_code::OPERATION_FAILED => {
            let app = err
                .data
                .and_then(|d| serde_json::from_value::<AppError>(d).ok())
                .unwrap_or_else(|| AppError::internal(err.message));
            Outcome::Done(Err(app))
        }
        Err(err) if mode == DaemonMode::Require => Outcome::DaemonRequired(err.to_string()),
        Err(err) => {
            // 읽기만 하는 연산은 다시 돌려도 안전하다. 파일을 쓰는 연산은 결과가 불확실하다.
            let read_only = Registry::builtin()
                .get(op)
                .is_some_and(|entry| entry.meta().effect == Effect::ReadOnly);
            if read_only {
                warn(&format!(
                    "데몬 호출이 실패해 프로세스 안에서 다시 실행한다: {err}"
                ));
                Outcome::Done(local(input))
            } else {
                Outcome::Done(Err(AppError::internal(format!(
                    "데몬 호출이 실패했다(결과가 불확실해 다시 실행하지 않는다): {err}"
                ))))
            }
        }
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn warn(message: &str) {
    eprintln!("wz: 경고: {message}");
}

/// `wz daemon run`: 포그라운드로 데몬을 띄운다.
pub fn cmd_daemon_run(
    idle_exit: Option<u64>,
    artifact_dir: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let endpoint = Endpoint::for_current_user()?;
    let mut config = wz_daemon::DaemonConfig::new(
        endpoint,
        artifact_dir.unwrap_or_else(|| std::env::temp_dir().join("wzcr-artifacts")),
    );
    config.idle_exit = idle_exit.map(Duration::from_secs);
    wz_daemon::run(config)?;
    Ok(())
}

/// `wz daemon start`: 백그라운드로 띄우고 응답할 때까지 기다린다.
pub fn cmd_daemon_start(idle_exit: Option<u64>) -> Result<(), Box<dyn std::error::Error>> {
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
    let log = log_path();
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let stderr = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)?;
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.args(["daemon", "run"]);
    if let Some(secs) = idle_exit {
        command.arg("--idle-exit").arg(secs.to_string());
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr);
    detach(&mut command);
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

fn log_path() -> PathBuf {
    std::env::temp_dir().join("wzcr").join("wzd.log")
}

/// `wz daemon stop`.
pub fn cmd_daemon_stop() -> Result<(), Box<dyn std::error::Error>> {
    let (mut client, info) = match connect() {
        Ok(connected) => connected,
        Err(Unavailable::NotRunning) => {
            println!("데몬이 실행 중이 아니다");
            return Ok(());
        }
        Err(Unavailable::Unusable(err)) => return Err(err.to_string().into()),
    };
    client.request(method::SHUTDOWN, Value::Null, Duration::from_secs(5))?;
    drop(client);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if matches!(connect(), Err(Unavailable::NotRunning)) {
            println!("데몬을 멈췄다 (pid {})", info.pid);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("데몬(pid {})이 10초 안에 끝나지 않았다", info.pid).into())
}

/// `wz daemon status`: 떠 있으면 0, 아니면 3.
pub fn cmd_daemon_status(json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (mut client, info) = match connect() {
        Ok(connected) => connected,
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
        let report = serde_json::json!({ "running": true, "hello": info, "stats": stats });
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "데몬 실행 중: pid {}, 버전 {}",
            info.pid, info.daemon_version
        );
        println!("  가동 시간: {}초", stats["uptime_secs"]);
        println!("  열린 아카이브: {}", stats["engine"]["open_archives"]);
        println!(
            "  연결: {}, 진행 중 호출: {}",
            stats["connections"], stats["calls_in_flight"]
        );
    }
    Ok(())
}
