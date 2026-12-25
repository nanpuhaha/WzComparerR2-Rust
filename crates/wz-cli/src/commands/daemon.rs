//! `wz daemon run|start|stop|status` 와 `--daemon auto|require|off` 실행기(ADR-0007, #60).
//!
//! 데몬은 선택이다. `auto`(기본)는 데몬이 떠 있으면 쓰고, 없으면 조용히 프로세스 안에서 돈다.
//! 데몬이 있는데 맞지 않으면(버전·연산 목록이 다르거나 응답이 없으면) stderr 에 경고하고 프로세스
//! 안에서 돈다. `require` 는 그런 경우 실행하지 않고 종료 코드 4 로 끝낸다. `off` 는 연결하지 않는다.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::daemon_config::Overrides;
use serde_json::{json, Value};
use wz_app::AppError;
use wz_client::{connect, open, Mode, Unavailable};
use wz_ipc::{method, Endpoint};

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
        Ok(match Mode::from_env()? {
            Mode::Auto => Self::Auto,
            Mode::Require => Self::Require,
            Mode::Off => Self::Off,
        })
    }

    fn client_mode(self) -> Mode {
        match self {
            Self::Auto => Mode::Auto,
            Self::Require => Mode::Require,
            Self::Off => Mode::Off,
        }
    }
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

/// 데몬에 연산을 맡긴다(`wz_client::relay_op`). 데몬을 쓰지 못한 까닭은 stderr 에 경고한다.
pub fn relay_op(
    mode: DaemonMode,
    op: &str,
    input: &Value,
    artifact_dir: &Path,
    cancel: &AtomicBool,
) -> Relayed {
    match wz_client::relay_op(mode.client_mode(), op, input, artifact_dir, cancel) {
        wz_client::Relayed::Done(result) => Relayed::Done(result),
        wz_client::Relayed::Required(why) => Relayed::Required(why),
        wz_client::Relayed::Local(why) => {
            if let Some(why) = why {
                warn(&why);
            }
            Relayed::Local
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
        cancel: &Arc<AtomicBool>,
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

pub(super) fn warn(message: &str) {
    eprintln!("wz: 경고: {message}");
}

/// `wz daemon run`: 포그라운드로 데몬을 띄운다.
pub fn cmd_daemon_run(flags: &Overrides) -> Result<(), Box<dyn std::error::Error>> {
    let endpoint = Endpoint::for_current_user()?;
    // 명령줄 > `daemon.toml` > 기본값.
    let (file_path, file) = super::daemon_config::load()?;
    let effective = super::daemon_config::merge(file_path, &file, flags)?;
    // 로그 파일이 소켓 폴더 안이면 로그가 그 폴더를 먼저 일반 권한으로 만들어 버린다.
    // 사용자 전용(0700) 폴더를 먼저 준비한다.
    endpoint.prepare_for_listen()?;
    super::daemon_log::init(effective.log_level.filter(), effective.log_file.as_deref())?;
    if let Some(path) = &effective.file {
        tracing::info!("설정 {}", path.display());
    }
    let mut config = wz_daemon::DaemonConfig::new(endpoint, effective.artifact_dir.clone());
    effective.apply(&mut config);
    let mut services = Vec::new();
    if let Some(http) = &effective.mcp_http {
        services.push(mcp_http_service(http)?);
    }
    wz_daemon::run_with(config, services)?;
    Ok(())
}

/// 데몬 안의 MCP Streamable HTTP(#185). 도구 호출은 데몬 엔진으로 바로 간다(IPC 를 거치지 않는다).
fn mcp_http_service(
    http: &super::daemon_config::McpHttp,
) -> Result<wz_daemon::Service, Box<dyn std::error::Error>> {
    let token =
        super::daemon_config::load_or_create_token(&http.token_file, wz_mcp::http::new_token)?;
    let http = http.clone();
    Ok(wz_daemon::Service::new(
        "mcp_http",
        move |handle| async move {
            let listener = match wz_mcp::http::bind(http.listen).await {
                Ok(listener) => listener,
                Err(err) => {
                    tracing::error!("MCP HTTP 를 열지 못했다: {err}");
                    handle.announce(
                        "mcp_http",
                        json!({ "state": "failed", "error": err.to_string() }),
                    );
                    return;
                }
            };
            let url = listener
                .local_addr()
                .map_or_else(|_| http.listen.to_string(), |addr| addr.to_string());
            let url = format!("http://{url}{}", wz_mcp::http::PATH);
            tracing::info!("MCP HTTP {url}");
            handle.announce(
                "mcp_http",
                json!({
                    "state": "ready",
                    "url": url,
                    "token_file": http.token_file,
                    "data_roots": http.data_roots,
                    "allowed_hosts": http.allowed_hosts,
                }),
            );
            let config = wz_mcp::Config {
                data_root: Some(http.data_root.clone()),
                artifact_dir: handle.artifact_dir().to_path_buf(),
                relay: Some(Arc::new(EngineRelay(handle.clone()))),
                data_roots: Some(http.data_roots.clone()),
            };
            let options = wz_mcp::http::HttpConfig {
                token,
                extra_hosts: http.allowed_hosts.clone(),
            };
            let stop = {
                let handle = handle.clone();
                async move { handle.stopped().await }
            };
            if let Err(err) = wz_mcp::http::serve(listener, config, options, stop).await {
                tracing::error!("MCP HTTP 가 멈췄다: {err}");
                handle.announce(
                    "mcp_http",
                    json!({ "state": "failed", "error": err.to_string() }),
                );
            }
        },
    ))
}

/// MCP HTTP 의 도구 호출을 데몬 엔진에 그대로 넘긴다.
#[derive(Debug)]
struct EngineRelay(wz_daemon::Handle);

impl wz_mcp::Relay for EngineRelay {
    fn call(
        &self,
        op: &str,
        input: &Value,
        artifact_dir: &Path,
        cancel: &Arc<AtomicBool>,
    ) -> Option<Result<Value, AppError>> {
        Some(
            self.0
                .call(op, input.clone(), artifact_dir, Arc::clone(cancel)),
        )
    }

    /// 목록·리소스 읽기처럼 연산을 부르지 않는 MCP 요청도 데몬의 유휴 시간을 갱신한다(#198).
    fn activity(&self) {
        self.0.touch();
    }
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
    let log = match super::daemon_config::merge(file_path, &file, flags)?.log_file {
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
        // GUI·CLI·MCP 가 같은 데이터를 열면 적중이 늘고 새로 연 횟수는 그대로다(#184).
        println!(
            "  아카이브 캐시: 적중 {}, 새로 연 횟수 {}",
            stats["engine"]["archive_hits"], stats["engine"]["archive_misses"]
        );
        println!(
            "  연결: {}, 진행 중 호출: {}",
            stats["connections"], stats["calls_in_flight"]
        );
        let http = wz_client::McpHttp::from_stats(&stats);
        match &http {
            wz_client::McpHttp::Listening { url, token_file } => {
                println!(
                    "  MCP HTTP: {url} (토큰 파일 {})",
                    token_file.as_deref().unwrap_or("?")
                );
                if let Some(target) = http.serve_target() {
                    println!("    tailnet 에 열기 (docs/mcp-http.md):");
                    println!("    tailscale serve --bg {target}");
                }
            }
            wz_client::McpHttp::Starting => println!("  MCP HTTP: 시작 중"),
            wz_client::McpHttp::Failed(err) => println!("  MCP HTTP: 열지 못함 ({err})"),
            wz_client::McpHttp::Off => println!("  MCP HTTP: 꺼짐 (daemon.toml [mcp_http])"),
        }
    }
    Ok(())
}
