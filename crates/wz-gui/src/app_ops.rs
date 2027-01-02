// wz-gui — `wz-app` 연산 다리 (#62, #183, ADR-0007).
//
// GUI 는 paseo 처럼 데몬에 붙는 창이다(#181). 켜질 때 데몬에 붙고, 없으면 `wz daemon start` 로
// 띄운다([`AppOps::start_daemon`]). 워커가 부르는 연산(트리 자식 목록, PNG)은 데몬에 맡겨 에이전트
// (`wz mcp`·`wz call`)와 같은 열린 아카이브·캐시를 쓴다. 연산 이름과 입출력이 같으므로 화면에 보이는
// 자식 목록·PNG 가 `wz call node.list`·`wz export-png` 와 어긋나지 않는다. 데몬을 띄울 수 없거나 다른
// 빌드이면 같은 연산을 프로세스 안에서 돌리고 상태 표시줄에 알린다. GUI 를 닫아도 데몬은 남는다.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

use crossbeam_channel::{Receiver, Sender};
use serde_json::{json, Value};
use wz_app::ops::UnityListItem;
use wz_app::{AppError, ArtifactPolicy, Engine, OpContext};

/// 데몬 연결 상태. 상태 표시줄에 보인다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonStatus {
    /// 데몬을 쓰지 않는다(`WZ_DAEMON=off`, 시험의 기본).
    Off,
    /// 붙거나 띄우는 중. 그동안의 연산은 프로세스 안에서 돈다.
    Starting,
    /// 데몬에 붙었다.
    Connected {
        /// 데몬 pid.
        pid: u32,
        /// 데몬 안의 MCP HTTP(#186). 붙은 뒤 따로 묻는다(연산 결과를 막지 않는다).
        mcp_http: McpHttpView,
    },
    /// 데몬을 쓰지 못해 프로세스 안에서 돈다. 까닭.
    Local(String),
}

/// 상태 표시줄이 아는 MCP HTTP 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpHttpView {
    /// 데몬에 묻는 중.
    Checking,
    /// 데몬이 알려 준 상태.
    Known(wz_client::McpHttp),
    /// 묻지 못했다(데몬 `stats` 실패). 꺼짐과 다르다.
    Unknown(String),
}

impl DaemonStatus {
    /// 상태 표시줄 문구.
    pub fn label(&self) -> String {
        match self {
            Self::Off => "데몬 꺼짐".to_owned(),
            Self::Starting => "데몬 연결 중…".to_owned(),
            Self::Connected {
                pid,
                mcp_http: McpHttpView::Known(wz_client::McpHttp::Listening { .. }),
            } => format!("데몬 연결됨 (pid {pid}) · MCP HTTP"),
            Self::Connected { pid, .. } => format!("데몬 연결됨 (pid {pid})"),
            Self::Local(_) => "데몬 없이 실행 중".to_owned(),
        }
    }

    /// 상세 보기·마우스를 올렸을 때 보일 까닭·MCP HTTP 주소.
    pub fn detail(&self) -> Option<String> {
        match self {
            Self::Local(why) => Some(why.clone()),
            Self::Connected { mcp_http, .. } => Some(match mcp_http {
                McpHttpView::Checking => "MCP HTTP 상태를 데몬에 묻는 중".to_owned(),
                McpHttpView::Unknown(why) => format!("MCP HTTP 상태를 확인할 수 없음: {why}"),
                McpHttpView::Known(http @ wz_client::McpHttp::Listening { url, token_file }) => {
                    let mut text = format!(
                        "MCP HTTP: {url}\n토큰 파일: {}",
                        token_file.as_deref().unwrap_or("?")
                    );
                    if let Some(target) = http.serve_target() {
                        text.push_str(&format!("\ntailnet 에 열기: tailscale serve --bg {target}"));
                    }
                    text
                }
                McpHttpView::Known(wz_client::McpHttp::Starting) => {
                    "MCP HTTP 시작 중 (데몬이 여는 중)".to_owned()
                }
                McpHttpView::Known(wz_client::McpHttp::Failed(err)) => {
                    format!("MCP HTTP 를 열지 못했다: {err}")
                }
                McpHttpView::Known(wz_client::McpHttp::Off) => {
                    "MCP HTTP 꺼짐 (daemon.toml 의 [mcp_http] 로 켠다)".to_owned()
                }
            }),
            _ => None,
        }
    }

    /// 복사할 MCP HTTP 주소와 `tailscale serve` 명령. 듣고 있을 때만.
    pub fn mcp_http_copy(&self) -> Option<(String, String)> {
        match self {
            Self::Connected {
                mcp_http: McpHttpView::Known(http @ wz_client::McpHttp::Listening { url, .. }),
                ..
            } => http
                .serve_target()
                .map(|target| (url.clone(), format!("tailscale serve --bg {target}"))),
            _ => None,
        }
    }
}

/// 데몬 `stats` 에서 MCP HTTP 상태를 읽는다.
fn fetch_mcp_http() -> McpHttpView {
    match wz_client::daemon_stats() {
        Ok(stats) => McpHttpView::Known(wz_client::McpHttp::from_stats(&stats)),
        Err(err) => McpHttpView::Unknown(err.to_string()),
    }
}

/// Unity 패널 미리보기 한 장(`unity.image` 를 풀어 둔 것).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnityPicture {
    pub width: u32,
    pub height: u32,
    /// RGBA8(straight alpha).
    pub rgba: Vec<u8>,
}

/// Unity 패널 미리보기: 그림(없거나 읽지 못했을 수 있다)과 그 마디의 지역판.
#[derive(Debug, Clone, PartialEq)]
pub struct UnityPreview {
    /// 고른(또는 원본 우선순위) 지역판의 그림. 그 지역판에 프레임이 없으면 `Ok(None)`, 시트를
    /// 읽지 못했으면 그 오류.
    pub picture: Result<Option<UnityPicture>, AppError>,
    /// 이 마디의 지역판(열쇠 밖 그림은 페이지 이름). 그림이 없거나 읽지 못해도 채워, 다른 지역판을
    /// 고를 수 있게 한다.
    pub regions: Vec<String>,
}

/// 인스펙터가 저장할 노드와 그 출처. [`AppOps::request_canvas_png`]·[`AppOps::request_anim`] 이 받는다.
#[derive(Debug, Clone)]
pub struct SaveSource {
    /// 노드가 든 파일과 그 안 가상 경로. 알면 데몬에 맡긴다(#195).
    pub at: Option<(PathBuf, String)>,
    /// 노드가 든 아카이브.
    pub archive: Arc<wz_core::WzArchive>,
    /// 그 아카이브 파일. `_outlink` 픽셀을 이 위 데이터 루트에서 찾는다.
    pub archive_path: Option<PathBuf>,
    /// 노드가 든 이미지. `_inlink` 를 여기서 찾는다.
    pub image_root: wz_core::image::Node,
    /// 저장할 노드(이미지 자체이거나 그 안 노드).
    pub target: wz_core::image::Node,
}

/// 트리에 보일 자식 노드 하나(`node.list` 결과).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeChild {
    pub name: String,
    /// 트리 종류(`canvas`, `prop`, `val` …).
    pub kind: String,
    /// 자식이 있어 펼칠 수 있는지.
    pub expandable: bool,
}

/// 워커가 끝낸 일. UI 스레드가 [`AppOps::try_recv`] 로 매 프레임 받는다.
#[derive(Debug)]
pub enum OpsDone {
    /// 이미지 자식 목록.
    Children {
        /// 요청한 아카이브. 그사이 다른 파일을 열었으면 버린다.
        root: PathBuf,
        /// 트리 경로(`/이름.img`).
        path: String,
        /// 자식들 또는 오류 메시지.
        result: Result<Vec<TreeChild>, String>,
    },
    /// 애니메이션(GIF·APNG) 저장.
    Anim {
        /// 쓴 파일.
        out: PathBuf,
        /// 오류 메시지.
        result: Result<(), String>,
    },
    /// PNG 저장.
    Png {
        /// 쓴 파일.
        out: PathBuf,
        /// 오류 메시지.
        result: Result<(), String>,
    },
}

/// GUI 가 들고 있는 연산 엔진. 열린 아카이브 캐시를 호출끼리 나눈다.
///
/// 연산은 아카이브 전체 디렉터리를 다시 읽을 수 있으므로 UI 스레드에서 부르지 않는다
/// (`docs/gui-architecture.md` §5). `request_*` 가 워커 스레드를 띄우고 결과는 채널로 온다.
#[derive(Debug, Clone)]
pub struct AppOps {
    engine: Arc<Engine>,
    done_tx: Sender<OpsDone>,
    done_rx: Receiver<OpsDone>,
    /// 결과를 보낸 뒤 깨울 egui 컨텍스트. 입력이 없어 멈춘 화면도 결과가 오면 다시 그린다.
    waker: Arc<OnceLock<egui::Context>>,
    /// 데몬 연결 상태. [`AppOps::start_daemon`] 전에는 [`DaemonStatus::Off`] 라 프로세스 안에서 돈다.
    daemon: Arc<Mutex<DaemonStatus>>,
    /// 연결 관측 순번. 요청마다 보내기 전에 하나 받고, 상태는 가장 늦게 보낸 요청의 관측으로만
    /// 고친다(늦게 끝난 옛 요청이 상태를 되돌리지 않게).
    observations: Arc<Observations>,
    /// 데몬과 말하는 방법(시험에서 바꾼다).
    backend: Backend,
}

/// 연결 관측 순번([`AppOps::observe`]).
#[derive(Debug, Default)]
struct Observations {
    /// 다음에 줄 순번(1 부터).
    next: std::sync::atomic::AtomicU64,
    /// 상태에 마지막으로 반영한 관측의 순번. `daemon` 잠금 안에서만 바꾼다.
    applied: std::sync::atomic::AtomicU64,
}

/// MCP HTTP 가 아직 "시작 중"이면 다시 묻는 간격과 횟수(약 1분).
const MCP_STARTING_RETRY: std::time::Duration = std::time::Duration::from_millis(500);
const MCP_STARTING_TRIES: u32 = 120;

/// 연산을 데몬에 맡기는 함수: (연산, 입력, 산출물 폴더) → 중계 결과와 그 요청을 받은 데몬 pid.
type RelayFn = Arc<dyn Fn(&str, &Value, &Path) -> wz_client::Traced + Send + Sync>;
/// 데몬의 MCP HTTP 상태를 묻는 함수.
type FetchMcpFn = Arc<dyn Fn() -> McpHttpView + Send + Sync>;

/// [`AppOps`] 가 데몬과 말하는 방법. 기본은 `wz-client`, 시험은 가짜.
#[derive(Clone)]
struct Backend {
    relay: RelayFn,
    fetch_mcp: FetchMcpFn,
}

impl std::fmt::Debug for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Backend")
    }
}

impl Default for Backend {
    fn default() -> Self {
        Self {
            relay: Arc::new(|op, input, artifact_dir| {
                wz_client::relay_op_traced(
                    wz_client::Mode::Auto,
                    op,
                    input,
                    artifact_dir,
                    &AtomicBool::new(false),
                )
            }),
            fetch_mcp: Arc::new(fetch_mcp_http),
        }
    }
}

impl Default for AppOps {
    fn default() -> Self {
        let (done_tx, done_rx) = crossbeam_channel::unbounded();
        Self {
            engine: Arc::default(),
            done_tx,
            done_rx,
            waker: Arc::default(),
            daemon: Arc::new(Mutex::new(DaemonStatus::Off)),
            observations: Arc::default(),
            backend: Backend::default(),
        }
    }
}

impl AppOps {
    /// 산출물(PNG 등) 폴더. 데몬에 맡긴 연산도 여기에 쓰고 GUI 가 읽는다.
    fn artifact_dir() -> PathBuf {
        std::env::temp_dir().join("wzcr-gui-artifacts")
    }

    pub fn context() -> OpContext {
        OpContext::new(
            Arc::new(AtomicBool::new(false)),
            ArtifactPolicy::new(Self::artifact_dir()),
        )
    }

    /// 지금 데몬 연결 상태.
    pub fn daemon_status(&self) -> DaemonStatus {
        self.daemon
            .lock()
            .map_or(DaemonStatus::Off, |status| status.clone())
    }

    fn set_daemon_status(&self, status: DaemonStatus) {
        if let Ok(mut current) = self.daemon.lock() {
            if *current != status {
                *current = status;
                if let Some(ctx) = self.waker.get() {
                    ctx.request_repaint();
                }
            }
        }
    }

    /// 요청을 보내기 전에 받는 연결 관측 순번.
    fn next_observation(&self) -> u64 {
        self.observations
            .next
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1
    }

    /// 순번 `seq` 의 요청이 본 연결로 상태를 고친다. 더 늦게 보낸 요청이 이미 고쳤으면 이 관측은
    /// 버린다. `update` 가 지금 상태를 보고 새 상태를 돌려주면 그것으로 바꾸고 true.
    fn observe(
        &self,
        seq: u64,
        update: impl FnOnce(&DaemonStatus) -> Option<DaemonStatus>,
    ) -> bool {
        use std::sync::atomic::Ordering;
        let Ok(mut current) = self.daemon.lock() else {
            return false;
        };
        if seq < self.observations.applied.load(Ordering::SeqCst) {
            return false;
        }
        self.observations.applied.store(seq, Ordering::SeqCst);
        match update(&current) {
            Some(status) if status != *current => {
                *current = status;
                drop(current);
                if let Some(ctx) = self.waker.get() {
                    ctx.request_repaint();
                }
                true
            }
            _ => false,
        }
    }

    /// 데몬에 붙는다. 떠 있지 않으면 이 프로그램 옆(없으면 `PATH`)의 `wz daemon start` 로 띄운다.
    /// 시간이 걸릴 수 있어 워커 스레드에서 한다. `WZ_DAEMON=off` 면 붙지 않는다.
    pub fn start_daemon(&self) {
        self.start_daemon_with(wz_client::wz_program());
    }

    /// [`Self::start_daemon`] 이되 `wz` 프로그램을 정한다(시험용).
    pub fn start_daemon_with(&self, wz: PathBuf) {
        let mode = match wz_client::Mode::from_env() {
            Ok(wz_client::Mode::Off) => {
                self.set_daemon_status(DaemonStatus::Off);
                return;
            }
            Ok(_) => None,
            Err(why) => Some(why),
        };
        if let Some(why) = mode {
            self.set_daemon_status(DaemonStatus::Local(why));
            return;
        }
        self.set_daemon_status(DaemonStatus::Starting);
        let ops = self.clone();
        let seq = self.next_observation();
        std::thread::spawn(move || match wz_client::ensure_running(&wz) {
            Ok(info) => ops.connected_as(seq, info.pid),
            Err(why) => {
                ops.observe(seq, |_| {
                    Some(DaemonStatus::Local(format!(
                        "데몬을 쓰지 못해 프로세스 안에서 실행한다: {why}"
                    )))
                });
            }
        });
    }

    /// 순번 `seq` 의 요청이 데몬 `pid` 에 붙었다. 상태가 이미 그 데몬이면 그대로 두고, 아니면
    /// 붙었다고 적은 뒤 MCP HTTP 상태를 다른 스레드에서 묻는다([`Self::fetch_mcp_for`]).
    fn connected_as(&self, seq: u64, pid: u32) {
        let changed = self.observe(seq, |current| {
            (!matches!(current, DaemonStatus::Connected { pid: now, .. } if *now == pid)).then_some(
                DaemonStatus::Connected {
                    pid,
                    mcp_http: McpHttpView::Checking,
                },
            )
        });
        if changed {
            let fetch = Arc::clone(&self.backend.fetch_mcp);
            self.fetch_mcp_for(pid, move || fetch());
        }
    }

    /// 데몬 `pid` 에 붙었다고 적고(새 관측), MCP HTTP 상태를 `fetch` 로 물어 채운다(시험용 입구).
    #[cfg(test)]
    fn connected(&self, pid: u32, fetch: impl Fn() -> McpHttpView + Send + 'static) {
        let seq = self.next_observation();
        if self.observe(seq, |_| {
            Some(DaemonStatus::Connected {
                pid,
                mcp_http: McpHttpView::Checking,
            })
        }) {
            self.fetch_mcp_for(pid, fetch);
        }
    }

    /// MCP HTTP 상태를 다른 스레드에서 `fetch` 로 물어 `pid` 의 연결 상태에 채운다. 그동안 상태는
    /// [`McpHttpView::Checking`] 이고 연산은 기다리지 않는다. 그사이 상태가 바뀌었으면(끊김·다른
    /// 데몬) 답을 버린다. 답이 "시작 중"이면 끝날 때까지 다시 묻는다(GUI 가 쉬고 있어도
    /// 준비·실패로 바뀐 것을 보이게, #198).
    fn fetch_mcp_for(&self, pid: u32, fetch: impl Fn() -> McpHttpView + Send + 'static) {
        let ops = self.clone();
        std::thread::spawn(move || {
            for attempt in 0..MCP_STARTING_TRIES {
                if attempt > 0 {
                    std::thread::sleep(MCP_STARTING_RETRY);
                }
                let mcp_http = fetch();
                let starting = mcp_http == McpHttpView::Known(wz_client::McpHttp::Starting);
                if let Ok(mut current) = ops.daemon.lock() {
                    if matches!(*current, DaemonStatus::Connected { pid: now, .. } if now == pid) {
                        *current = DaemonStatus::Connected { pid, mcp_http };
                    } else {
                        return;
                    }
                }
                if let Some(ctx) = ops.waker.get() {
                    ctx.request_repaint();
                }
                if !starting {
                    return;
                }
            }
        });
    }

    /// 데몬에 연산을 맡긴다. 데몬을 쓰지 않으면(꺼짐·붙는 중·없음) `None` 이고, 호출자가 프로세스
    /// 안에서 돌린다. 결과에 따라 상태 표시줄도 고친다.
    fn relay(&self, op: &str, input: &Value) -> Option<Result<Value, AppError>> {
        self.relay_in(op, input, &Self::artifact_dir())
    }

    /// [`Self::relay`] 이되 산출물 폴더를 정한다.
    fn relay_in(
        &self,
        op: &str,
        input: &Value,
        artifact_dir: &Path,
    ) -> Option<Result<Value, AppError>> {
        self.relay_traced_in(op, input, artifact_dir)
            .map(|(result, _)| result)
    }

    /// [`Self::relay_in`] 이되 그 요청을 받은 데몬 pid 도 돌려준다(쪽을 이어 받을 때 같은 데몬인지).
    fn relay_traced_in(
        &self,
        op: &str,
        input: &Value,
        artifact_dir: &Path,
    ) -> Option<(Result<Value, AppError>, Option<u32>)> {
        if matches!(
            self.daemon_status(),
            DaemonStatus::Off | DaemonStatus::Starting
        ) {
            return None;
        }
        let seq = self.next_observation();
        let traced = (self.backend.relay)(op, input, artifact_dir);
        match traced.relayed {
            wz_client::Relayed::Done(result) => {
                // 이 요청을 받은 데몬이 표시와 다르면(끊겼다 다시 붙음·데몬이 바뀜) 그 pid 로 고친다.
                // 결과는 바로 돌려주고 MCP HTTP 는 따로 묻는다. 더 늦게 보낸 요청이 먼저 고쳤으면
                // 이 관측은 버린다.
                if let Some(pid) = traced.daemon_pid {
                    self.connected_as(seq, pid);
                }
                Some((result, traced.daemon_pid))
            }
            wz_client::Relayed::Local(why) => {
                let why = why.unwrap_or_else(|| {
                    "데몬이 꺼져 있어 프로세스 안에서 실행한다 (`wz daemon start`)".to_owned()
                });
                self.observe(seq, |_| Some(DaemonStatus::Local(why)));
                None
            }
            // Auto 라 오지 않지만, 오면 프로세스 안에서 돈다.
            wz_client::Relayed::Required(why) => {
                self.observe(seq, |_| Some(DaemonStatus::Local(why)));
                None
            }
        }
    }

    /// 연산 `op` 을 부른다. 데몬에 붙어 있으면 데몬에 맡기고, 아니면 같은 연산을 프로세스 안에서
    /// 돌린다. 산출물을 내는 연산은 [`Self::call_with`] 로 부른다. UI 스레드에서 부르지 않는다.
    pub fn call(&self, op: &str, input: &Value) -> Result<Value, AppError> {
        self.call_with(op, input, |out| Ok(out.clone()))
    }

    /// [`Self::call`] 이되, 산출물 폴더를 지우기 전에 `read` 가 출력에서 필요한 것을 읽는다
    /// ([`wz_app::read_artifact`]). 데몬이 쓴 산출물을 읽지 못하면 프로세스 안에서 다시 한다.
    pub fn call_with<T>(
        &self,
        op: &str,
        input: &Value,
        read: impl Fn(&Value) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let dir = Self::own_artifact_dir();
        let relayed = self.read_relayed(op, input, &dir, &read);
        let result = relayed.unwrap_or_else(|| {
            let cx = OpContext::new(
                Arc::new(AtomicBool::new(false)),
                ArtifactPolicy::new(dir.clone()),
            );
            wz_app::Registry::builtin()
                .dispatch(&self.engine, op, input.clone(), &cx)
                .and_then(|out| read(&out))
        });
        let _ = std::fs::remove_dir_all(&dir);
        result
    }

    /// 데몬에 맡기고 출력에서 필요한 것을 읽는다. `None` 이면 프로세스 안에서 한다: 데몬을 쓰지 않을
    /// 때, 그리고 산출물 파일을 쓰거나 읽지 못했을 때. 연산 자체의 오류는 그대로 돌려준다.
    fn read_relayed<T>(
        &self,
        op: &str,
        input: &Value,
        dir: &Path,
        read: impl Fn(&Value) -> Result<T, AppError>,
    ) -> Option<Result<T, AppError>> {
        match self.relay_in(op, input, dir)?.and_then(|out| read(&out)) {
            Err(err) if err.is_artifact_io() => None,
            done => Some(done),
        }
    }

    /// 이 요청만 쓰는 산출물 폴더.
    fn own_artifact_dir() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        Self::artifact_dir().join(format!(
            "export-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }

    /// 연산을 돌리는 엔진. Unity 패널도 이것을 써서 같은 Classic World 원본(카탈로그·캐시)을
    /// 메인 트리와 나눈다.
    pub fn engine(&self) -> &Arc<Engine> {
        &self.engine
    }

    /// Classic World 폴더의 이미지·소리 묶음 논리 경로 전부. 트리 검색이 접힌 가지 아래까지
    /// 찾는 데 쓴다. 원본은 엔진에 캐시돼 있어 두 번째부터는 색인을 다시 만들지 않는다.
    pub fn unity_paths(&self, root: &Path) -> Result<Vec<String>, AppError> {
        let source = self.engine.unity_source(root)?;
        Ok(wz_app::ops::unity_catalog_paths(&source))
    }

    /// Classic World 폴더를 연다(`unity.info`). 패널 위쪽 한 줄(클라이언트 이름·번들 수·이미지 수)을
    /// 돌려준다. 데몬에 붙어 있으면 데몬이 색인을 만들고 들고 있는다(#195).
    ///
    /// 뒤 연산의 `root` 는 고른 폴더를 그대로 쓴다. 연산은 고른 폴더에서 같은 번들 폴더를 찾고 엔진
    /// 캐시도 번들 폴더로 묶인다. `bundle_dir` 문자열은 표시용이라, UTF-8 이 아닌 하위 경로나 링크
    /// 대상이면 다른 경로가 되므로 쓰지 않는다.
    pub fn unity_open(&self, root: &Path) -> Result<String, AppError> {
        let relayed = root
            .to_str()
            .and_then(|r| self.relay("unity.info", &json!({ "root": r })));
        let out = match relayed {
            Some(out) => out?,
            None => serde_json::to_value(wz_app::ops::unity_info(&self.engine, root)?)
                .map_err(|err| AppError::internal(err.to_string()))?,
        };
        Ok(format!(
            "{} · 번들 {} · 이미지 {}",
            out["client"]["display_name"]
                .as_str()
                .unwrap_or("이름 없는 클라이언트"),
            out["bundles"].as_u64().unwrap_or(0),
            out["images"].as_u64().unwrap_or(0)
        ))
    }

    /// Classic World 폴더의 논리 경로 `path` 한 단계 목록(`unity.list`).
    pub fn unity_list(&self, root: &Path, path: &str) -> Result<Vec<UnityListItem>, AppError> {
        let relayed = root
            .to_str()
            .and_then(|r| self.relay("unity.list", &json!({ "root": r, "path": path })));
        match relayed {
            Some(out) => serde_json::from_value(out?["items"].take())
                .map_err(|err| AppError::internal(format!("unity.list 응답을 읽지 못했다: {err}"))),
            None => Ok(wz_app::ops::unity_list(&self.engine, root, path)?.items),
        }
    }

    /// 그림 마디의 미리보기(`unity.image`). 그림이 없거나 읽지 못해도 지역판은 돌려준다(자동으로
    /// 고른 지역판만 문제일 때 다른 지역판을 고를 수 있게). `region` 이 이 마디의 지역판이 아니라고
    /// 확인되면 원본 우선순위로 다시 읽는다(다른 항목에서 고른 지역판을 이어 쓰다 없을 때). 있는
    /// 지역판을 읽지 못한 것은 다른 지역판으로 바꾸지 않고 그 오류를 돌려준다.
    pub fn unity_picture(&self, root: &Path, path: &str, region: Option<&str>) -> UnityPreview {
        if let Some(root_text) = root.to_str() {
            let ask = |region: Option<&str>| {
                let mut input = json!({ "root": root_text, "path": path });
                if let Some(region) = region {
                    input["region"] = Value::from(region);
                }
                self.artifact_output_via_daemon("unity.image", &input, "png")
            };
            let regions_of = |value: &Value| -> Option<Vec<String>> {
                serde_json::from_value(value.get("regions")?.clone()).ok()
            };
            let mut done = ask(region);
            // 이 마디에 없는 지역판이라고 확인될 때만(오류의 `details.regions` 에 없다) 다시 읽는다.
            if let (Some(wanted), Some(Err(err))) = (region, &done) {
                let unknown = err
                    .details
                    .as_ref()
                    .and_then(regions_of)
                    .is_some_and(|known| !known.iter().any(|r| r == wanted));
                if unknown {
                    done = ask(None);
                }
            }
            match done {
                Some(Ok((out, png))) => {
                    return UnityPreview {
                        picture: wz_image::decode_png_rgba8(&png)
                            .map(|(width, height, rgba)| {
                                Some(UnityPicture {
                                    width,
                                    height,
                                    rgba,
                                })
                            })
                            .map_err(AppError::internal),
                        regions: regions_of(&out).unwrap_or_default(),
                    };
                }
                Some(Err(err)) => {
                    let regions = err
                        .details
                        .as_ref()
                        .and_then(regions_of)
                        .unwrap_or_default();
                    // 데몬의 `unity.image` 는 그림이 없는 마디를 `not_found` 로 알린다.
                    let picture = if err.code == wz_app::ErrorCode::NotFound {
                        Ok(None)
                    } else {
                        Err(err)
                    };
                    return UnityPreview { picture, regions };
                }
                None => {}
            }
        }
        let source = match self.engine.unity_source(root) {
            Ok(source) => source,
            Err(err) => {
                return UnityPreview {
                    picture: Err(err),
                    regions: Vec::new(),
                }
            }
        };
        let regions = wz_app::ops::unity_regions(&source, path);
        let region = region.filter(|r| regions.iter().any(|known| known == r));
        let picture = wz_app::ops::unity_rgba(&source, path, region).map(|image| {
            image.map(|image| UnityPicture {
                width: image.width,
                height: image.height,
                rgba: image.rgba.clone(),
            })
        });
        UnityPreview { picture, regions }
    }

    /// 그림 마디를 PNG 파일 바이트로(`unity.image`).
    pub fn unity_png(
        &self,
        root: &Path,
        path: &str,
        region: Option<&str>,
    ) -> Result<Vec<u8>, AppError> {
        if let Some(root_text) = root.to_str() {
            let mut input = json!({ "root": root_text, "path": path });
            if let Some(region) = region {
                input["region"] = Value::from(region);
            }
            if let Some(done) = self.artifact_via_daemon("unity.image", &input, "png") {
                return done;
            }
        }
        let source = self.engine.unity_source(root)?;
        Ok(wz_app::ops::unity_png(&source, path, region)?.bytes)
    }

    /// 소리 조각을 Ogg Vorbis 파일 바이트로(`unity.sound`).
    pub fn unity_ogg(&self, root: &Path, path: &str) -> Result<Vec<u8>, AppError> {
        if let Some(root_text) = root.to_str() {
            let input = json!({ "root": root_text, "path": path });
            if let Some(done) = self.artifact_via_daemon("unity.sound", &input, "ogg") {
                return done;
            }
        }
        let source = self.engine.unity_source(root)?;
        Ok(wz_app::ops::unity_ogg(&source, path)?.bytes)
    }

    /// `root`(WZ 파일이나 데이터 루트)의 가상 경로 `path` 아래 자식을 `(이름, 트리 종류)` 로.
    /// `node.list` 와 같은 코드다. 종류는 트리 패널의 표기(`canvas`, `prop`, `val`, …)다.
    pub fn children(&self, root: &Path, path: &str) -> Result<Vec<TreeChild>, AppError> {
        let path = path.trim_start_matches('/');
        // 경로를 JSON 문자열로 보내므로 UTF-8 이 아닌 파일 이름은 프로세스 안에서 연다.
        if let Some(root_text) = root.to_str() {
            if let Some(result) = self.children_via_daemon(root_text, path) {
                return result;
            }
        }
        let children = wz_app::ops::list_children(&self.engine, root, path, &Self::context())?;
        Ok(children
            .into_iter()
            .map(|c| {
                tree_child(
                    c.name,
                    c.kind,
                    c.value_type.as_deref(),
                    c.children.unwrap_or(0),
                )
            })
            .collect())
    }

    /// `node.list` 를 데몬에 맡겨 쪽마다 받는다. 데몬을 쓰지 않으면 `None`.
    fn children_via_daemon(
        &self,
        root: &str,
        path: &str,
    ) -> Option<Result<Vec<TreeChild>, AppError>> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        // 첫 쪽을 준 데몬. 쪽 사이에 데몬이 바뀌면(다른 pid) 두 시점의 목록을 섞지 않는다.
        let mut first_pid: Option<Option<u32>> = None;
        loop {
            let mut input = json!({ "root": root, "path": path, "limit": 5000 });
            if let Some(cursor) = &cursor {
                input["cursor"] = Value::from(cursor.as_str());
            }
            // 데몬을 쓰지 않기로 했으면(첫 쪽이든 쪽 사이에 끊겼든) 받은 쪽을 버리고 프로세스
            // 안에서 처음부터 전체를 읽는다. 두 곳의 쪽을 섞지 않는다.
            let (page, pid) = match self.relay_traced_in("node.list", &input, &Self::artifact_dir())
            {
                Some((Ok(page), pid)) => (page, pid),
                Some((Err(err), _)) => return Some(Err(err)),
                None => return None,
            };
            if *first_pid.get_or_insert(pid) != pid {
                return None;
            }
            for child in page["children"].as_array().into_iter().flatten() {
                let Some(name) = child["name"].as_str() else {
                    continue;
                };
                let kind = match child["kind"].as_str() {
                    Some("directory") => wz_app::NodeKind::Directory,
                    Some("image") => wz_app::NodeKind::Image,
                    _ => wz_app::NodeKind::Property,
                };
                let count = child["children"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(0);
                out.push(tree_child(
                    name.to_owned(),
                    kind,
                    child["value_type"].as_str(),
                    count,
                ));
            }
            match page["next_cursor"].as_str() {
                Some(next) if page["truncated"].as_bool() == Some(true) => {
                    cursor = Some(next.to_owned());
                }
                _ => return Some(Ok(out)),
            }
        }
    }

    /// `canvas.export_png` 와 `wz export-png` 가 쓰는 변환으로 PNG 파일 바이트를 만든다.
    /// 캔버스가 아닌 노드(이미지 포함)면 그 아래 첫 캔버스를 쓴다.
    pub fn export_png(&self, root: &Path, path: &str) -> Result<Vec<u8>, AppError> {
        let path = path.trim_start_matches('/');
        if let Some(root_text) = root.to_str() {
            if let Some(bytes) = self.export_png_via_daemon(root_text, path) {
                return bytes;
            }
        }
        wz_app::ops::export_png(&self.engine, root, path, &Self::context()).map(|image| image.bytes)
    }

    /// `canvas.export_png` 를 데몬에 맡긴다([`Self::artifact_via_daemon`]).
    fn export_png_via_daemon(&self, root: &str, path: &str) -> Option<Result<Vec<u8>, AppError>> {
        self.artifact_via_daemon(
            "canvas.export_png",
            &json!({ "root": root, "path": path }),
            "png",
        )
    }

    /// `canvas.export_anim` 을 데몬에 맡긴다([`Self::artifact_via_daemon`]).
    fn export_anim_via_daemon(
        &self,
        root: &str,
        path: &str,
        as_gif: bool,
    ) -> Option<Result<Vec<u8>, AppError>> {
        let format = if as_gif { "gif" } else { "apng" };
        self.artifact_via_daemon(
            "canvas.export_anim",
            &json!({ "root": root, "path": path, "format": format }),
            "animation",
        )
    }

    /// 파일을 만드는 연산을 데몬에 맡기고 출력의 `field` 산출물 바이트를 받는다
    /// ([`Self::artifact_output_via_daemon`]).
    fn artifact_via_daemon(
        &self,
        op: &str,
        input: &Value,
        field: &str,
    ) -> Option<Result<Vec<u8>, AppError>> {
        self.artifact_output_via_daemon(op, input, field)
            .map(|done| done.map(|(_, bytes)| bytes))
    }

    /// 파일을 만드는 연산을 데몬에 맡기고 출력 JSON 과 그 `field` 산출물 바이트를 받는다. 데몬은
    /// 산출물(응답 안 Base64 나 파일)로 돌려준다(IPC 로 바이너리를 보내지 않는다). 내보내기마다
    /// 전용 임시 폴더를 쓰고 읽은 뒤 그 폴더만 지운다. `None` 은 [`Self::read_relayed`] 와 같다.
    fn artifact_output_via_daemon(
        &self,
        op: &str,
        input: &Value,
        field: &str,
    ) -> Option<Result<(Value, Vec<u8>), AppError>> {
        let dir = Self::own_artifact_dir();
        let done = self.read_relayed(op, input, &dir, |out| {
            wz_app::read_artifact(&out[field]).map(|bytes| (out.clone(), bytes))
        });
        let _ = std::fs::remove_dir_all(&dir);
        done
    }

    /// 인스펙터 저장이 데몬에 맡길 수 있으면 맡긴다. `at` 은 고른 노드가 든 파일과 그 안 가상
    /// 경로다. 경로를 모르거나(디스크에 없는 아카이브) UTF-8 이 아니거나 데몬을 쓰지 않으면 `None`.
    fn saved_via_daemon(
        &self,
        at: Option<&(PathBuf, String)>,
        relay: impl FnOnce(&Self, &str, &str) -> Option<Result<Vec<u8>, AppError>>,
    ) -> Option<Result<Vec<u8>, AppError>> {
        let (root, path) = at?;
        relay(self, root.to_str()?, path.trim_start_matches('/'))
    }

    /// 워커가 결과를 보낸 뒤 다시 그리게 할 컨텍스트. 처음 한 번만 정해진다.
    pub fn set_waker(&self, ctx: &egui::Context) {
        let _ = self.waker.get_or_init(|| ctx.clone());
    }

    /// 결과를 보내고 UI 를 깨운다. 깨우기는 보낸 뒤라야 다음 프레임이 결과를 받는다.
    pub(crate) fn publish(&self, done: OpsDone) {
        let _ = self.done_tx.send(done);
        if let Some(ctx) = self.waker.get() {
            ctx.request_repaint();
        }
    }

    /// 워커에서 [`AppOps::children`] 을 부르고 [`OpsDone::Children`] 을 보낸다.
    pub fn request_children(&self, root: PathBuf, path: String) {
        self.request_children_as(root, path.clone(), path);
    }

    /// [`Self::request_children`] 이되 결과를 트리 경로 `key` 로 보낸다(가상 경로와 트리 경로가
    /// 다를 때, 예: 메인 트리의 Unity 줄 `unity:/Character` → `Character`).
    pub fn request_children_as(&self, root: PathBuf, path: String, key: String) {
        let ops = self.clone();
        std::thread::spawn(move || {
            let result = ops.children(&root, &path).map_err(|err| err.message);
            ops.publish(OpsDone::Children {
                root,
                path: key,
                result,
            });
        });
    }

    /// 워커에서 PNG 를 만들어 `out` 에 쓰고 [`OpsDone::Png`] 을 보낸다.
    pub fn request_png(&self, root: PathBuf, path: String, out: PathBuf) {
        let ops = self.clone();
        std::thread::spawn(move || {
            let result = ops
                .export_png(&root, &path)
                .map_err(|err| err.message)
                .and_then(|png| std::fs::write(&out, png).map_err(|err| err.to_string()));
            ops.publish(OpsDone::Png { out, result });
        });
    }

    /// 워커에서 `target`(이미지 `image_root` 또는 그 안 노드)의 첫 캔버스를 PNG 로 `out` 에 쓰고
    /// [`OpsDone::Png`] 을 보낸다. `canvas.export_png` 처럼 `_outlink` 등 링크를 따라가고, `_inlink`
    /// 는 `image_root` 에서 찾는다.
    ///
    /// `at`(노드가 든 파일과 가상 경로)을 알면 `canvas.export_png` 를 데몬에 맡겨 에이전트와 같은
    /// 캐시를 쓰고(#195), 데몬을 쓰지 않으면 들고 있는 파싱된 노드로 만든다.
    pub fn request_canvas_png(&self, save: SaveSource, out: PathBuf) {
        let ops = self.clone();
        std::thread::spawn(move || {
            let SaveSource {
                at,
                archive,
                archive_path,
                image_root,
                target,
            } = save;
            let bytes = ops
                .saved_via_daemon(at.as_ref(), |ops, root, path| {
                    ops.export_png_via_daemon(root, path)
                })
                .unwrap_or_else(|| {
                    wz_app::ops::export_png_in(
                        &ops.engine,
                        archive,
                        &image_root,
                        &target,
                        archive_path.as_deref(),
                        &Self::context(),
                    )
                    .map(|png| png.bytes)
                });
            let result = bytes
                .map_err(|err| err.message)
                .and_then(|png| std::fs::write(&out, png).map_err(|err| err.to_string()));
            ops.publish(OpsDone::Png { out, result });
        });
    }

    /// 워커에서 `target`(이미지 `image_root` 또는 그 안 노드)의 애니메이션을 GIF(`as_gif`) 또는 APNG 로 `out` 에
    /// 쓰고 [`OpsDone::Anim`] 을 보낸다. 프레임은 `wz export-anim` 과 같은 `wz-app` 함수가 풀고
    /// (`_outlink` 픽셀은 `archive_path` 위 데이터 루트에서 찾는다), 인코딩은 `canvas.export_anim`
    /// 과 같은 [`wz_app::ops::encode_anim`] 이다.
    ///
    /// `at` 을 알면 `canvas.export_anim` 을 데몬에 맡긴다(#195).
    pub fn request_anim(&self, save: SaveSource, out: PathBuf, as_gif: bool) {
        let ops = self.clone();
        std::thread::spawn(move || {
            let SaveSource {
                at,
                archive,
                archive_path,
                image_root,
                target,
            } = save;
            let bytes = ops
                .saved_via_daemon(at.as_ref(), |ops, root, path| {
                    ops.export_anim_via_daemon(root, path, as_gif)
                })
                .unwrap_or_else(|| {
                    let frames = wz_app::ops::anim_frames_in(
                        &ops.engine,
                        archive,
                        &image_root,
                        &target,
                        archive_path.as_deref(),
                        &Self::context(),
                    )?;
                    wz_app::ops::encode_anim(&frames, as_gif, &target.name).map(|anim| anim.bytes)
                });
            let result = bytes
                .map_err(|err| err.message)
                .and_then(|bytes| std::fs::write(&out, bytes).map_err(|err| err.to_string()));
            ops.publish(OpsDone::Anim { out, result });
        });
    }

    /// 끝난 일 하나. 없으면 `None`.
    pub fn try_recv(&self) -> Option<OpsDone> {
        self.done_rx.try_recv().ok()
    }
}

/// `node.list` 의 한 줄을 트리 줄로. 프로세스 안 결과와 데몬 결과가 같은 규칙을 쓴다.
fn tree_child(
    name: String,
    kind: wz_app::NodeKind,
    value_type: Option<&str>,
    children: usize,
) -> TreeChild {
    TreeChild {
        kind: match kind {
            // Classic World(Unity) 루트에서는 폴더·이미지도 이 목록으로 온다(#172).
            wz_app::NodeKind::Directory => "dir".to_owned(),
            wz_app::NodeKind::Image => "img".to_owned(),
            wz_app::NodeKind::Property => tree_kind(value_type).to_owned(),
        },
        expandable: matches!(kind, wz_app::NodeKind::Directory | wz_app::NodeKind::Image)
            || children > 0,
        name,
    }
}

/// `node.list` 의 `value_type` 을 트리 패널 표기로.
fn tree_kind(value_type: Option<&str>) -> &'static str {
    match value_type {
        Some("Canvas") => "canvas",
        Some("Property") => "prop",
        Some("Short" | "Int" | "Long" | "Uint" | "Float" | "Double" | "Bool") => "val",
        Some("String") => "str",
        Some("Vector") => "vec",
        Some("UOL") => "uol",
        _ => "node",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_types_map_to_tree_kinds() {
        assert_eq!(tree_kind(Some("Canvas")), "canvas");
        assert_eq!(tree_kind(Some("Property")), "prop");
        assert_eq!(tree_kind(Some("Int")), "val");
        assert_eq!(tree_kind(Some("String")), "str");
        assert_eq!(tree_kind(Some("UOL")), "uol");
        assert_eq!(tree_kind(Some("Sound")), "node");
        assert_eq!(tree_kind(None), "node");
    }

    /// 예전 트리 패널이 직접 파싱하던 방식. 바꾼 뒤에도 같은 목록이 나오는지 비교한다.
    fn legacy_children(node: &wz_core::image::Node) -> Vec<(String, String)> {
        use wz_core::image::ImageValue;
        let kind = |n: &wz_core::image::Node| match &n.value {
            Some(ImageValue::Png(_)) => "canvas",
            Some(ImageValue::Property(_)) => "prop",
            Some(
                ImageValue::Int(_)
                | ImageValue::Short(_)
                | ImageValue::Long(_)
                | ImageValue::Uint(_)
                | ImageValue::Float(_)
                | ImageValue::Double(_)
                | ImageValue::Bool(_),
            ) => "val",
            Some(ImageValue::Str(_)) => "str",
            Some(ImageValue::Vector(_)) => "vec",
            Some(ImageValue::Uol(_)) => "uol",
            _ => "node",
        };
        let mut out = Vec::new();
        if let Some(ImageValue::Property(p)) = &node.value {
            out.extend(
                p.children
                    .iter()
                    .map(|c| (c.name.to_string(), kind(c).to_owned())),
            );
        }
        out.extend(
            node.children
                .iter()
                .map(|c| (c.name.to_string(), kind(c).to_owned())),
        );
        out
    }

    #[test]
    fn tree_children_and_png_match_the_previous_direct_parse() {
        use wz_core::dirtree::node_type as nt;
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Props.wz");
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        let archive = wz_core::WzArchive::open(&wz).unwrap();
        let tree = archive.read_tree().unwrap();
        let ops = AppOps::default();
        let mut images = 0;
        let mut pngs = 0;
        for entry in &tree.root.entries {
            if entry.node_type != nt::IMAGE {
                continue;
            }
            let name = entry.name.as_deref().unwrap();
            let node = archive.parse_image_at(entry.offset.unwrap()).unwrap();
            let path = format!("/{name}");
            let children: Vec<(String, String)> = ops
                .children(&wz, &path)
                .unwrap()
                .into_iter()
                .map(|c| (c.name, c.kind))
                .collect();
            assert_eq!(children, legacy_children(&node), "{path}");
            if let Some(png) = node.first_canvas() {
                let (w, h, rgba) =
                    wz_image::decode_png_ref_to_rgba(&png, archive.source()).unwrap();
                assert_eq!(
                    ops.export_png(&wz, &path).unwrap(),
                    wz_image::encode_png_rgba8(w, h, &rgba),
                    "{path}"
                );
                pngs += 1;
            }
            images += 1;
        }
        assert!(images > 0 && pngs > 0, "합성 코퍼스에 이미지·캔버스가 없다");
    }

    #[test]
    fn workers_send_results_back() {
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Props.wz");
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        let ops = AppOps::default();
        let ctx = egui::Context::default();
        let woken = Arc::new(AtomicBool::new(false));
        let flag = woken.clone();
        ctx.set_request_repaint_callback(move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        ops.set_waker(&ctx);
        let expected = ops.children(&wz, "/canvas.img").unwrap();
        ops.request_children(wz.clone(), "/canvas.img".into());
        let out = dir.path().join("canvas.png");
        ops.request_png(wz.clone(), "/canvas.img".into(), out.clone());
        let mut got_children = None;
        let mut got_png = None;
        while got_children.is_none() || got_png.is_none() {
            match ops
                .done_rx
                .recv_timeout(std::time::Duration::from_secs(30))
                .unwrap()
            {
                OpsDone::Children { root, path, result } => {
                    assert_eq!(
                        (root.as_path(), path.as_str()),
                        (wz.as_path(), "/canvas.img")
                    );
                    got_children = Some(result.unwrap());
                }
                OpsDone::Png {
                    out: written,
                    result,
                } => {
                    assert_eq!(written, out);
                    result.unwrap();
                    got_png = Some(());
                }
                OpsDone::Anim { .. } => panic!("애니메이션은 요청하지 않았다"),
            }
        }
        assert_eq!(got_children.unwrap(), expected);
        // 입력이 없어도 결과가 오면 다시 그리게 했다(보낸 직후 깨우므로 잠깐 기다린다).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !woken.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(
                std::time::Instant::now() < deadline,
                "워커가 UI 를 깨우지 않았다"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            std::fs::read(&out).unwrap(),
            ops.export_png(&wz, "/canvas.img").unwrap()
        );
    }

    /// 데몬을 띄울 수 없으면(여기서는 `wz` 가 없다) 상태 표시줄에 까닭을 두고 같은 연산을 프로세스
    /// 안에서 돌린다. 데몬이 떠 있는 컴퓨터에서 돌아도 결과는 같다(데몬이 같은 연산을 돌린다).
    #[test]
    fn without_a_daemon_the_same_ops_run_in_process() {
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("Props.wz");
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        let expected = AppOps::default().children(&wz, "/canvas.img").unwrap();
        let expected_png = AppOps::default().export_png(&wz, "/canvas.img").unwrap();

        let ops = AppOps::default();
        assert_eq!(ops.daemon_status(), DaemonStatus::Off);
        ops.start_daemon_with(dir.path().join("no-such-wz"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while ops.daemon_status() == DaemonStatus::Starting {
            assert!(
                std::time::Instant::now() < deadline,
                "데몬 연결이 끝나지 않았다"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if let DaemonStatus::Local(why) = ops.daemon_status() {
            assert!(!why.is_empty());
        }
        assert_eq!(ops.children(&wz, "/canvas.img").unwrap(), expected);
        assert_eq!(ops.export_png(&wz, "/canvas.img").unwrap(), expected_png);
    }

    /// 가짜 데몬: 받은 연산을 이 프로세스의 엔진으로 돌린다(산출물은 늘 파일로). `script` 가
    /// `Some` 을 돌려주면 그것으로 답한다(끊김·오류를 흉내 낸다).
    type Script = dyn Fn(usize, &str, &Value, &Path) -> Option<wz_client::Traced> + Send + Sync;

    fn fake_daemon(pid: u32, script: Arc<Script>) -> (AppOps, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&calls);
        let engine = Arc::new(Engine::default());
        let relay: RelayFn = Arc::new(move |op, input, dir| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if let Some(traced) = script(n, op, input, dir) {
                return traced;
            }
            daemon_answer(&engine, pid, op, input, dir)
        });
        let ops = AppOps {
            backend: Backend {
                relay,
                fetch_mcp: Arc::new(|| McpHttpView::Known(wz_client::McpHttp::Off)),
            },
            ..AppOps::default()
        };
        ops.set_daemon_status(DaemonStatus::Connected {
            pid,
            mcp_http: McpHttpView::Known(wz_client::McpHttp::Off),
        });
        (ops, calls)
    }

    /// 데몬 `pid` 가 `engine` 으로 연산을 돌려 답한 것처럼(산출물은 늘 파일로).
    fn daemon_answer(
        engine: &Engine,
        pid: u32,
        op: &str,
        input: &Value,
        dir: &Path,
    ) -> wz_client::Traced {
        let mut policy = ArtifactPolicy::new(dir.to_path_buf());
        policy.inline_limit = 0;
        let cx = OpContext::new(Arc::new(AtomicBool::new(false)), policy);
        wz_client::Traced {
            relayed: wz_client::Relayed::Done(wz_app::Registry::builtin().dispatch(
                engine,
                op,
                input.clone(),
                &cx,
            )),
            daemon_pid: Some(pid),
        }
    }

    fn props(dir: &Path) -> PathBuf {
        let wz = dir.join("Props.wz");
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        wz
    }

    fn wait_for(ops: &AppOps, want: impl Fn(&DaemonStatus) -> bool) -> DaemonStatus {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let status = ops.daemon_status();
            if want(&status) {
                return status;
            }
            assert!(std::time::Instant::now() < deadline, "{status:?}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// 붙어 있으면 트리와 PNG 가 실제로 데몬을 거치고, 내보내기 임시 폴더는 남지 않는다.
    #[test]
    fn connected_ops_go_through_the_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let wz = props(dir.path());
        let local = AppOps::default();
        let seen_dirs = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
        let record = Arc::clone(&seen_dirs);
        let (ops, calls) = fake_daemon(
            7,
            Arc::new(move |_, op, _, dir| {
                if op == "canvas.export_png" {
                    record.lock().unwrap().push(dir.to_path_buf());
                }
                None
            }),
        );
        assert_eq!(
            ops.children(&wz, "/canvas.img").unwrap(),
            local.children(&wz, "/canvas.img").unwrap()
        );
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(
            ops.export_png(&wz, "/canvas.img/canvas").unwrap(),
            local.export_png(&wz, "/canvas.img/canvas").unwrap()
        );
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        let dirs = seen_dirs.lock().unwrap().clone();
        assert_eq!(dirs.len(), 1);
        assert!(
            dirs[0].starts_with(AppOps::artifact_dir()) && dirs[0] != AppOps::artifact_dir(),
            "내보내기마다 전용 폴더: {dirs:?}"
        );
        assert!(!dirs[0].exists(), "끝나면 그 폴더를 지운다");
        assert!(matches!(
            ops.daemon_status(),
            DaemonStatus::Connected { pid: 7, .. }
        ));
    }

    /// 데몬을 쓰지 못하면 `Local(까닭)` 이고 프로세스 안에서 같은 트리·PNG 를 만든다.
    #[test]
    fn unreachable_daemon_falls_back_to_the_same_local_results() {
        let dir = tempfile::tempdir().unwrap();
        let wz = props(dir.path());
        let local = AppOps::default();
        let (ops, calls) = fake_daemon(
            7,
            Arc::new(|_, _, _, _| {
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Local(Some("끊김".into())),
                    daemon_pid: None,
                })
            }),
        );
        assert_eq!(
            ops.children(&wz, "/canvas.img").unwrap(),
            local.children(&wz, "/canvas.img").unwrap()
        );
        assert_eq!(ops.daemon_status(), DaemonStatus::Local("끊김".into()));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(
            ops.export_png(&wz, "/canvas.img/canvas").unwrap(),
            local.export_png(&wz, "/canvas.img/canvas").unwrap()
        );
    }

    /// 산출물 파일을 읽지 못하거나 데몬이 내부 오류를 내면 PNG 는 프로세스 안에서 만든다.
    /// 변환 자체의 오류(없는 경로)는 그대로 돌려준다.
    #[test]
    fn png_artifact_failures_fall_back_but_conversion_errors_do_not() {
        let dir = tempfile::tempdir().unwrap();
        let wz = props(dir.path());
        let expected = AppOps::default()
            .export_png(&wz, "/canvas.img/canvas")
            .unwrap();
        // 산출물 파일이 사라졌다(읽기 실패).
        let (ops, _) = fake_daemon(
            7,
            Arc::new(|_, _, _, dir| {
                let _ = std::fs::remove_dir_all(dir);
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Ok(json!({ "png": {
                        "mime": "image/png", "bytes_len": 10, "sha256": "0".repeat(64),
                        "location": { "kind": "file", "path": dir.join("gone.png") } } }))),
                    daemon_pid: Some(7),
                })
            }),
        );
        assert_eq!(ops.export_png(&wz, "/canvas.img/canvas").unwrap(), expected);
        // 데몬이 산출물 파일을 쓰지 못했다.
        let (ops, _) = fake_daemon(
            7,
            Arc::new(|_, _, _, _| {
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Err(AppError::artifact_io("쓰기 실패"))),
                    daemon_pid: Some(7),
                })
            }),
        );
        assert_eq!(ops.export_png(&wz, "/canvas.img/canvas").unwrap(), expected);
        // 산출물이 아닌 내부 오류(예: 데몬이 원본을 열지 못함)는 로컬에서 되는 입력이어도 그대로 온다.
        let (ops, _) = fake_daemon(
            7,
            Arc::new(|_, _, _, _| {
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Err(AppError::internal("원본 권한 없음"))),
                    daemon_pid: Some(7),
                })
            }),
        );
        let err = ops.export_png(&wz, "/canvas.img/canvas").unwrap_err();
        assert_eq!(err.message, "원본 권한 없음");
        // 산출물은 읽었는데 출력이 쓸 수 없는 것이면 같은 연산을 다시 돌리지 않는다.
        let reads = std::sync::atomic::AtomicUsize::new(0);
        let (ops, _) = fake_daemon(
            7,
            Arc::new(|_, op, input, dir| {
                Some(daemon_answer(&Engine::default(), 7, op, input, dir))
            }),
        );
        let input = json!({ "root": wz.to_string_lossy(), "path": "/canvas.img/canvas" });
        let err = ops
            .call_with("canvas.export_png", &input, |_| {
                reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Err::<(), _>(AppError::not_found("글꼴이 없다"))
            })
            .unwrap_err();
        assert_eq!(err.message, "글꼴이 없다");
        assert_eq!(reads.into_inner(), 1);
        // 변환 오류는 그대로.
        let (ops, calls) = fake_daemon(7, Arc::new(|_, _, _, _| None));
        let err = ops.export_png(&wz, "/canvas.img/없음").unwrap_err();
        assert_ne!(err.code, wz_app::ErrorCode::Internal, "{err:?}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// 데몬이 바뀌면 다음 요청에 쓴 연결의 pid 로 표시를 고친다(따로 묻지 않는다).
    #[test]
    fn status_follows_the_pid_that_answered() {
        let dir = tempfile::tempdir().unwrap();
        let wz = props(dir.path());
        let (ops, _) = fake_daemon(
            1,
            // 두 번째 요청부터는 pid 2 인 데몬이 답한다.
            Arc::new(|n, op, input, dir| {
                (n >= 1).then(|| daemon_answer(&Engine::default(), 2, op, input, dir))
            }),
        );
        ops.children(&wz, "/canvas.img").unwrap();
        assert!(matches!(
            ops.daemon_status(),
            DaemonStatus::Connected { pid: 1, .. }
        ));
        let second = ops.children(&wz, "/canvas.img").unwrap();
        assert!(!second.is_empty());
        let status = wait_for(&ops, |s| {
            matches!(
                s,
                DaemonStatus::Connected {
                    pid: 2,
                    mcp_http: McpHttpView::Known(_)
                }
            )
        });
        assert!(matches!(status, DaemonStatus::Connected { pid: 2, .. }));
    }

    /// 쪽 사이에 끊기면 받은 쪽을 버리고 프로세스 안에서 전체 목록을 읽는다.
    #[test]
    fn interrupted_paging_reads_the_whole_list_locally() {
        let dir = tempfile::tempdir().unwrap();
        let wz = props(dir.path());
        let local = AppOps::default().children(&wz, "/canvas.img").unwrap();
        let (ops, calls) = fake_daemon(
            7,
            Arc::new(|n, _, _, _| {
                Some(wz_client::Traced {
                    relayed: if n == 0 {
                        // 첫 쪽만 받고 다음 쪽이 남았다.
                        wz_client::Relayed::Done(Ok(json!({
                            "children": [{ "name": "첫쪽만", "kind": "property" }],
                            "truncated": true,
                            "next_cursor": "c1",
                        })))
                    } else {
                        wz_client::Relayed::Local(Some("끊김".into()))
                    },
                    daemon_pid: (n == 0).then_some(7),
                })
            }),
        );
        assert_eq!(ops.children(&wz, "/canvas.img").unwrap(), local);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn mcp_http_status_is_filled_in_the_background() {
        let ops = AppOps::default();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let begun = std::time::Instant::now();
        ops.connected(42, move || {
            let _ = wait.recv();
            McpHttpView::Unknown("stats 실패".into())
        });
        // stats 답을 기다리지 않고 돌아온다. 그동안은 "묻는 중".
        assert!(begun.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(
            ops.daemon_status(),
            DaemonStatus::Connected {
                pid: 42,
                mcp_http: McpHttpView::Checking
            }
        );
        go.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while ops.daemon_status()
            == (DaemonStatus::Connected {
                pid: 42,
                mcp_http: McpHttpView::Checking,
            })
        {
            assert!(std::time::Instant::now() < deadline, "답이 채워지지 않았다");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            ops.daemon_status(),
            DaemonStatus::Connected {
                pid: 42,
                mcp_http: McpHttpView::Unknown("stats 실패".into())
            }
        );

        // 답이 오기 전에 상태가 바뀌었으면(끊김) 답을 버린다.
        let (go, wait) = std::sync::mpsc::channel::<()>();
        ops.connected(43, move || {
            let _ = wait.recv();
            McpHttpView::Known(wz_client::McpHttp::Off)
        });
        ops.set_daemon_status(DaemonStatus::Local("끊김".into()));
        go.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(ops.daemon_status(), DaemonStatus::Local("끊김".into()));
    }

    #[test]
    fn daemon_status_labels() {
        assert_eq!(DaemonStatus::Off.label(), "데몬 꺼짐");
        let off = DaemonStatus::Connected {
            pid: 7,
            mcp_http: McpHttpView::Known(wz_client::McpHttp::Off),
        };
        assert_eq!(off.label(), "데몬 연결됨 (pid 7)");
        assert!(off.detail().unwrap().contains("[mcp_http]"));
        let on = DaemonStatus::Connected {
            pid: 7,
            mcp_http: McpHttpView::Known(wz_client::McpHttp::Listening {
                url: "http://127.0.0.1:52187/mcp".into(),
                token_file: Some("/cfg/mcp-token".into()),
            }),
        };
        assert_eq!(on.label(), "데몬 연결됨 (pid 7) · MCP HTTP");
        let detail = on.detail().unwrap();
        assert!(detail.contains("http://127.0.0.1:52187/mcp"), "{detail}");
        assert!(
            detail.contains("tailscale serve --bg http://127.0.0.1:52187"),
            "{detail}"
        );
        assert_eq!(
            on.mcp_http_copy(),
            Some((
                "http://127.0.0.1:52187/mcp".to_owned(),
                "tailscale serve --bg http://127.0.0.1:52187".to_owned()
            ))
        );
        assert_eq!(off.mcp_http_copy(), None);
        // 묻지 못한 것은 꺼짐과 다르게 보인다.
        let unknown = DaemonStatus::Connected {
            pid: 7,
            mcp_http: McpHttpView::Unknown("시간 초과".into()),
        };
        let unknown_detail = unknown.detail().unwrap();
        assert!(
            unknown_detail.contains("확인할 수 없음"),
            "{unknown_detail}"
        );
        assert!(!unknown_detail.contains("[mcp_http]"), "{unknown_detail}");
        assert_ne!(unknown_detail, off.detail().unwrap());
        let local = DaemonStatus::Local("까닭".into());
        assert_eq!(local.detail().as_deref(), Some("까닭"));
        assert_eq!(DaemonStatus::Starting.detail(), None);
    }

    /// 파일 이름이 UTF-8 이 아니어도 열린다(경로를 JSON 문자열로 바꾸지 않는다).
    #[cfg(unix)]
    #[test]
    fn non_utf8_archive_paths_still_list() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let wz = dir
            .path()
            .join(std::ffi::OsStr::from_bytes(b"Props-\xff.wz"));
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        assert!(!AppOps::default()
            .children(&wz, "/canvas.img")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn missing_root_is_an_error_not_a_panic() {
        let ops = AppOps::default();
        let err = ops
            .children(Path::new("/definitely/not/here.wz"), "/a.img")
            .unwrap_err();
        assert_eq!(err.code, wz_app::ErrorCode::NotFound);
    }

    /// 인스펙터 저장(#52): 1x1 + `_outlink` 캔버스도 `_Canvas` 팩의 픽셀로 저장한다.
    #[test]
    fn inspector_saves_follow_outlink() {
        let dir = tempfile::tempdir().unwrap();
        let mob = dir.path().join("Data").join("Mob");
        std::fs::create_dir_all(mob.join("_Canvas")).unwrap();
        let (main, canvas) = corpus_builder::outlink_mob_pkg1();
        let pack = mob.join("Mob_000.wz");
        std::fs::write(&pack, main).unwrap();
        std::fs::write(mob.join("_Canvas").join("_Canvas_000.wz"), canvas).unwrap();
        let archive = Arc::new(wz_core::WzArchive::open(&pack).unwrap());
        let image = archive
            .parse_image_at(archive.find_entry_offset("0100100.img").unwrap())
            .unwrap();
        let move_node = image
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == "move")
            .unwrap()
            .clone();

        let ops = AppOps::default();
        let png_out = dir.path().join("canvas.png");
        let save = SaveSource {
            at: None,
            archive: Arc::clone(&archive),
            archive_path: Some(pack.clone()),
            image_root: image,
            target: move_node,
        };
        ops.request_canvas_png(save.clone(), png_out.clone());
        let gif_out = dir.path().join("move.gif");
        ops.request_anim(save, gif_out.clone(), true);
        let (mut png_done, mut gif_done) = (false, false);
        while !(png_done && gif_done) {
            match ops
                .done_rx
                .recv_timeout(std::time::Duration::from_secs(30))
                .unwrap()
            {
                OpsDone::Png { out, result } => {
                    assert_eq!(out, png_out);
                    result.unwrap();
                    png_done = true;
                }
                OpsDone::Anim { out, result } => {
                    assert_eq!(out, gif_out);
                    result.unwrap();
                    gif_done = true;
                }
                OpsDone::Children { .. } => panic!("자식 목록은 요청하지 않았다"),
            }
        }
        // `move/0` 은 `_Canvas` 의 3x2 캔버스다. 같은 함수로 데이터 루트에서 만든 PNG 와 같다.
        let expected = wz_app::ops::export_png(
            &Engine::default(),
            &dir.path().join("Data"),
            "Mob/0100100.img/move/0",
            &AppOps::context(),
        )
        .unwrap();
        assert_eq!((expected.width, expected.height), (3, 2));
        assert_eq!(std::fs::read(&png_out).unwrap(), expected.bytes);
        // GIF 는 origin 을 맞춘 3x3 캔버스다(논리 화면 크기는 헤더 6~9 바이트).
        let gif = std::fs::read(&gif_out).unwrap();
        assert_eq!(&gif[..3], b"GIF");
        assert_eq!(
            (
                u16::from_le_bytes([gif[6], gif[7]]),
                u16::from_le_bytes([gif[8], gif[9]])
            ),
            (3, 3)
        );
    }

    /// 인스펙터 저장(#195): 노드가 든 파일과 경로를 알면 `canvas.export_png`·`canvas.export_anim` 을
    /// 데몬에 맡기고, 데몬을 쓰지 못하면 들고 있는 파싱된 노드로 같은 바이트를 만든다.
    #[test]
    fn inspector_saves_go_through_the_daemon_when_the_path_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let mob = dir.path().join("Data").join("Mob");
        std::fs::create_dir_all(mob.join("_Canvas")).unwrap();
        let (main, canvas) = corpus_builder::outlink_mob_pkg1();
        let pack = mob.join("Mob_000.wz");
        std::fs::write(&pack, main).unwrap();
        std::fs::write(mob.join("_Canvas").join("_Canvas_000.wz"), canvas).unwrap();
        let archive = Arc::new(wz_core::WzArchive::open(&pack).unwrap());
        let image = archive
            .parse_image_at(archive.find_entry_offset("0100100.img").unwrap())
            .unwrap();
        let move_node = image
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == "move")
            .unwrap()
            .clone();
        let at = Some((pack.clone(), "/0100100.img/move".to_owned()));

        // 세 저장을 하고 바이트를 돌려준다. 케이스마다 새 파일에 쓴다(앞 케이스 파일을 읽지 않게).
        let save_all = |ops: &AppOps, case: &str| {
            let (png, gif, apng) = (
                dir.path().join(format!("{case}.png")),
                dir.path().join(format!("{case}.gif")),
                dir.path().join(format!("{case}.apng.png")),
            );
            for out in [&png, &gif, &apng] {
                assert!(!out.exists(), "{}", out.display());
            }
            let wait = |ops: &AppOps| match ops
                .done_rx
                .recv_timeout(std::time::Duration::from_secs(30))
                .unwrap()
            {
                OpsDone::Png { result, .. } | OpsDone::Anim { result, .. } => result.unwrap(),
                OpsDone::Children { .. } => panic!("자식 목록은 요청하지 않았다"),
            };
            let save = SaveSource {
                at: at.clone(),
                archive: Arc::clone(&archive),
                archive_path: Some(pack.clone()),
                image_root: image.clone(),
                target: move_node.clone(),
            };
            ops.request_canvas_png(save.clone(), png.clone());
            wait(ops);
            for (out, gif) in [(&gif, true), (&apng, false)] {
                ops.request_anim(save.clone(), out.clone(), gif);
                wait(ops);
            }
            [png, gif, apng].map(|p| std::fs::read(p).unwrap())
        };

        let local = save_all(&AppOps::default(), "local");
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let record = Arc::clone(&seen);
        let (ops, _) = fake_daemon(
            7,
            Arc::new(move |_, op, input, _| {
                record
                    .lock()
                    .unwrap()
                    .push(format!("{op} {}", input["format"].as_str().unwrap_or("-")));
                None
            }),
        );
        assert_eq!(save_all(&ops, "daemon"), local);
        assert_eq!(
            *seen.lock().unwrap(),
            [
                "canvas.export_png -",
                "canvas.export_anim gif",
                "canvas.export_anim apng"
            ]
        );
        assert_eq!(&local[1][..3], b"GIF");

        // 저장한 바이트가 정말 데몬 응답인지: 데몬이 로컬과 다른 유효한 파일을 돌려주면 그것이 저장된다.
        let other_png = wz_image::encode_png_rgba8(1, 1, &[9, 8, 7, 255]);
        let frame = wz_image::AnimFrame {
            width: 1,
            height: 1,
            rgba: &[9, 8, 7, 255],
            delay_ms: 100,
        };
        let other_gif = wz_image::encode_gif_rgba8(1, 1, &[frame], 0).unwrap();
        let other_apng = wz_image::encode_apng_rgba8(1, 1, &[frame], 0).unwrap();
        let answers = [
            ("png", "image/png", other_png.clone()),
            ("animation", "image/gif", other_gif.clone()),
            ("animation", "image/apng", other_apng.clone()),
        ];
        let (ops, _) = fake_daemon(
            7,
            Arc::new(move |n, _, _, dir| {
                let (field, mime, bytes) = &answers[n];
                let artifact = ArtifactPolicy::new(dir.to_path_buf())
                    .store(bytes, mime, "bin")
                    .unwrap();
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Ok(json!({ *field: artifact }))),
                    daemon_pid: Some(7),
                })
            }),
        );
        let saved = save_all(&ops, "other");
        assert_ne!(saved, local);
        assert_eq!(saved, [other_png, other_gif, other_apng]);

        // 데몬이 끊겼으면 파싱된 노드로 같은 바이트.
        let (ops, calls) = fake_daemon(
            7,
            Arc::new(|_, _, _, _| {
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Local(Some("끊김".into())),
                    daemon_pid: None,
                })
            }),
        );
        assert_eq!(save_all(&ops, "offline"), local);
        // 저장마다 다시 붙어 보고(데몬이 돌아오면 바로 쓴다) 프로세스 안에서 만들었다.
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);
        assert_eq!(ops.daemon_status(), DaemonStatus::Local("끊김".into()));
    }

    /// Unity 패널(#195): 붙어 있으면 열기·목록·미리보기·PNG·Ogg 가 `unity.*` 연산으로 데몬을 거치고
    /// 결과는 프로세스 안과 같다. 데몬이 끊기면 같은 결과를 프로세스 안에서 만든다.
    #[test]
    fn unity_panel_ops_go_through_the_daemon() {
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let root = dir.path();
        let local = AppOps::default();
        let run_all = |ops: &AppOps| {
            let info = ops.unity_open(root).unwrap();
            let bundle = root;
            let list = ops
                .unity_list(bundle, "Character/00002000.img/stand")
                .unwrap();
            let picture = ops.unity_picture(bundle, "Character/00002000.img/stand/0", None);
            let none = ops.unity_picture(bundle, "Character/00002000.img/info", None);
            let png = ops
                .unity_png(bundle, "Character/00002000.img/stand/0", None)
                .unwrap();
            let ogg = ops.unity_ogg(bundle, "Sound/Bgm00.img/Field/Wind").unwrap();
            (bundle, info, list, picture, none, png, ogg)
        };
        let expected = run_all(&local);
        assert!(
            matches!(expected.3.picture, Ok(Some(_))) && matches!(expected.4.picture, Ok(None))
        );
        assert_eq!(&expected.6[..4], b"OggS");

        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let record = Arc::clone(&seen);
        let (ops, _) = fake_daemon(
            7,
            Arc::new(move |_, op, _, _| {
                record.lock().unwrap().push(op.to_owned());
                None
            }),
        );
        assert_eq!(run_all(&ops), expected);
        assert_eq!(
            *seen.lock().unwrap(),
            [
                "unity.info",
                "unity.list",
                "unity.image",
                "unity.image",
                "unity.image",
                "unity.sound"
            ]
        );

        let (ops, _) = fake_daemon(
            7,
            Arc::new(|_, _, _, _| {
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Local(Some("끊김".into())),
                    daemon_pid: None,
                })
            }),
        );
        assert_eq!(run_all(&ops), expected);
    }

    /// 다른 항목에서 고른 지역판이 이 마디에 없으면 원본 우선순위로 다시 읽는다(데몬·프로세스 안 같다).
    #[test]
    fn a_region_the_item_lacks_falls_back_to_the_default() {
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let path = "Character/00002000.img/stand/0";
        let local = AppOps::default();
        let expected = local.unity_picture(dir.path(), path, None);
        assert_eq!(local.unity_picture(dir.path(), path, Some("ZZ")), expected);
        let (ops, _) = fake_daemon(7, Arc::new(|_, _, _, _| None));
        assert_eq!(ops.unity_picture(dir.path(), path, Some("ZZ")), expected);
    }

    /// 자동으로 고른 지역판에만 프레임이 없으면 그림은 없어도 지역판은 받는다(데몬의 `not_found`
    /// `details.regions`). 그래야 패널이 지역판 고르기를 보인다.
    #[test]
    fn a_missing_picture_still_brings_its_regions() {
        let dir = tempfile::tempdir().unwrap();
        let (ops, _) = fake_daemon(
            7,
            Arc::new(|_, _, _, _| {
                let mut err = AppError::not_found("그림이 없다");
                err.details = Some(json!({ "regions": ["GL", "KR"] }));
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Err(err)),
                    daemon_pid: Some(7),
                })
            }),
        );
        let preview = ops.unity_picture(dir.path(), "Map/x.img/0", None);
        assert_eq!(
            preview,
            UnityPreview {
                picture: Ok(None),
                regions: vec!["GL".into(), "KR".into()],
            }
        );
    }

    /// 있는 지역판에 프레임만 없으면 다른 지역판으로 다시 읽지 않는다(그 지역판 이름으로 다른 그림을
    /// 보이지 않게). 없는 지역판일 때만 원본 우선순위로 다시 읽는다.
    #[test]
    fn only_an_unknown_region_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let asked = Arc::new(Mutex::new(Vec::<Value>::new()));
        let record = Arc::clone(&asked);
        let (ops, _) = fake_daemon(
            7,
            Arc::new(move |_, _, input, _| {
                record.lock().unwrap().push(input["region"].clone());
                let mut err = AppError::not_found("그 지역판에 프레임이 없다");
                err.details = Some(json!({ "regions": ["GL", "KR"] }));
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Err(err)),
                    daemon_pid: Some(7),
                })
            }),
        );
        let preview = ops.unity_picture(dir.path(), "Map/x.img/0", Some("GL"));
        assert!(matches!(preview.picture, Ok(None)));
        assert_eq!(*asked.lock().unwrap(), [json!("GL")]);
        asked.lock().unwrap().clear();
        ops.unity_picture(dir.path(), "Map/x.img/0", Some("JP"));
        assert_eq!(*asked.lock().unwrap(), [json!("JP"), Value::Null]);
    }

    /// UTF-8 이 아닌 폴더 이름도 프로세스 안에서 연 번들 폴더 경로를 그대로 돌려준다(Unix).
    #[cfg(unix)]
    #[test]
    fn non_utf8_unity_folders_still_open_and_list() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(std::ffi::OsStr::from_bytes(b"cw-\xff"));
        std::fs::create_dir(&root).unwrap();
        wz_unity::sample::write_classic_dir(&root).unwrap();
        let (ops, calls) = fake_daemon(7, Arc::new(|_, _, _, _| None));
        ops.unity_open(&root).unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(!ops.unity_list(&root, "").unwrap().is_empty());
    }

    /// 있는 지역판의 시트를 읽지 못하면(데몬의 `invalid_input`) 다른 지역판으로 바꾸지 않고 그 오류를
    /// 보이되, 지역판 목록은 받아 다른 지역판을 고를 수 있다(#197 리뷰).
    #[test]
    fn a_broken_regional_sheet_keeps_its_error_and_the_choices() {
        let dir = tempfile::tempdir().unwrap();
        let asked = Arc::new(Mutex::new(Vec::<Value>::new()));
        let record = Arc::clone(&asked);
        let (ops, _) = fake_daemon(
            7,
            Arc::new(move |_, _, input, _| {
                record.lock().unwrap().push(input["region"].clone());
                let mut err = AppError::invalid_input("시트를 풀지 못했다");
                err.details = Some(json!({ "regions": ["GL", "KR"] }));
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Err(err)),
                    daemon_pid: Some(7),
                })
            }),
        );
        for region in [Some("GL"), None] {
            asked.lock().unwrap().clear();
            let preview = ops.unity_picture(dir.path(), "Map/x.img/0", region);
            let err = preview.picture.unwrap_err();
            assert_eq!(err.message, "시트를 풀지 못했다");
            assert_eq!(preview.regions, ["GL", "KR"]);
            assert_eq!(
                *asked.lock().unwrap(),
                [region.map_or(Value::Null, Value::from)],
                "다시 묻지 않는다"
            );
        }
        // 지역판 목록이 없는 오류(모르는 지역판인지 알 수 없다)도 다시 묻지 않는다.
        let (ops, calls) = fake_daemon(
            7,
            Arc::new(|_, _, _, _| {
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Err(AppError::invalid_input("깨짐"))),
                    daemon_pid: Some(7),
                })
            }),
        );
        let preview = ops.unity_picture(dir.path(), "Map/x.img/0", Some("GL"));
        assert!(preview.picture.is_err());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// UTF-8 폴더를 골랐는데 그 아래 번들 폴더 이름이 UTF-8 이 아니어도(Unix) 데몬·프로세스 안 모두
    /// 열고 목록을 읽는다. 뒤 연산은 데몬이 알려 준 표시용 `bundle_dir` 이 아니라 고른 폴더를 쓴다.
    #[cfg(unix)]
    #[test]
    fn a_non_utf8_bundle_folder_under_a_utf8_root_still_lists() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("client");
        let bundles = root.join(std::ffi::OsStr::from_bytes(b"bundles-\xff"));
        std::fs::create_dir_all(&bundles).unwrap();
        wz_unity::sample::write_classic_dir(&bundles).unwrap();
        let local = AppOps::default();
        let expected = local.unity_list(&root, "").unwrap();
        assert!(!expected.is_empty());
        let (ops, calls) = fake_daemon(7, Arc::new(|_, _, _, _| None));
        ops.unity_open(&root).unwrap();
        assert_eq!(ops.unity_list(&root, "").unwrap(), expected);
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "데몬을 거쳤다"
        );
    }

    /// MCP HTTP 가 "시작 중"이면 같은 데몬이어도 다시 물어, 준비·실패로 바뀐 것을 보인다(#198).
    #[test]
    fn a_starting_mcp_http_is_asked_again_until_it_settles() {
        for last in [
            wz_client::McpHttp::Listening {
                url: "http://127.0.0.1:1/mcp".into(),
                token_file: Some("t".into()),
            },
            wz_client::McpHttp::Failed("포트 사용 중".into()),
        ] {
            let ops = AppOps::default();
            let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let count = Arc::clone(&asked);
            let settled = last.clone();
            ops.connected(9, move || {
                let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                McpHttpView::Known(if n < 2 {
                    wz_client::McpHttp::Starting
                } else {
                    settled.clone()
                })
            });
            let want = DaemonStatus::Connected {
                pid: 9,
                mcp_http: McpHttpView::Known(last),
            };
            wait_for(&ops, |s| *s == want);
            std::thread::sleep(MCP_STARTING_RETRY * 2);
            assert_eq!(
                asked.load(std::sync::atomic::Ordering::SeqCst),
                3,
                "정해진 뒤에는 더 묻지 않는다"
            );
        }
    }

    /// 먼저 보낸 요청이 늦게 끝나도 더 늦게 보낸 요청이 본 데몬을 되돌리지 않는다(#198).
    #[test]
    fn a_late_answer_does_not_roll_the_status_back() {
        let dir = tempfile::tempdir().unwrap();
        let wz = props(dir.path());
        let (release, hold) = std::sync::mpsc::channel::<()>();
        let hold = Mutex::new(hold);
        let (ops, calls) = fake_daemon(
            1,
            Arc::new(move |n, op, input, dir| {
                if n == 0 {
                    // 첫 요청(데몬 A)은 둘째 요청(데몬 B)이 끝난 뒤에야 답한다.
                    let _ = hold.lock().unwrap().recv();
                    return Some(daemon_answer(&Engine::default(), 1, op, input, dir));
                }
                Some(daemon_answer(&Engine::default(), 2, op, input, dir))
            }),
        );
        ops.set_daemon_status(DaemonStatus::Local("끊김".into()));
        let slow = {
            let ops = ops.clone();
            let wz = wz.clone();
            std::thread::spawn(move || ops.children(&wz, "/canvas.img").unwrap())
        };
        // 첫 요청이 순번을 받고 데몬에 들어간 뒤 둘째 요청을 보낸다.
        while calls.load(std::sync::atomic::Ordering::SeqCst) < 1 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        ops.children(&wz, "/canvas.img").unwrap();
        assert!(matches!(
            ops.daemon_status(),
            DaemonStatus::Connected { pid: 2, .. }
        ));
        release.send(()).unwrap();
        slow.join().unwrap();
        assert!(
            matches!(ops.daemon_status(), DaemonStatus::Connected { pid: 2, .. }),
            "{:?}",
            ops.daemon_status()
        );
    }

    /// 쪽 사이에 데몬이 바뀌면(둘 다 성공해도) 두 목록을 잇지 않고 프로세스 안에서 전체를 읽는다(#198).
    #[test]
    fn pages_from_different_daemons_are_not_joined() {
        let dir = tempfile::tempdir().unwrap();
        let wz = props(dir.path());
        let local = AppOps::default().children(&wz, "/canvas.img").unwrap();
        let (ops, calls) = fake_daemon(
            1,
            Arc::new(|n, _, _, _| {
                // 첫 쪽은 데몬 1, 다음 쪽은 데몬 2 가 답한다(둘 다 성공).
                let page = if n == 0 {
                    json!({
                        "children": [{ "name": "첫쪽", "kind": "property" }],
                        "truncated": true,
                        "next_cursor": "c1",
                    })
                } else {
                    json!({
                        "children": [{ "name": "둘째쪽", "kind": "property" }],
                        "truncated": false,
                    })
                };
                Some(wz_client::Traced {
                    relayed: wz_client::Relayed::Done(Ok(page)),
                    daemon_pid: Some(1 + n as u32),
                })
            }),
        );
        assert_eq!(ops.children(&wz, "/canvas.img").unwrap(), local);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }
}
