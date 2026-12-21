//! 데몬을 실제 소켓으로 띄워 하트비트·취소·reload·단일 인스턴스·유휴 종료를 본다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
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

static OPS: &[OpEntry] = &[OpEntry::of::<Sleep>()];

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
