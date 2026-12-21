//! 실제 로컬 소켓으로 클라이언트와 수신기를 주고받는다(3 OS CI).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use serde_json::{json, Value};
use wz_ipc::{
    error_code, method, CallOptions, CallParams, Client, ClientError, Connection, Endpoint,
    HelloParams, HelloResult, Incoming, Listener, ProgressParams, Request, Response, RpcError,
    MAX_FRAME, PROTOCOL_VERSION,
};

const HASH: &str = "0123456789abcdef0123456789abcdef";

fn unique_endpoint(tag: &str) -> Endpoint {
    let name = format!("wz-ipc-test-{tag}-{}", std::process::id());
    if cfg!(windows) {
        Endpoint::at(name)
    } else {
        // 소켓 경로 길이 상한(macOS 104바이트)을 넘지 않게 짧은 곳에 둔다.
        Endpoint::at(std::path::Path::new("/tmp").join(name).join("d.sock"))
    }
}

/// 테스트용 데몬: hello, `call`(op 이름으로 동작을 고른다), `cancel` 무시.
async fn serve(mut conn: Connection) {
    let writer = conn.writer();
    while let Ok(Some(message)) = conn.next().await {
        let request = match message {
            Ok(Incoming::Request(r)) => r,
            Ok(Incoming::Response(_)) => continue,
            Err(error) => {
                let _ = writer.send(&Response::err(Value::Null, error)).await;
                continue;
            }
        };
        let Some(id) = request.id.clone() else {
            continue;
        };
        let reply = match request.method.as_str() {
            method::HELLO => Response::ok(
                id,
                serde_json::to_value(HelloResult {
                    protocol: PROTOCOL_VERSION,
                    registry_hash: HASH.into(),
                    daemon_version: "test".into(),
                    pid: std::process::id(),
                })
                .unwrap(),
            ),
            method::CALL => {
                let params: CallParams = serde_json::from_value(request.params).unwrap();
                match params.op.as_str() {
                    "echo" => {
                        for step in ["a", "b"] {
                            let note = Request::notification(
                                method::PROGRESS,
                                serde_json::to_value(ProgressParams {
                                    id: id.clone(),
                                    message: Some(step.into()),
                                })
                                .unwrap(),
                            );
                            writer.send(&note).await.unwrap();
                        }
                        Response::ok(id, params.input)
                    }
                    "null" => Response::ok(id, Value::Null),
                    "fail" => Response::err(
                        id,
                        RpcError::new(error_code::OPERATION_FAILED, "실패")
                            .with_data(json!({ "code": "not_found" })),
                    ),
                    // 하트비트 없이 오래 걸린다.
                    "hang" => {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        Response::ok(id, Value::Null)
                    }
                    other => Response::err(
                        id,
                        RpcError::new(error_code::METHOD_NOT_FOUND, format!("op {other}")),
                    ),
                }
            }
            _ => Response::err(id, RpcError::new(error_code::METHOD_NOT_FOUND, "?")),
        };
        if writer.send(&reply).await.is_err() {
            break;
        }
    }
}

/// 수신기를 별도 런타임 스레드에서 띄우고, 준비되면 돌려준다.
fn spawn_daemon(endpoint: &Endpoint) -> std::thread::JoinHandle<()> {
    spawn_with(endpoint, serve)
}

fn spawn_with<F, Fut>(endpoint: &Endpoint, handler: F) -> std::thread::JoinHandle<()>
where
    F: Fn(Connection) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let endpoint = endpoint.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let listener = Listener::bind(&endpoint).unwrap();
            ready_tx.send(()).unwrap();
            while let Ok(conn) = listener.accept().await {
                tokio::spawn(handler(conn));
            }
        });
    });
    ready_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    handle
}

fn hello() -> HelloParams {
    HelloParams {
        protocol: PROTOCOL_VERSION,
        registry_hash: HASH.into(),
        client_version: "test".into(),
    }
}

#[test]
fn hello_call_progress_and_errors() {
    let endpoint = unique_endpoint("rt");
    let _daemon = spawn_daemon(&endpoint);
    let mut client = Client::connect(&endpoint, Duration::from_secs(1)).unwrap();

    let info = client.hello(&hello(), Duration::from_secs(2)).unwrap();
    assert_eq!(info.protocol, PROTOCOL_VERSION);

    let mut steps = Vec::new();
    let input = json!({ "path": "Character/Weapon", "s": "줄\n바꿈" });
    let out = client
        .call(
            &CallParams {
                op: "echo".into(),
                input: input.clone(),
                artifact_dir: None,
            },
            CallOptions::default(),
            |p| steps.push(p.message.clone()),
        )
        .unwrap();
    assert_eq!(out, input);
    assert_eq!(steps, [Some("a".into()), Some("b".into())]);

    let null = client
        .call(
            &CallParams {
                op: "null".into(),
                input: json!({}),
                artifact_dir: None,
            },
            CallOptions::default(),
            |_| {},
        )
        .unwrap();
    assert_eq!(null, Value::Null);

    match client.call(
        &CallParams {
            op: "fail".into(),
            input: json!({}),
            artifact_dir: None,
        },
        CallOptions::default(),
        |_| {},
    ) {
        Err(ClientError::Rpc(err)) => {
            assert_eq!(err.code, error_code::OPERATION_FAILED);
            assert_eq!(err.data, Some(json!({ "code": "not_found" })));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn registry_mismatch_is_reported() {
    let endpoint = unique_endpoint("mm");
    let _daemon = spawn_daemon(&endpoint);
    let mut client = Client::connect(&endpoint, Duration::from_secs(1)).unwrap();
    let mut params = hello();
    params.registry_hash = "ffffffffffffffff".into();
    assert!(matches!(
        client.hello(&params, Duration::from_secs(2)),
        Err(ClientError::VersionMismatch { .. })
    ));
}

#[test]
fn silent_daemon_is_cancelled_after_idle_timeout() {
    let endpoint = unique_endpoint("idle");
    let _daemon = spawn_daemon(&endpoint);
    let mut client = Client::connect(&endpoint, Duration::from_secs(1)).unwrap();
    let started = std::time::Instant::now();
    let result = client.call(
        &CallParams {
            op: "hang".into(),
            input: json!({}),
            artifact_dir: None,
        },
        CallOptions {
            idle_timeout: Duration::from_millis(300),
        },
        |_| {},
    );
    assert!(
        matches!(result, Err(ClientError::Unresponsive { .. })),
        "{result:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn oversized_line_gets_frame_too_large_and_close() {
    use interprocess::local_socket::{traits::Stream as _, GenericFilePath, Stream, ToFsName};
    use std::io::{BufRead, BufReader, Write};

    let endpoint = unique_endpoint("big");
    let _daemon = spawn_daemon(&endpoint);
    let name = endpoint
        .path()
        .as_os_str()
        .to_fs_name::<GenericFilePath>()
        .unwrap();
    let mut stream = Stream::connect(name).unwrap();
    // 상한보다 1바이트 긴 줄. 데몬은 끝까지 읽지 않고 오류를 보낸 뒤 닫는다.
    let line = vec![b'x'; MAX_FRAME + 1];
    let _ = stream.write_all(&line);
    let _ = stream.write_all(b"\n");
    let mut reader = BufReader::new(&stream);
    let mut reply = String::new();
    reader.read_line(&mut reply).unwrap();
    let response: Response = serde_json::from_str(&reply).unwrap();
    assert_eq!(
        response.error.map(|e| e.code),
        Some(error_code::FRAME_TOO_LARGE)
    );
    let mut rest = String::new();
    assert_eq!(
        reader.read_line(&mut rest).unwrap_or(0),
        0,
        "그 뒤 연결은 닫힌다"
    );
}

#[test]
fn no_daemon_is_a_connect_error() {
    let endpoint = unique_endpoint("none");
    endpoint.prepare_for_listen().unwrap();
    assert!(matches!(
        Client::connect(&endpoint, Duration::from_millis(200)),
        Err(ClientError::Connect(_))
    ));
}

/// 클라이언트를 버리면 연결이 닫혀 데몬이 알 수 있다(읽기 스레드가 남지 않는다).
#[test]
fn dropping_the_client_closes_the_connection() {
    let endpoint = unique_endpoint("drop");
    let (closed_tx, closed_rx) = std::sync::mpsc::channel::<()>();
    let closed_tx = std::sync::Arc::new(std::sync::Mutex::new(closed_tx));
    let _daemon = spawn_with(&endpoint, move |mut conn: Connection| {
        let closed_tx = std::sync::Arc::clone(&closed_tx);
        async move {
            let writer = conn.writer();
            while let Ok(Some(Ok(Incoming::Request(request)))) = conn.next().await {
                if let Some(id) = request.id {
                    let _ = writer.send(&Response::ok(id, Value::Null)).await;
                }
            }
            let _ = closed_tx.lock().unwrap().send(());
        }
    });
    let mut client = Client::connect(&endpoint, Duration::from_secs(1)).unwrap();
    client
        .request(method::STATS, Value::Null, Duration::from_secs(2))
        .unwrap();
    drop(client);
    closed_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("클라이언트를 버렸는데 연결이 닫히지 않았다");
}

/// 데몬이 읽지 않아 쓰기 버퍼가 차도 호출은 기한 안에 끝난다.
#[test]
fn writes_respect_the_deadline_when_the_daemon_stops_reading() {
    let endpoint = unique_endpoint("stall");
    let _daemon = spawn_with(&endpoint, |conn: Connection| async move {
        // 받기만 하고 읽지 않는다.
        tokio::time::sleep(Duration::from_secs(30)).await;
        drop(conn);
    });
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let endpoint_for_client = endpoint.clone();
    std::thread::spawn(move || {
        let mut client = Client::connect(&endpoint_for_client, Duration::from_secs(1)).unwrap();
        let big = "x".repeat(MAX_FRAME - 1024);
        let started = std::time::Instant::now();
        let result = client.call(
            &CallParams {
                op: "echo".into(),
                input: json!({ "big": big }),
                artifact_dir: None,
            },
            CallOptions {
                idle_timeout: Duration::from_millis(500),
            },
            |_| {},
        );
        // 줄 일부만 보낸 연결은 다시 쓰지 않는다(다음 메시지가 남은 줄에 붙어 깨진다).
        let after = client.request(method::STATS, Value::Null, Duration::from_secs(1));
        let _ = done_tx.send((
            result.is_err() && matches!(after, Err(ClientError::Closed)),
            started.elapsed(),
        ));
    });
    let (failed, elapsed) = done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("쓰기가 기한을 넘겨 막혔다");
    assert!(failed);
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
}
