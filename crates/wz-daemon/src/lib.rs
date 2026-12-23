//! 선택적 데몬(ADR-0007, `docs/service-architecture.md` §5).
//!
//! 데몬은 [`wz_app::Engine`](열린 아카이브·캐시)을 오래 살려 두는 가속기다. 없어도 모든 표면이
//! 동작한다. 사용자당 하나만 뜬다(잠금 파일). 클라이언트는 `hello` 로 프로토콜 버전과 연산 목록
//! 지문을 맞춘 뒤 `call` 을 보낸다.
//!
//! * `call` 은 비용 등급별 동시 실행 한도 안에서 `spawn_blocking` 으로 돈다. 도는 동안 5초마다
//!   `$/progress` 하트비트를 보낸다. `cancel` 이나 연결 끊김은 그 호출의 취소 토큰을 켠다.
//! * `reload` 는 진행 중인 호출이 끝나길 기다린 뒤 열린 아카이브를 모두 닫는다(패처가 파일을 바꿀 수
//!   있게).
//! * `shutdown` 이나 `--idle-exit` 시간 동안 연결·호출이 없으면 끝난다.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use tokio::sync::{mpsc, Notify, RwLock, Semaphore};
use wz_app::{AppError, ArtifactPolicy, Cost, Engine, EngineConfig, OpContext, Registry};
use wz_ipc::{
    error_code, method, CallParams, CancelParams, Connection, Endpoint, FrameError, HelloParams,
    HelloResult, Incoming, Listener, ProgressParams, Request, Response, RpcError, Writer,
    PROTOCOL_VERSION,
};

// 로그는 `tracing` 으로 낸다. 받는 쪽(stderr·파일·수준)은 실행 파일이 정한다. stdout 은 쓰지 않는다.
use tracing::{info, warn};

/// 데몬 설정.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    /// 소켓 위치.
    pub endpoint: Endpoint,
    /// 호출이 산출물 위치를 주지 않으면 쓰는 디렉터리.
    pub artifact_dir: PathBuf,
    /// 이 시간 동안 연결도 호출도 없으면 끝난다.
    pub idle_exit: Option<Duration>,
    /// 이 시간 동안 연결도 호출도 없으면 열린 아카이브·캐시를 닫는다(`reload` 와 같다). 게임
    /// 패처가 WZ 파일을 덮어쓸 수 있게 파일 핸들을 놓는다(Windows 는 열린 파일을 바꾸지 못한다).
    /// 다음 호출이 다시 연다.
    pub idle_release: Option<Duration>,
    /// `call` 하트비트 간격.
    pub heartbeat: Duration,
    /// 내보낼 연산 목록(기본은 내장 연산 전부).
    pub registry: Registry,
    /// 엔진 설정(열어 둘 아카이브 수 등).
    pub engine: EngineConfig,
}

impl DaemonConfig {
    /// 기본값: 하트비트 5초, 유휴 종료 없음, 5분 유휴면 아카이브 해제.
    #[must_use]
    pub fn new(endpoint: Endpoint, artifact_dir: PathBuf) -> Self {
        Self {
            endpoint,
            artifact_dir,
            idle_exit: None,
            idle_release: Some(DEFAULT_IDLE_RELEASE),
            heartbeat: Duration::from_secs(5),
            registry: Registry::builtin(),
            engine: EngineConfig::default(),
        }
    }
}

/// [`DaemonConfig::idle_release`] 기본값.
pub const DEFAULT_IDLE_RELEASE: Duration = Duration::from_secs(300);

/// 데몬 실행 오류.
#[derive(Debug)]
pub enum DaemonError {
    /// 이미 같은 사용자의 데몬이 떠 있다.
    AlreadyRunning(PathBuf),
    /// 잠금·소켓·런타임을 만들지 못했다.
    Io(std::io::Error),
    /// 연산 목록 지문을 만들지 못했다.
    App(AppError),
}

impl std::fmt::Display for DaemonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning(lock) => {
                write!(f, "데몬이 이미 실행 중이다(잠금 파일 {})", lock.display())
            }
            Self::Io(err) => write!(f, "데몬을 시작하지 못했다: {err}"),
            Self::App(err) => write!(f, "{}", err.message),
        }
    }
}

impl std::error::Error for DaemonError {}

impl From<std::io::Error> for DaemonError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

/// 잠금 파일 위치. Unix 는 소켓과 같은 사용자 전용 폴더, Windows 는 임시 폴더 아래 `wzcr`.
#[must_use]
pub fn lock_path(endpoint: &Endpoint) -> PathBuf {
    if cfg!(windows) {
        let name = endpoint
            .path()
            .file_name()
            .map_or_else(|| "wzd".into(), |n| n.to_string_lossy().into_owned());
        std::env::temp_dir()
            .join("wzcr")
            .join(format!("{name}.lock"))
    } else {
        endpoint
            .path()
            .parent()
            .map_or_else(|| PathBuf::from("wzd.lock"), |dir| dir.join("wzd.lock"))
    }
}

/// 데몬 런타임 안에서 함께 도는 서비스(#185, 예: MCP HTTP). 표면 크레이트(`wz`)가 만들어 넘긴다.
/// 데몬은 그 서비스가 무엇인지 모른다: [`Handle`] 로 같은 엔진에 연산을 맡길 뿐이다.
pub struct Service {
    name: String,
    run: ServiceFn,
}

type ServiceFn = Box<
    dyn FnOnce(Handle) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send,
>;

impl Service {
    /// `name` 은 `stats.services` 의 키다. 데몬이 소켓을 열기 전에 `{"state": "starting"}` 으로
    /// 등록해 두므로, 서비스가 [`Handle::announce`] 하기 전에 상태를 물어도 "시작 중" 이 보인다.
    pub fn new<F, Fut>(name: impl Into<String>, run: F) -> Self
    where
        F: FnOnce(Handle) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        Self {
            name: name.into(),
            run: Box::new(move |handle| Box::pin(run(handle))),
        }
    }
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// 서비스가 데몬 엔진을 쓰는 손잡이.
#[derive(Debug, Clone)]
pub struct Handle {
    state: Arc<State>,
    runtime: tokio::runtime::Handle,
}

impl Handle {
    /// 연산 하나를 데몬 엔진으로 돌린다. IPC `call` 과 같은 흐름([`Call`]: reload 문, 비용 등급
    /// 한도, 종료 때 취소, 유휴 계산, 로그)을 탄다. 이 스레드를 막으므로 비동기 작업 안이 아니라
    /// 블로킹 스레드(`spawn_blocking`)나 보통 스레드에서 부른다.
    ///
    /// # Errors
    ///
    /// 연산 오류, 모르는 연산, 데몬이 닫히는 중이면 [`AppError`].
    pub fn call(
        &self,
        op: &str,
        input: Value,
        artifact_dir: &Path,
        cancel: Arc<AtomicBool>,
    ) -> Result<Value, AppError> {
        let call = Call::begin(&self.state, op, cancel)?;
        let admitted = self.runtime.block_on(call.admit());
        let result =
            admitted.and_then(|_admission| call.execute(input, artifact_dir.to_path_buf(), |_| {}));
        call.log(&result);
        result
    }

    /// 데몬 기본 산출물 디렉터리.
    #[must_use]
    pub fn artifact_dir(&self) -> &Path {
        &self.state.artifact_dir
    }

    /// `stats` 의 `services.<name>` 에 보일 정보를 둔다(예: MCP HTTP 주소). `wz daemon status`
    /// 가 읽는다.
    pub fn announce(&self, name: &str, info: Value) {
        if let Ok(mut services) = self.state.services.lock() {
            services.insert(name.to_owned(), info);
        }
    }

    /// 연산이 아닌 일(예: MCP `tools/list`)도 활동으로 센다. 유휴 해제·종료 시간을 다시 잰다.
    pub fn touch(&self) {
        self.state.touch();
    }

    /// 데몬이 끝날 때 켜진다.
    pub async fn stopped(&self) {
        self.state.stopping.notified().await;
    }
}

/// 데몬이 연산 하나를 돌리는 공통 흐름. IPC `call`([`run_call`])과 [`Handle::call`](MCP HTTP)이
/// 함께 쓴다: 연산 찾기 → 진행 중 호출로 세기(종료 때 취소, 유휴 계산) → reload 문·비용 등급 자리
/// 기다리기 → 실행 → 로그. 진행률·하트비트·응답 형식처럼 전송에 따른 것은 각 어댑터가 맡는다.
#[derive(Debug)]
struct Call {
    state: Arc<State>,
    call_no: usize,
    op: String,
    cost: Cost,
    cancel: Arc<AtomicBool>,
    begun: Instant,
    /// 자리를 얻은 때. 로그의 `ms`(실행)와 `wait_ms`(reload 문·비용 등급 자리 대기)를 가른다.
    admitted: std::sync::OnceLock<Instant>,
}

impl Call {
    /// 연산을 찾고 진행 중 호출로 센다. 모르는 연산이면 세지 않는다.
    fn begin(state: &Arc<State>, op: &str, cancel: Arc<AtomicBool>) -> Result<Self, AppError> {
        let Some(entry) = state.registry.get(op).filter(|e| e.meta().surfaces.daemon) else {
            return Err(AppError::new(
                wz_app::ErrorCode::UnknownOperation,
                format!("알 수 없는 연산 `{op}`"),
            ));
        };
        let call_no = state.next_call.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut all) = state.all_calls.lock() {
            all.insert(call_no, Arc::clone(&cancel));
        }
        state.calls.fetch_add(1, Ordering::SeqCst);
        state.touch();
        Ok(Self {
            state: Arc::clone(state),
            call_no,
            op: op.to_owned(),
            cost: entry.meta().cost,
            cancel,
            begun: Instant::now(),
            admitted: std::sync::OnceLock::new(),
        })
    }

    /// reload 문(읽기)과 비용 등급 자리를 기다린다. 돌려준 값을 쥐고 있는 동안 실행한다.
    async fn admit(&self) -> Result<Admission<'_>, AppError> {
        let gate = self.state.reload_gate.read().await;
        let Ok(permit) = self.state.semaphore(self.cost).acquire().await else {
            return Err(AppError::internal("데몬이 닫히는 중이다"));
        };
        let _ = self.admitted.set(Instant::now());
        Ok(Admission {
            _gate: gate,
            _permit: permit,
        })
    }

    /// 연산을 이 스레드에서 돌린다(블로킹 스레드에서 부른다).
    fn execute(
        &self,
        input: Value,
        artifact_dir: PathBuf,
        progress: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Value, AppError> {
        execute(
            &self.state,
            &self.op,
            input,
            artifact_dir,
            Arc::clone(&self.cancel),
            progress,
        )
    }

    /// 결과를 한 줄로 남긴다. 오류 메시지는 입력(경로·커서)을 담을 수 있어 남기지 않는다.
    /// `ms` 는 자리를 얻은 뒤 실행한 시간, `wait_ms` 는 reload 문·비용 등급 자리를 기다린 시간이다
    /// (자리를 얻기 전에 끝났으면 `ms` 는 0 이고 모두 `wait_ms` 다).
    fn log(&self, result: &Result<Value, AppError>) {
        let op = self.op.as_str();
        let (wait, ms) = match self.admitted.get() {
            Some(admitted) => (admitted.duration_since(self.begun), admitted.elapsed()),
            None => (self.begun.elapsed(), Duration::ZERO),
        };
        let (wait_ms, ms) = (wait.as_millis(), ms.as_millis());
        match result {
            Ok(_) => info!(op = %op, ms, wait_ms, "호출 완료"),
            // 취소는 호출한 쪽이 원한 결과라 경고가 아니다.
            Err(error) if error.code == wz_app::ErrorCode::Cancelled => {
                info!(op = %op, ms, wait_ms, "호출 취소");
            }
            Err(error) => warn!(op = %op, ms, wait_ms, code = ?error.code, "호출 실패"),
        }
    }
}

impl Drop for Call {
    /// 끝나면(오류·패닉 포함) 진행 중 호출 표에서 지운다.
    fn drop(&mut self) {
        if let Ok(mut all) = self.state.all_calls.lock() {
            all.remove(&self.call_no);
        }
        self.state.calls.fetch_sub(1, Ordering::SeqCst);
        self.state.touch();
    }
}

/// [`Call::admit`] 이 잡은 reload 문과 자리.
struct Admission<'a> {
    _gate: tokio::sync::RwLockReadGuard<'a, ()>,
    _permit: tokio::sync::SemaphorePermit<'a>,
}

/// 엔진으로 연산 하나를 돌린다.
fn execute(
    state: &State,
    op: &str,
    input: Value,
    artifact_dir: PathBuf,
    cancel: Arc<AtomicBool>,
    progress: impl Fn(String) + Send + Sync + 'static,
) -> Result<Value, AppError> {
    let cx = OpContext::new(cancel, ArtifactPolicy::new(artifact_dir))
        .with_progress(move |p| progress(p.message.clone()));
    state.registry.dispatch(&state.engine, op, input, &cx)
}

/// 데몬을 띄우고 끝날 때까지 막는다.
///
/// # Errors
/// 이미 떠 있으면 [`DaemonError::AlreadyRunning`], 잠금·소켓 실패면 [`DaemonError::Io`].
pub fn run(config: DaemonConfig) -> Result<(), DaemonError> {
    run_with(config, Vec::new())
}

/// [`run`] 과 같고, 소켓을 연 뒤 `services` 를 같은 런타임에서 돌린다. 서비스는 데몬이 끝나면
/// 런타임과 함께 멈춘다([`Handle::stopped`] 로 미리 알 수 있다).
///
/// # Errors
/// [`run`] 과 같다.
pub fn run_with(config: DaemonConfig, services: Vec<Service>) -> Result<(), DaemonError> {
    let registry = config.registry;
    let fingerprint = registry.fingerprint().map_err(DaemonError::App)?;
    // 소켓 폴더(Unix 0700)를 먼저 만들어야 그 안에 잠금 파일을 둔다.
    config.endpoint.prepare_for_listen()?;
    let _lock = acquire_lock(&lock_path(&config.endpoint))?;
    clean_stale_temp_files(&config.artifact_dir);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("wz-daemon")
        .build()?;
    let state = Arc::new(State {
        registry,
        engine: Engine::new(config.engine.clone()),
        fingerprint,
        artifact_dir: config.artifact_dir.clone(),
        heartbeat: config.heartbeat,
        instant: Semaphore::new(16),
        seconds: Semaphore::new(4),
        heavy: Semaphore::new(1),
        reload_gate: RwLock::new(()),
        all_calls: Mutex::new(HashMap::new()),
        next_call: AtomicUsize::new(0),
        connections: AtomicUsize::new(0),
        calls: AtomicUsize::new(0),
        last_activity: Mutex::new(Instant::now()),
        released: AtomicBool::new(true),
        idle_releases: AtomicUsize::new(0),
        shutdown: Notify::new(),
        stopping: Notify::new(),
        services: Mutex::new(
            services
                .iter()
                .map(|service| (service.name.clone(), json!({ "state": "starting" })))
                .collect(),
        ),
        started: Instant::now(),
    });
    let result = runtime.block_on(serve(&config, Arc::clone(&state), services));
    // 남은 호출은 취소 토큰이 켜졌다. blocking 작업이 끝나길 잠시 기다린다.
    runtime.shutdown_timeout(Duration::from_secs(5));
    info!("종료");
    result
}

fn acquire_lock(path: &Path) -> Result<File, DaemonError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err(DaemonError::AlreadyRunning(path.to_path_buf()))
        }
        Err(std::fs::TryLockError::Error(err)) => Err(err.into()),
    }
}

/// 이전 프로세스가 쓰다 남긴 산출물 임시 파일(`*.tmp-<pid>-<n>`)을 지운다. 지금 다른 프로세스가
/// 쓰고 있을 수 있으므로 한 시간 넘은 것만 지운다.
fn clean_stale_temp_files(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let cutoff = Duration::from_secs(3600);
    for entry in entries.flatten() {
        let path = entry.path();
        let is_temp = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_artifact_temp_name);
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > cutoff);
        if is_temp && old && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// `wz_app` 산출물 기록기가 만드는 임시 이름(`<sha256 64자>.tmp-<pid>-<n>`)인가.
/// 사용자가 고른 디렉터리일 수 있으니 이 모양이 아니면 지우지 않는다.
fn is_artifact_temp_name(name: &str) -> bool {
    let Some((hash, rest)) = name.split_once(".tmp-") else {
        return false;
    };
    let Some((pid, n)) = rest.split_once('-') else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && digits(pid) && digits(n)
}

#[derive(Debug)]
struct State {
    registry: Registry,
    engine: Engine,
    fingerprint: String,
    artifact_dir: PathBuf,
    heartbeat: Duration,
    instant: Semaphore,
    seconds: Semaphore,
    heavy: Semaphore,
    /// `call` 은 읽기, `reload` 는 쓰기로 잡는다. 진행 중인 호출이 끝나야 아카이브를 닫는다.
    reload_gate: RwLock<()>,
    /// 진행 중인 모든 호출의 취소 토큰(종료할 때 한꺼번에 켠다).
    all_calls: Mutex<HashMap<usize, Arc<AtomicBool>>>,
    next_call: AtomicUsize,
    connections: AtomicUsize,
    calls: AtomicUsize,
    last_activity: Mutex<Instant>,
    /// 마지막 활동 뒤 유휴 해제를 이미 했다(또는 아직 아무것도 열지 않았다).
    released: AtomicBool,
    /// 유휴 해제 횟수(`stats`).
    idle_releases: AtomicUsize,
    shutdown: Notify,
    /// 끝날 때 서비스에 알린다.
    stopping: Notify,
    /// 서비스가 알린 정보(`stats.services`).
    services: Mutex<serde_json::Map<String, Value>>,
    started: Instant,
}

impl State {
    fn touch(&self) {
        if let Ok(mut last) = self.last_activity.lock() {
            *last = Instant::now();
        }
        self.released.store(false, Ordering::SeqCst);
    }

    /// 유휴 시간이 `limit` 를 넘었으면 열린 아카이브·캐시를 닫는다. 진행 중인 호출이 있으면
    /// (`reload_gate` 를 바로 못 잡으면) 다음 틱에 다시 본다.
    fn release_if_idle(&self, limit: Duration) -> bool {
        if self.released.load(Ordering::SeqCst) || self.idle_for() < limit {
            return false;
        }
        let Ok(_gate) = self.reload_gate.try_write() else {
            return false;
        };
        // 게이트를 잡는 사이 새 활동이 있었으면 그만둔다.
        if self.idle_for() < limit {
            return false;
        }
        self.engine.close_all();
        self.released.store(true, Ordering::SeqCst);
        self.idle_releases.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn idle_for(&self) -> Duration {
        if self.connections.load(Ordering::SeqCst) > 0 || self.calls.load(Ordering::SeqCst) > 0 {
            return Duration::ZERO;
        }
        self.last_activity
            .lock()
            .map(|last| last.elapsed())
            .unwrap_or(Duration::ZERO)
    }

    fn semaphore(&self, cost: Cost) -> &Semaphore {
        match cost {
            Cost::Instant => &self.instant,
            Cost::Seconds => &self.seconds,
            Cost::Heavy => &self.heavy,
        }
    }
}

async fn serve(
    config: &DaemonConfig,
    state: Arc<State>,
    services: Vec<Service>,
) -> Result<(), DaemonError> {
    let listener = Listener::bind(&config.endpoint)?;
    for service in services {
        let handle = Handle {
            state: Arc::clone(&state),
            runtime: tokio::runtime::Handle::current(),
        };
        tokio::spawn((service.run)(handle));
    }
    info!(
        "{} 에서 수신 (pid {}, 연산 목록 {})",
        config.endpoint,
        std::process::id(),
        state.fingerprint.get(..12).unwrap_or(&state.fingerprint)
    );
    let mut idle_check = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(conn) => {
                    state.connections.fetch_add(1, Ordering::SeqCst);
                    state.touch();
                    let state = Arc::clone(&state);
                    tokio::spawn(async move {
                        handle_connection(conn, &state).await;
                        state.touch();
                        state.connections.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                Err(err) => warn!("연결 수락 실패: {err}"),
            },
            () = state.shutdown.notified() => break,
            _ = idle_check.tick() => {
                if config.idle_exit.is_some_and(|limit| state.idle_for() >= limit) {
                    info!("유휴 시간이 지나 끝낸다");
                    break;
                }
                if let Some(limit) = config.idle_release {
                    if state.release_if_idle(limit) {
                        info!("유휴 시간이 지나 열린 아카이브를 닫았다");
                    }
                }
            }
        }
    }
    drop(listener);
    state.stopping.notify_waiters();
    // 진행 중인 호출을 모두 취소하고 끝나길 잠시 기다린다. 잠금은 그 뒤 run 이 끝날 때 푼다.
    if let Ok(calls) = state.all_calls.lock() {
        for flag in calls.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }
    let drained = tokio::time::timeout(Duration::from_secs(5), async {
        while state.calls.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    if drained.is_err() {
        warn!("취소한 호출이 5초 안에 끝나지 않았다");
    }
    Ok(())
}

/// 연결 하나의 진행 중인 호출(요청 id → 취소 토큰).
type InFlight = Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>;

async fn handle_connection(mut conn: Connection, state: &Arc<State>) {
    let writer = conn.writer();
    let in_flight: InFlight = Arc::default();
    let mut access = Access::None;
    while let Ok(Some(message)) = conn.next().await {
        state.touch();
        let request = match message {
            Ok(Incoming::Request(request)) => request,
            Ok(Incoming::Response(_)) => continue,
            Err(error) => {
                let _ = writer.send(&Response::err(Value::Null, error)).await;
                continue;
            }
        };
        if request.method == method::CANCEL {
            if let Ok(params) = serde_json::from_value::<CancelParams>(request.params) {
                if let Ok(map) = in_flight.lock() {
                    if let Some(flag) = map.get(&params.id.to_string()) {
                        flag.store(true, Ordering::Relaxed);
                    }
                }
            }
            continue;
        }
        let Some(id) = request.id.clone() else {
            continue; // 그 밖의 알림은 무시한다.
        };
        if !access.allows(&request.method) {
            let error = match access {
                Access::None => {
                    RpcError::new(error_code::NOT_INITIALIZED, "먼저 hello 를 보내야 한다")
                }
                _ => RpcError::new(
                    error_code::VERSION_MISMATCH,
                    "연산 목록이 다른 클라이언트는 stats·shutdown 만 쓸 수 있다",
                ),
            };
            let _ = writer.send(&Response::err(id, error)).await;
            continue;
        }
        let reply = match request.method.as_str() {
            method::HELLO => {
                let (reply, granted) = hello(state, request.params);
                access = granted;
                Some(reply.with_id(id))
            }
            method::CALL => {
                spawn_call(state, &writer, &in_flight, id, request.params);
                None
            }
            method::STATS => Some(Response::ok(id, stats(state))),
            method::RELOAD => {
                let _gate = state.reload_gate.write().await;
                let before = state.engine.stats().open_archives;
                state.engine.close_all();
                Some(Response::ok(id, json!({ "closed_archives": before })))
            }
            method::SHUTDOWN => {
                let _ = writer.send(&Response::ok(id, Value::Null)).await;
                state.shutdown.notify_one();
                break;
            }
            other => Some(Response::err(
                id,
                RpcError::new(
                    error_code::METHOD_NOT_FOUND,
                    format!("알 수 없는 메서드 `{other}`"),
                ),
            )),
        };
        if let Some(reply) = reply {
            if writer.send(&reply).await.is_err() {
                break;
            }
        }
    }
    // 연결이 끊기면 그 연결의 호출을 모두 취소한다.
    if let Ok(map) = in_flight.lock() {
        for flag in map.values() {
            flag.store(true, Ordering::Relaxed);
        }
    };
}

trait WithId {
    fn with_id(self, id: Value) -> Response;
}

impl WithId for Response {
    fn with_id(mut self, id: Value) -> Response {
        self.id = id;
        self
    }
}

/// 연결이 쓸 수 있는 메서드.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    /// `hello` 전.
    None,
    /// 프로토콜은 같고 연산 목록이 다르다(다른 빌드의 `wz`). 데몬을 멈추거나 상태를 볼 수만 있다.
    /// 그래야 업그레이드한 `wz` 가 옛 데몬을 `wz daemon stop` 으로 내릴 수 있다.
    Admin,
    /// 모두.
    Full,
}

impl Access {
    fn allows(self, method: &str) -> bool {
        match self {
            Self::None => method == method::HELLO,
            Self::Admin => matches!(method, method::HELLO | method::STATS | method::SHUTDOWN),
            Self::Full => true,
        }
    }
}

fn hello(state: &State, params: Value) -> (Response, Access) {
    let params: HelloParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(err) => {
            let error = RpcError::new(error_code::INVALID_PARAMS, err.to_string());
            return (Response::err(Value::Null, error), Access::None);
        }
    };
    let result = HelloResult {
        protocol: PROTOCOL_VERSION,
        registry_hash: state.fingerprint.clone(),
        daemon_version: env!("CARGO_PKG_VERSION").into(),
        pid: std::process::id(),
    };
    if params.protocol != PROTOCOL_VERSION || params.registry_hash != state.fingerprint {
        let data = serde_json::to_value(&result).unwrap_or(Value::Null);
        let error = RpcError::new(
            error_code::VERSION_MISMATCH,
            "데몬과 클라이언트의 프로토콜이나 연산 목록이 다르다. 데몬을 다시 시작한다",
        )
        .with_data(data);
        let access = if params.protocol == PROTOCOL_VERSION {
            Access::Admin
        } else {
            Access::None
        };
        return (Response::err(Value::Null, error), access);
    }
    match serde_json::to_value(result) {
        Ok(value) => (Response::ok(Value::Null, value), Access::Full),
        Err(err) => (
            Response::err(
                Value::Null,
                RpcError::new(error_code::INTERNAL_ERROR, err.to_string()),
            ),
            Access::None,
        ),
    }
}

fn stats(state: &State) -> Value {
    json!({
        "pid": std::process::id(),
        "daemon_version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": state.started.elapsed().as_secs(),
        "connections": state.connections.load(Ordering::SeqCst),
        "calls_in_flight": state.calls.load(Ordering::SeqCst),
        "idle_releases": state.idle_releases.load(Ordering::SeqCst),
        "engine": state.engine.stats(),
        "services": state.services.lock().map(|s| Value::Object(s.clone())).unwrap_or_default(),
    })
}

fn spawn_call(state: &Arc<State>, writer: &Writer, in_flight: &InFlight, id: Value, params: Value) {
    let params: CallParams = match serde_json::from_value(params) {
        Ok(p) => p,
        Err(err) => {
            let writer = writer.clone();
            let error = RpcError::new(error_code::INVALID_PARAMS, err.to_string());
            tokio::spawn(async move { writer.send(&Response::err(id, error)).await });
            return;
        }
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let call = match Call::begin(state, &params.op, Arc::clone(&cancel)) {
        Ok(call) => call,
        Err(error) => {
            let writer = writer.clone();
            tokio::spawn(async move { writer.send(&operation_failed(id, &error)).await });
            return;
        }
    };
    let key = id.to_string();
    if let Ok(mut map) = in_flight.lock() {
        map.insert(key.clone(), cancel);
    }
    let writer = writer.clone();
    let in_flight = Arc::clone(in_flight);
    let artifact_dir = params
        .artifact_dir
        .map_or_else(|| state.artifact_dir.clone(), PathBuf::from);
    tokio::spawn(async move {
        let reply = run_call(call, &writer, id, params.input, artifact_dir.clone()).await;
        if let Ok(mut map) = in_flight.lock() {
            map.remove(&key);
        }
        if let Err(FrameError::TooLarge { limit }) = writer.send(&reply).await {
            let fallback = oversized_reply(&artifact_dir, reply, limit);
            let _ = writer.send(&fallback).await;
        }
    });
}

/// 결과가 IPC 한 줄 상한을 넘으면 파일로 쓰고 그 경로를 알린다(클라이언트가 읽고 지운다).
/// 같은 사용자의 프로세스끼리만 오가므로 산출물 디렉터리에 둔다.
fn oversized_reply(dir: &Path, reply: Response, limit: usize) -> Response {
    let id = reply.id.clone();
    let Some(result) = reply.result else {
        // 오류 응답이 상한을 넘을 일은 거의 없다. 넘으면 짧은 오류로 바꾼다.
        let error = RpcError::new(error_code::INTERNAL_ERROR, "오류 응답이 IPC 상한을 넘었다");
        return Response::err(id, error);
    };
    match write_result_file(dir, &result) {
        Ok(path) => Response::err(
            id,
            RpcError::new(
                error_code::RESULT_IN_FILE,
                format!("결과가 {limit} 바이트를 넘어 파일로 넘긴다"),
            )
            .with_data(json!({ "path": path })),
        ),
        Err(err) => Response::err(
            id,
            RpcError::new(
                error_code::INTERNAL_ERROR,
                format!("결과가 IPC 상한을 넘었고 파일로도 쓰지 못했다: {err}"),
            ),
        ),
    }
}

fn write_result_file(dir: &Path, result: &Value) -> std::io::Result<PathBuf> {
    use std::io::Write as _;
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::fs::create_dir_all(dir)?;
    let bytes = serde_json::to_vec(result).map_err(std::io::Error::other)?;
    // 공유 임시 폴더일 수 있다. 다른 사용자가 미리 만든 파일·심볼릭 링크를 따라가지 않도록
    // 새 파일로만 연다(create_new = O_EXCL). 이미 있으면 다음 이름을 쓴다.
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    for _ in 0..16 {
        let name = format!(
            "result-{}-{nanos}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = dir.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(&bytes)?;
                file.flush()?;
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "결과 파일 이름을 만들지 못했다",
    ))
}

/// IPC 어댑터: [`Call`] 을 돌리며 하트비트·진행률을 보내고, 자리를 기다리다 취소되면 그만둔다.
/// 응답을 만들기 전에 `call` 을 놓아 진행 중 호출 수가 응답보다 먼저 줄어든다.
async fn run_call(
    call: Call,
    writer: &Writer,
    id: Value,
    input: Value,
    artifact_dir: PathBuf,
) -> Response {
    // 진행률은 blocking 스레드에서 채널로 넘기고, 하트비트와 함께 이 작업이 보낸다.
    let (progress_tx, mut progress_rx) = mpsc::unbounded_channel::<String>();
    let started = AtomicBool::new(false);
    let call = Arc::new(call);
    // reload 문·비용 등급 자리를 기다리는 동안에도 하트비트와 취소가 살아 있어야 한다.
    // 그래서 기다림과 실행을 한 future 로 묶고 아래 루프에서 하트비트와 함께 돌린다.
    let result = {
        let work = async {
            let _admission = call.admit().await?;
            started.store(true, Ordering::SeqCst);
            let worker = Arc::clone(&call);
            tokio::task::spawn_blocking(move || {
                worker.execute(input, artifact_dir, move |message| {
                    let _ = progress_tx.send(message);
                })
            })
            .await
            .unwrap_or_else(|join| Err(AppError::internal(format!("연산이 끝나지 않았다: {join}"))))
        };
        tokio::pin!(work);

        let mut heartbeat = tokio::time::interval(call.state.heartbeat);
        heartbeat.tick().await; // 첫 틱은 바로 온다.
        let mut cancel_poll = tokio::time::interval(Duration::from_millis(100));
        loop {
            tokio::select! {
                result = &mut work => break result,
                Some(message) = progress_rx.recv() => {
                    send_progress(writer, &id, Some(message)).await;
                    heartbeat.reset();
                }
                _ = heartbeat.tick() => send_progress(writer, &id, None).await,
                // 자리를 기다리다 취소되면 기다림을 그만둔다(실행 중이면 연산이 스스로 멈춘다).
                _ = cancel_poll.tick() => {
                    if call.cancel.load(Ordering::Relaxed) && !started.load(Ordering::SeqCst) {
                        break Err(AppError::new(wz_app::ErrorCode::Cancelled, "취소됐다"));
                    }
                }
            }
        }
    };
    call.log(&result);
    drop(call);
    match result {
        Ok(output) => Response::ok(id, output),
        Err(error) => operation_failed(id, &error),
    }
}

async fn send_progress(writer: &Writer, id: &Value, message: Option<String>) {
    let params = ProgressParams {
        id: id.clone(),
        message,
    };
    if let Ok(value) = serde_json::to_value(params) {
        let _ = writer
            .send(&Request::notification(method::PROGRESS, value))
            .await;
    }
}

fn operation_failed(id: Value, error: &AppError) -> Response {
    let data = serde_json::to_value(error).unwrap_or(Value::Null);
    Response::err(
        id,
        RpcError::new(error_code::OPERATION_FAILED, error.message.clone()).with_data(data),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_generated_temp_names_are_cleaned() {
        let hash = "a".repeat(64);
        assert!(is_artifact_temp_name(&format!("{hash}.tmp-123-0")));
        assert!(!is_artifact_temp_name("report.tmp-backup"));
        assert!(!is_artifact_temp_name(&format!("{hash}.tmp-123")));
        assert!(!is_artifact_temp_name(&format!("{hash}.tmp-12x-0")));
        assert!(!is_artifact_temp_name(&format!(
            "{}.tmp-1-2",
            "a".repeat(63)
        )));
        assert!(!is_artifact_temp_name(&format!("{hash}.png")));
    }

    #[test]
    fn admin_access_only_allows_stats_and_shutdown() {
        assert!(Access::Admin.allows(method::SHUTDOWN));
        assert!(Access::Admin.allows(method::STATS));
        assert!(!Access::Admin.allows(method::CALL));
        assert!(!Access::Admin.allows(method::RELOAD));
        assert!(!Access::None.allows(method::STATS));
        assert!(Access::Full.allows(method::CALL));
    }
}
