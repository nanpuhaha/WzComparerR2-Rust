//! 동기 클라이언트. CLI 가 tokio 없이 쓴다.
//!
//! 연결마다 스레드 두 개를 둔다. 이름 있는 파이프(Windows)에는 읽기·쓰기 시간 제한이 없고,
//! 비차단 모드에서는 "아직 자료 없음"과 "연결 끝"을 구별할 수 없어서다.
//! * 읽기 스레드: 줄을 읽어 채널로 넘긴다. 그래서 응답·하트비트를 기한을 두고 기다릴 수 있다.
//! * 쓰기 스레드: 줄을 쓰고 끝났다고 알린다. 호출자는 기한까지만 기다린다. 기한이 지나면 그 연결은
//!   줄이 반쯤 남았을 수 있으므로 닫힌 것으로 보고 더 쓰지 않는다.
//! * 클라이언트를 버리면 `$/bye` 를 보낸다. 수신기는 그 줄을 받으면 연결을 닫고, 그러면 읽기 스레드도
//!   끝난다.

use std::io::{self, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use interprocess::local_socket::{ConnectOptions, Stream};
use interprocess::ConnectWaitMode;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::frame::{encode, read_frame, FrameError, MAX_FRAME};
use crate::protocol::{
    method, CallParams, CancelParams, HelloParams, HelloResult, Incoming, ProgressParams, Request,
    RpcError, PROTOCOL_VERSION,
};
use crate::Endpoint;

/// 클라이언트 오류.
#[derive(Debug)]
pub enum ClientError {
    /// 데몬에 연결하지 못했다(없거나, 폴더 권한이 맞지 않거나, 기한 초과).
    Connect(io::Error),
    /// 정해진 시간 안에 응답이 없다.
    Timeout {
        /// 기다린 메서드.
        method: &'static str,
        /// 기다린 시간.
        after: Duration,
    },
    /// `call` 도중 데몬이 하트비트도 보내지 않았다. `cancel` 을 보낸 뒤 돌려준다.
    Unresponsive {
        /// 아무 메시지도 받지 못한 시간.
        after: Duration,
    },
    /// 데몬이 연결을 닫았다.
    Closed,
    /// 프레임 오류(상한 초과 포함).
    Frame(FrameError),
    /// 데몬이 프로토콜에 맞지 않는 메시지를 보냈다.
    Protocol(String),
    /// 데몬이 오류 응답을 보냈다.
    Rpc(RpcError),
    /// 프로토콜 버전이나 연산 레지스트리가 다르다.
    VersionMismatch {
        /// 이 클라이언트.
        ours: String,
        /// 데몬.
        theirs: String,
    },
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(err) => write!(f, "데몬에 연결하지 못했다: {err}"),
            Self::Timeout { method, after } => {
                write!(
                    f,
                    "데몬이 {method} 에 {}ms 안에 답하지 않았다",
                    after.as_millis()
                )
            }
            Self::Unresponsive { after } => {
                write!(f, "데몬이 {}초 동안 응답이 없어 취소했다", after.as_secs())
            }
            Self::Closed => write!(f, "데몬이 연결을 닫았다"),
            Self::Frame(err) => write!(f, "{err}"),
            Self::Protocol(msg) => write!(f, "데몬 메시지가 프로토콜에 맞지 않는다: {msg}"),
            Self::Rpc(err) => write!(f, "{err}"),
            Self::VersionMismatch { ours, theirs } => {
                write!(f, "데몬 버전이 다르다(이쪽 {ours}, 데몬 {theirs})")
            }
        }
    }
}

impl std::error::Error for ClientError {}

impl From<FrameError> for ClientError {
    fn from(err: FrameError) -> Self {
        match err {
            FrameError::Io(io) if is_disconnect(&io) => Self::Closed,
            other => Self::Frame(other),
        }
    }
}

fn is_disconnect(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::UnexpectedEof
    )
}

/// `call` 기한.
#[derive(Debug, Clone, Copy)]
pub struct CallOptions {
    /// 이 시간 동안 응답도 `$/progress` 도 없으면 `cancel` 을 보내고 [`ClientError::Unresponsive`].
    pub idle_timeout: Duration,
}

impl Default for CallOptions {
    fn default() -> Self {
        Self {
            idle_timeout: Duration::from_secs(30),
        }
    }
}

/// [`Client::call_cancellable`] 이 취소 표시를 보는 간격.
const CANCEL_POLL: Duration = Duration::from_millis(50);

type Inbox = Receiver<Result<Incoming, ClientError>>;

/// 데몬과의 연결 하나. 요청은 한 번에 하나씩 보낸다.
#[derive(Debug)]
pub struct Client {
    outbox: Option<Sender<Outgoing>>,
    inbox: Inbox,
    next_id: u64,
    /// 쓰기가 실패했거나 기한을 넘겼다. 이 연결로는 더 보내지 않는다.
    closed: Arc<AtomicBool>,
}

/// 쓰기 스레드에 넘기는 한 줄. `done` 으로 결과를 돌려받는다(없으면 기다리지 않는다).
#[derive(Debug)]
struct Outgoing {
    line: Vec<u8>,
    done: Option<SyncSender<io::Result<()>>>,
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(outbox) = self.outbox.take() {
            if !self.closed.load(Ordering::Relaxed) {
                if let Ok(mut line) = encode(&Request::notification(method::BYE, Value::Null)) {
                    line.push(b'\n');
                    let _ = outbox.send(Outgoing { line, done: None });
                }
            }
            // outbox 를 버리면 쓰기 스레드는 남은 줄을 쓰고 끝난다.
        }
        self.closed.store(true, Ordering::Relaxed);
    }
}

/// 끊긴 연결에 남은 `cancel` 처럼 실패해도 되는 쓰기의 기한.
const BEST_EFFORT_WRITE: Duration = Duration::from_secs(1);

impl Client {
    /// 연결한다. Unix 에서는 소켓 폴더가 현재 사용자 전용인지 먼저 확인한다.
    ///
    /// # Errors
    /// 폴더 확인·연결 실패는 [`ClientError::Connect`].
    pub fn connect(endpoint: &Endpoint, timeout: Duration) -> Result<Self, ClientError> {
        endpoint.check_private().map_err(ClientError::Connect)?;
        let name = endpoint.name().map_err(ClientError::Connect)?;
        let stream = ConnectOptions::new()
            .name(name)
            .wait_mode(ConnectWaitMode::Timeout(timeout))
            .connect_sync()
            .map_err(ClientError::Connect)?;
        let stream = Arc::new(stream);
        let closed = Arc::new(AtomicBool::new(false));

        let (tx, inbox) = mpsc::channel();
        let reader = Arc::clone(&stream);
        std::thread::Builder::new()
            .name("wz-ipc-reader".into())
            .spawn(move || read_loop(&reader, &tx))
            .map_err(ClientError::Connect)?;

        let (outbox, pending) = mpsc::channel::<Outgoing>();
        let writer_closed = Arc::clone(&closed);
        std::thread::Builder::new()
            .name("wz-ipc-writer".into())
            .spawn(move || write_loop(&stream, &pending, &writer_closed))
            .map_err(ClientError::Connect)?;

        Ok(Self {
            outbox: Some(outbox),
            inbox,
            next_id: 1,
            closed,
        })
    }

    /// `hello` 를 보내고 프로토콜 버전·레지스트리 해시가 같은지 본다.
    ///
    /// # Errors
    /// 다르면 [`ClientError::VersionMismatch`], 기한 안에 답이 없으면 [`ClientError::Timeout`].
    pub fn hello(
        &mut self,
        params: &HelloParams,
        timeout: Duration,
    ) -> Result<HelloResult, ClientError> {
        let value =
            serde_json::to_value(params).map_err(|e| ClientError::Protocol(e.to_string()))?;
        let result: HelloResult = self.request_as(method::HELLO, value, timeout)?;
        if result.protocol != PROTOCOL_VERSION || result.registry_hash != params.registry_hash {
            return Err(ClientError::VersionMismatch {
                ours: format!(
                    "protocol {} / {}",
                    PROTOCOL_VERSION,
                    short(&params.registry_hash)
                ),
                theirs: format!(
                    "protocol {} / {} ({})",
                    result.protocol,
                    short(&result.registry_hash),
                    result.daemon_version
                ),
            });
        }
        Ok(result)
    }

    /// 요청 하나를 보내고 결과를 기다린다. 그사이 온 알림은 버린다.
    ///
    /// # Errors
    /// 오류 응답은 [`ClientError::Rpc`], 기한 초과는 [`ClientError::Timeout`].
    pub fn request(
        &mut self,
        method: &'static str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ClientError> {
        let deadline = Instant::now() + timeout;
        let id = self.send(method, params, deadline)?;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.inbox.recv_timeout(left) {
                Ok(message) => {
                    if let Some(result) = take_response(message?, id) {
                        return result;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(ClientError::Timeout {
                        method,
                        after: timeout,
                    })
                }
                Err(RecvTimeoutError::Disconnected) => return Err(ClientError::Closed),
            }
        }
    }

    /// 연산을 부른다. 데몬의 `$/progress` 가 올 때마다 `on_progress` 를 부르고 기한을 다시 센다.
    ///
    /// # Errors
    /// 연산 오류는 [`ClientError::Rpc`](코드 `OPERATION_FAILED`, `data` 에 `AppError`),
    /// 하트비트가 끊기면 `cancel` 을 보낸 뒤 [`ClientError::Unresponsive`].
    pub fn call(
        &mut self,
        params: &CallParams,
        options: CallOptions,
        on_progress: impl FnMut(&ProgressParams),
    ) -> Result<Value, ClientError> {
        self.call_cancellable(params, options, &AtomicBool::new(false), on_progress)
    }

    /// [`Client::call`] 과 같고, `cancel` 이 켜지면 데몬에 `cancel` 을 한 번 보낸다. 그 뒤에도
    /// 데몬의 답(보통 `cancelled` 연산 오류)을 기다린다. 데몬이 이미 끝낸 호출이면 결과가 그대로 온다.
    ///
    /// # Errors
    /// [`Client::call`] 과 같다.
    pub fn call_cancellable(
        &mut self,
        params: &CallParams,
        options: CallOptions,
        cancel: &AtomicBool,
        mut on_progress: impl FnMut(&ProgressParams),
    ) -> Result<Value, ClientError> {
        let value =
            serde_json::to_value(params).map_err(|e| ClientError::Protocol(e.to_string()))?;
        let id = self.send(method::CALL, value, Instant::now() + options.idle_timeout)?;
        // 취소를 자주 보도록 짧게 나눠 기다린다. 기한은 마지막으로 무언가 받은 때부터 센다.
        let tick = options.idle_timeout.min(CANCEL_POLL);
        let mut last_heard = Instant::now();
        let mut cancel_sent = false;
        loop {
            if !cancel_sent && cancel.load(Ordering::Relaxed) {
                cancel_sent = true;
                let _ = self.notify(
                    method::CANCEL,
                    serde_json::json!(CancelParams {
                        id: Value::from(id)
                    }),
                );
            }
            match self.inbox.recv_timeout(tick) {
                Ok(message) => {
                    last_heard = Instant::now();
                    match message? {
                        Incoming::Request(note) if note.method == method::PROGRESS => {
                            if let Ok(progress) =
                                serde_json::from_value::<ProgressParams>(note.params)
                            {
                                if progress.id == id {
                                    on_progress(&progress);
                                }
                            }
                        }
                        other => {
                            if let Some(result) = take_response(other, id) {
                                return result;
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) if last_heard.elapsed() < options.idle_timeout => {}
                Err(RecvTimeoutError::Timeout) => {
                    // 데몬이 멈췄을 수 있다. 취소를 알리고(실패해도 괜찮다) 끝낸다.
                    let _ = self.notify(
                        method::CANCEL,
                        serde_json::json!(CancelParams {
                            id: Value::from(id)
                        }),
                    );
                    return Err(ClientError::Unresponsive {
                        after: options.idle_timeout,
                    });
                }
                Err(RecvTimeoutError::Disconnected) => return Err(ClientError::Closed),
            }
        }
    }

    /// 알림을 보낸다.
    ///
    /// # Errors
    /// 쓰기 실패.
    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), ClientError> {
        let note = Request::notification(method, params);
        self.write(&note, Instant::now() + BEST_EFFORT_WRITE)
    }

    fn request_as<T: DeserializeOwned>(
        &mut self,
        method: &'static str,
        params: Value,
        timeout: Duration,
    ) -> Result<T, ClientError> {
        let value = self.request(method, params, timeout)?;
        serde_json::from_value(value).map_err(|e| ClientError::Protocol(e.to_string()))
    }

    fn send(&mut self, method: &str, params: Value, deadline: Instant) -> Result<u64, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&Request::new(id, method, params), deadline)?;
        Ok(id)
    }

    /// 한 줄을 쓰기 스레드에 넘기고 기한까지 끝나길 기다린다.
    ///
    /// 실패하거나 기한을 넘기면 데몬 쪽에 끝나지 않은 줄이 남았을 수 있다. 그 뒤 메시지는 그 줄에
    /// 붙어 깨지므로 연결을 닫힌 것으로 보고, 이후 쓰기는 [`ClientError::Closed`] 로 거절한다
    /// (다시 연결해야 한다).
    fn write(&self, message: &Request, deadline: Instant) -> Result<(), ClientError> {
        if self.closed.load(Ordering::Relaxed) {
            return Err(ClientError::Closed);
        }
        let mut line = encode(message)?;
        if line.len() > MAX_FRAME {
            return Err(FrameError::TooLarge { limit: MAX_FRAME }.into());
        }
        line.push(b'\n');
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        let sent = self.outbox.as_ref().map(|outbox| {
            outbox.send(Outgoing {
                line,
                done: Some(done_tx),
            })
        });
        if !matches!(sent, Some(Ok(()))) {
            self.closed.store(true, Ordering::Relaxed);
            return Err(ClientError::Closed);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        let result = match done_rx.recv_timeout(left) {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(err)) => Err(ClientError::from(FrameError::Io(err))),
            Err(RecvTimeoutError::Timeout) => Err(ClientError::Timeout {
                method: "write",
                after: left,
            }),
            Err(RecvTimeoutError::Disconnected) => Err(ClientError::Closed),
        };
        self.closed.store(true, Ordering::Relaxed);
        result
    }
}

/// 읽기 스레드. 연결이 끝나면(데몬이 닫거나 `$/bye` 뒤) 끝난다.
fn read_loop(stream: &Stream, tx: &mpsc::Sender<Result<Incoming, ClientError>>) {
    let mut reader = BufReader::new(stream);
    loop {
        let message = match read_frame(&mut reader, MAX_FRAME) {
            Ok(Some(line)) => {
                Incoming::parse(&line).map_err(|err| ClientError::Protocol(err.message))
            }
            Ok(None) => Err(ClientError::Closed),
            Err(err) => Err(err.into()),
        };
        let stop = message.is_err();
        if tx.send(message).is_err() || stop {
            return;
        }
    }
}

/// 쓰기 스레드. 받은 줄을 차례로 쓴다. 쓰기가 실패하면 연결을 닫힌 것으로 표시하고 끝난다.
/// 클라이언트가 버려지면(채널이 닫히면) 남은 줄을 쓰고 끝난다.
fn write_loop(stream: &Stream, pending: &Receiver<Outgoing>, closed: &AtomicBool) {
    let mut writer = stream;
    for outgoing in pending {
        let result = writer
            .write_all(&outgoing.line)
            .and_then(|()| writer.flush());
        let failed = result.is_err();
        if let Some(done) = outgoing.done {
            let _ = done.send(result);
        }
        if failed {
            closed.store(true, Ordering::Relaxed);
            return;
        }
    }
}

/// 기다리던 응답이면 결과를 꺼낸다. 다른 메시지는 `None`(버린다).
fn take_response(message: Incoming, id: u64) -> Option<Result<Value, ClientError>> {
    let Incoming::Response(response) = message else {
        return None;
    };
    if response.id != id {
        // 데몬이 요청을 읽지 못한 오류(id null)는 이 요청의 실패로 본다.
        if response.id.is_null() {
            return Some(Err(response.error.map_or_else(
                || ClientError::Protocol("id 없는 응답".into()),
                ClientError::Rpc,
            )));
        }
        return None;
    }
    Some(match response.error {
        Some(error) => Err(ClientError::Rpc(error)),
        // `"result": null` 은 역직렬화하면 `None` 이다.
        None => Ok(response.result.unwrap_or(Value::Null)),
    })
}

fn short(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}
