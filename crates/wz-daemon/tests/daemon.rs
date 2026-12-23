//! 데몬을 실제 소켓으로 띄워 하트비트·취소·reload·단일 인스턴스·유휴 종료를 본다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wz_app::{
    AppError, Cost, Effect, Engine, Needs, OpContext, OpEntry, OpMeta, Operation, Progress,
    Registry, Surfaces,
};
use wz_daemon::{DaemonConfig, DaemonError};
use wz_ipc::{
    error_code, method, CallOptions, CallParams, Client, ClientError, Endpoint, HelloParams,
    PROTOCOL_VERSION,
};

#[derive(Deserialize, schemars::JsonSchema)]
struct SleepInput {
    ms: u64,
}

#[derive(Serialize, schemars::JsonSchema)]
struct SleepOutput {
    slept_ms: u64,
}

/// `ms` 동안 10ms 씩 자며 취소를 본다. 진행률을 한 번 알린다.
struct Sleep;
impl Operation for Sleep {
    const NAME: &'static str = "test.sleep";
    type Input = SleepInput;
    type Output = SleepOutput;
    fn meta() -> OpMeta {
        OpMeta {
            summary: "test",
            effect: Effect::ReadOnly,
            cost: Cost::Instant,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }
    fn run(_: &Engine, input: SleepInput, cx: &OpContext) -> Result<SleepOutput, AppError> {
        cx.report(&Progress {
            done: 0,
            total: Some(input.ms),
            message: "시작".into(),
        });
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(input.ms) {
            cx.check_cancelled()?;
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(SleepOutput { slept_ms: input.ms })
    }
}

/// 비용 등급 Heavy(동시에 하나)인 잠자기.
struct HeavySleep;
impl Operation for HeavySleep {
    const NAME: &'static str = "test.heavy_sleep";
    type Input = SleepInput;
    type Output = SleepOutput;
    fn meta() -> OpMeta {
        OpMeta {
            cost: Cost::Heavy,
            ..Sleep::meta()
        }
    }
    fn run(engine: &Engine, input: SleepInput, cx: &OpContext) -> Result<SleepOutput, AppError> {
        Sleep::run(engine, input, cx)
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
struct BigInput {
    bytes: usize,
}

#[derive(Serialize, schemars::JsonSchema)]
struct BigOutput {
    text: String,
}

/// IPC 상한보다 큰 결과.
struct Big;
impl Operation for Big {
    const NAME: &'static str = "test.big";
    type Input = BigInput;
    type Output = BigOutput;
    fn meta() -> OpMeta {
        Sleep::meta()
    }
    fn run(_: &Engine, input: BigInput, _: &OpContext) -> Result<BigOutput, AppError> {
        Ok(BigOutput {
            text: "x".repeat(input.bytes),
        })
    }
}

static OPS: &[OpEntry] = &[
    OpEntry::of::<Sleep>(),
    OpEntry::of::<HeavySleep>(),
    OpEntry::of::<Big>(),
];

fn registry() -> Registry {
    Registry::new(OPS)
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn endpoint() -> Endpoint {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let name = format!("wz-daemon-test-{}-{n}", std::process::id());
    if cfg!(windows) {
        Endpoint::at(name)
    } else {
        Endpoint::at(std::path::Path::new("/tmp").join(name).join("d.sock"))
    }
}

fn config(endpoint: &Endpoint) -> DaemonConfig {
    let mut config = DaemonConfig::new(
        endpoint.clone(),
        std::env::temp_dir().join("wz-daemon-test-artifacts"),
    );
    config.registry = registry();
    config
}

fn start(config: DaemonConfig) -> JoinHandle<Result<(), DaemonError>> {
    let endpoint = config.endpoint.clone();
    let handle = std::thread::spawn(move || wz_daemon::run(config));
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if connect(&endpoint).is_ok() {
            return handle;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("데몬이 뜨지 않았다");
}

fn connect(endpoint: &Endpoint) -> Result<Client, ClientError> {
    let mut client = Client::connect(endpoint, Duration::from_secs(1))?;
    client.hello(&hello(), Duration::from_secs(2))?;
    Ok(client)
}

fn hello() -> HelloParams {
    HelloParams {
        protocol: PROTOCOL_VERSION,
        registry_hash: registry().fingerprint().unwrap(),
        client_version: "test".into(),
    }
}

fn sleep_call(ms: u64) -> CallParams {
    CallParams {
        op: "test.sleep".into(),
        input: json!({ "ms": ms }),
        artifact_dir: None,
    }
}

fn shutdown(endpoint: &Endpoint, handle: JoinHandle<Result<(), DaemonError>>) {
    let mut client = connect(endpoint).unwrap();
    client
        .request(method::SHUTDOWN, Value::Null, Duration::from_secs(5))
        .unwrap();
    drop(client);
    handle.join().unwrap().unwrap();
}

#[test]
fn requires_hello_and_matching_registry() {
    let ep = endpoint();
    let daemon = start(config(&ep));
    let mut raw = Client::connect(&ep, Duration::from_secs(1)).unwrap();
    match raw.request(method::STATS, Value::Null, Duration::from_secs(2)) {
        Err(ClientError::Rpc(err)) => assert_eq!(err.code, error_code::NOT_INITIALIZED),
        other => panic!("{other:?}"),
    }
    let mut other = hello();
    other.registry_hash = Registry::builtin().fingerprint().unwrap();
    match raw.hello(&other, Duration::from_secs(2)) {
        Err(ClientError::Rpc(err)) => assert_eq!(err.code, error_code::VERSION_MISMATCH),
        other => panic!("{other:?}"),
    }
    drop(raw);
    shutdown(&ep, daemon);
}

#[test]
fn heartbeats_keep_long_calls_alive() {
    let ep = endpoint();
    let mut cfg = config(&ep);
    cfg.heartbeat = Duration::from_millis(100);
    let daemon = start(cfg);
    let mut client = connect(&ep).unwrap();
    let mut beats = 0;
    let out = client
        .call(
            &sleep_call(900),
            CallOptions {
                idle_timeout: Duration::from_millis(400),
            },
            |_| beats += 1,
        )
        .unwrap();
    assert_eq!(out, json!({ "slept_ms": 900 }));
    assert!(beats >= 4, "하트비트·진행률 {beats}회");
    drop(client);
    shutdown(&ep, daemon);
}

#[test]
fn client_timeout_cancels_the_operation() {
    let ep = endpoint();
    let daemon = start(config(&ep)); // 하트비트 5초: 클라이언트가 먼저 포기한다
    let mut client = connect(&ep).unwrap();
    let result = client.call(
        &sleep_call(30_000),
        CallOptions {
            idle_timeout: Duration::from_millis(300),
        },
        |_| {},
    );
    assert!(
        matches!(result, Err(ClientError::Unresponsive { .. })),
        "{result:?}"
    );
    let mut watcher = connect(&ep).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let stats = watcher
            .request(method::STATS, Value::Null, Duration::from_secs(2))
            .unwrap();
        if stats["calls_in_flight"] == 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "취소된 호출이 끝나지 않았다: {stats}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    drop((client, watcher));
    shutdown(&ep, daemon);
}

#[test]
fn reload_waits_for_calls_in_flight() {
    let ep = endpoint();
    let daemon = start(config(&ep));
    let ep_a = ep.clone();
    let slow = std::thread::spawn(move || {
        let mut a = connect(&ep_a).unwrap();
        a.call(&sleep_call(800), CallOptions::default(), |_| {})
            .unwrap()
    });
    std::thread::sleep(Duration::from_millis(150));
    let mut b = connect(&ep).unwrap();
    let started = Instant::now();
    let out = b
        .request(method::RELOAD, Value::Null, Duration::from_secs(5))
        .unwrap();
    let waited = started.elapsed();
    assert_eq!(out["closed_archives"], 0);
    assert!(
        waited >= Duration::from_millis(400),
        "reload 가 기다리지 않았다: {waited:?}"
    );
    assert_eq!(slow.join().unwrap(), json!({ "slept_ms": 800 }));
    drop(b);
    shutdown(&ep, daemon);
}

#[test]
fn only_one_daemon_per_endpoint() {
    let ep = endpoint();
    let daemon = start(config(&ep));
    match wz_daemon::run(config(&ep)) {
        Err(DaemonError::AlreadyRunning(_)) => {}
        other => panic!("{other:?}"),
    }
    shutdown(&ep, daemon);
}

#[test]
fn idle_exit_stops_an_unused_daemon() {
    let ep = endpoint();
    let mut cfg = config(&ep);
    cfg.idle_exit = Some(Duration::from_millis(300));
    let daemon = start(cfg);
    let started = Instant::now();
    daemon.join().unwrap().unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(connect(&ep).is_err());
}

/// Heavy 자리를 기다리는 호출에도 하트비트가 가서 클라이언트가 포기하지 않는다.
#[test]
fn heartbeats_continue_while_waiting_for_a_permit() {
    let ep = endpoint();
    let mut cfg = config(&ep);
    cfg.heartbeat = Duration::from_millis(100);
    let daemon = start(cfg);
    let call = |ep: Endpoint| {
        std::thread::spawn(move || {
            let mut client = connect(&ep).unwrap();
            client.call(
                &CallParams {
                    op: "test.heavy_sleep".into(),
                    input: json!({ "ms": 700 }),
                    artifact_dir: None,
                },
                CallOptions {
                    idle_timeout: Duration::from_millis(400),
                },
                |_| {},
            )
        })
    };
    let first = call(ep.clone());
    std::thread::sleep(Duration::from_millis(50));
    let second = call(ep.clone());
    assert!(first.join().unwrap().is_ok());
    let waited = second.join().unwrap();
    assert!(waited.is_ok(), "기다린 호출이 포기됐다: {waited:?}");
    shutdown(&ep, daemon);
}

/// 다른 빌드(연산 목록이 다른) 클라이언트도 데몬을 멈출 수 있지만 연산은 못 부른다.
#[test]
fn mismatched_client_can_stop_but_not_call() {
    let ep = endpoint();
    let daemon = start(config(&ep));
    let mut other = Client::connect(&ep, Duration::from_secs(1)).unwrap();
    let mut params = hello();
    params.registry_hash = "0".repeat(64);
    assert!(matches!(
        other.hello(&params, Duration::from_secs(2)),
        Err(ClientError::Rpc(err)) if err.code == error_code::VERSION_MISMATCH
    ));
    match other.call(&sleep_call(10), CallOptions::default(), |_| {}) {
        Err(ClientError::Rpc(err)) => assert_eq!(err.code, error_code::VERSION_MISMATCH),
        result => panic!("{result:?}"),
    }
    other
        .request(method::STATS, Value::Null, Duration::from_secs(2))
        .unwrap();
    other
        .request(method::SHUTDOWN, Value::Null, Duration::from_secs(2))
        .unwrap();
    drop(other);
    daemon.join().unwrap().unwrap();
}

/// IPC 한 줄 상한을 넘는 결과는 파일로 넘긴다.
#[test]
fn oversized_results_come_back_through_a_file() {
    let ep = endpoint();
    let daemon = start(config(&ep));
    let dir = std::env::temp_dir().join(format!("wz-daemon-big-{}", std::process::id()));
    let mut client = connect(&ep).unwrap();
    let bytes = wz_ipc::MAX_FRAME + 10;
    let result = client.call(
        &CallParams {
            op: "test.big".into(),
            input: json!({ "bytes": bytes }),
            artifact_dir: Some(dir.display().to_string()),
        },
        CallOptions::default(),
        |_| {},
    );
    let Err(ClientError::Rpc(err)) = result else {
        panic!("{result:?}");
    };
    assert_eq!(err.code, error_code::RESULT_IN_FILE);
    let path = err.data.unwrap()["path"].as_str().unwrap().to_owned();
    let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(value["text"].as_str().map(str::len), Some(bytes));
    let _ = std::fs::remove_dir_all(&dir);
    drop(client);
    shutdown(&ep, daemon);
}

/// 다른 연결의 긴 호출이 돌고 있어도 종료는 그 호출을 취소하고 바로 끝난다.
#[test]
fn shutdown_cancels_calls_in_flight() {
    let ep = endpoint();
    let daemon = start(config(&ep));
    let ep_a = ep.clone();
    let long = std::thread::spawn(move || {
        let mut a = connect(&ep_a).unwrap();
        a.call(&sleep_call(30_000), CallOptions::default(), |_| {})
    });
    std::thread::sleep(Duration::from_millis(200));
    let started = Instant::now();
    shutdown(&ep, daemon);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "종료가 긴 호출을 기다렸다: {:?}",
        started.elapsed()
    );
    let _ = long.join();
}

/// 클라이언트 쪽 취소 표시가 데몬의 연산을 멈춘다(MCP 요청 취소를 데몬에 중계할 때 쓴다).
#[test]
fn caller_cancel_reaches_the_operation() {
    let ep = endpoint();
    let daemon = start(config(&ep));
    let mut client = connect(&ep).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let setter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        flag.store(true, Ordering::SeqCst);
    });
    let started = Instant::now();
    let result =
        client.call_cancellable(&sleep_call(30_000), CallOptions::default(), &cancel, |_| {});
    setter.join().unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "취소가 늦었다: {:?}",
        started.elapsed()
    );
    match result {
        Err(ClientError::Rpc(err)) => {
            assert_eq!(err.code, error_code::OPERATION_FAILED);
            let app: wz_app::AppError = serde_json::from_value(err.data.unwrap()).unwrap();
            assert_eq!(app.code, wz_app::ErrorCode::Cancelled);
        }
        other => panic!("취소 오류가 아니다: {other:?}"),
    }
    drop(client);
    shutdown(&ep, daemon);
}

/// 서비스와 함께 띄운다(`run_with`). [`start`] 처럼 소켓이 열릴 때까지 기다린다.
fn start_with(
    config: DaemonConfig,
    services: Vec<wz_daemon::Service>,
) -> JoinHandle<Result<(), DaemonError>> {
    let endpoint = config.endpoint.clone();
    let handle = std::thread::spawn(move || wz_daemon::run_with(config, services));
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if connect(&endpoint).is_ok() {
            return handle;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("데몬이 뜨지 않았다");
}

fn stats(endpoint: &Endpoint) -> Value {
    connect(endpoint)
        .unwrap()
        .request(method::STATS, Value::Null, Duration::from_secs(5))
        .unwrap()
}

/// 서비스(MCP HTTP 등)의 `Handle::call` 과 IPC `call` 은 같은 실행 흐름을 탄다: 같은 결과·같은
/// 오류이고, 끝나면 진행 중 호출 수가 0 으로 돌아온다(#191).
#[test]
fn service_calls_and_ipc_calls_share_one_path() {
    let ep = endpoint();
    let (tx, rx) = std::sync::mpsc::channel::<wz_daemon::Handle>();
    let service = wz_daemon::Service::new("probe", move |handle| async move {
        let _ = tx.send(handle);
    });
    let daemon = start_with(config(&ep), vec![service]);
    let handle = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let artifacts = std::env::temp_dir().join("wz-daemon-test-artifacts");

    // 보통 스레드에서 불러도 된다(데몬 런타임을 쓴다).
    let via_handle = |op: &str, input: Value| {
        handle.call(op, input, &artifacts, Arc::new(AtomicBool::new(false)))
    };
    let mut client = connect(&ep).unwrap();
    let via_ipc = |client: &mut Client, op: &str, input: Value| {
        let params = CallParams {
            op: op.into(),
            input,
            artifact_dir: None,
        };
        client.call(&params, CallOptions::default(), |_| {})
    };

    let ok_handle = via_handle("test.sleep", json!({ "ms": 1 })).unwrap();
    let ok_ipc = via_ipc(&mut client, "test.sleep", json!({ "ms": 1 })).unwrap();
    assert_eq!(ok_handle, ok_ipc);

    let err_handle = via_handle("nope.op", json!({})).unwrap_err();
    let err_ipc = match via_ipc(&mut client, "nope.op", json!({})) {
        Err(ClientError::Rpc(err)) => err,
        other => panic!("{other:?}"),
    };
    assert_eq!(err_handle.code, wz_app::ErrorCode::UnknownOperation);
    assert_eq!(err_ipc.code, error_code::OPERATION_FAILED);
    let ipc_error: AppError = serde_json::from_value(err_ipc.data.unwrap()).unwrap();
    assert_eq!(ipc_error.code, err_handle.code);
    assert_eq!(ipc_error.message, err_handle.message);

    let bad_input = via_handle("test.sleep", json!({ "ms": "x" })).unwrap_err();
    assert_eq!(bad_input.code, wz_app::ErrorCode::InvalidInput);

    assert_eq!(stats(&ep)["calls_in_flight"], json!(0));
    drop(client);
    shutdown(&ep, daemon);
}

/// 이름 붙은 서비스는 알리기 전에 `starting` 으로 보이고, 알린 뒤에는 그 값이다.
#[test]
fn services_show_starting_until_they_announce() {
    let ep = endpoint();
    let (go, wait) = tokio::sync::oneshot::channel::<()>();
    let service = wz_daemon::Service::new("web", move |handle| async move {
        let _ = wait.await;
        handle.announce(
            "web",
            json!({ "state": "ready", "url": "http://127.0.0.1:1/x" }),
        );
    });
    let daemon = start_with(config(&ep), vec![service]);
    assert_eq!(
        stats(&ep)["services"]["web"],
        json!({ "state": "starting" })
    );
    go.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let web = stats(&ep)["services"]["web"].clone();
        if web["state"] == "ready" {
            assert_eq!(web["url"], "http://127.0.0.1:1/x");
            break;
        }
        assert!(Instant::now() < deadline, "{web}");
        std::thread::sleep(Duration::from_millis(20));
    }
    shutdown(&ep, daemon);
}

/// 서비스가 `touch` 하는 동안에는 유휴 종료가 오지 않는다(MCP `tools/list` 같은 요청).
#[test]
fn service_activity_delays_idle_exit() {
    let ep = endpoint();
    let mut cfg = config(&ep);
    cfg.idle_exit = Some(Duration::from_millis(600));
    let busy_for = Duration::from_millis(1800);
    let service = wz_daemon::Service::new("busy", move |handle| async move {
        let begun = Instant::now();
        while begun.elapsed() < busy_for {
            handle.touch();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    let started = Instant::now();
    let daemon = std::thread::spawn(move || wz_daemon::run_with(cfg, vec![service]));
    daemon.join().unwrap().unwrap();
    let lived = started.elapsed();
    // touch 가 없었다면 0.6초 남짓에 끝났다.
    assert!(lived >= busy_for, "{lived:?}");
    assert!(lived < Duration::from_secs(10), "{lived:?}");
}
