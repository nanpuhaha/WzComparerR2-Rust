//! 동기 클라이언트. CLI 가 tokio 없이 쓴다.
//!
//! 받는 쪽은 별도 스레드가 줄을 읽어 채널로 넘긴다. 그래서 응답·하트비트를 기한을 두고 기다릴 수 있다
//! (Windows 이름 있는 파이프에는 읽기 시간 제한이 없다). 읽기 스레드는 데몬이 연결을 닫으면 끝난다.
//! 오래 사는 프로세스는 클라이언트 하나를 계속 쓴다.

use std::io::{self, BufReader, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use interprocess::local_socket::{ConnectOptions, Stream};
use interprocess::ConnectWaitMode;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::frame::{read_frame, write_frame, FrameError, MAX_FRAME};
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

type Inbox = Receiver<Result<Incoming, ClientError>>;

/// 데몬과의 연결 하나. 요청은 한 번에 하나씩 보낸다.
#[derive(Debug)]
pub struct Client {
    stream: Arc<Stream>,
    inbox: Inbox,
    next_id: u64,
}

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
        let recv = Shared(Arc::clone(&stream));
        let (tx, inbox) = mpsc::channel();
        std::thread::Builder::new()
            .name("wz-ipc-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(recv);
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
                        break;
                    }
                }
            })
            .map_err(ClientError::Connect)?;
        Ok(Self {
            stream,
            inbox,
            next_id: 1,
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
        let id = self.send(method, params)?;
        let deadline = Instant::now() + timeout;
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
        mut on_progress: impl FnMut(&ProgressParams),
    ) -> Result<Value, ClientError> {
        let value =
            serde_json::to_value(params).map_err(|e| ClientError::Protocol(e.to_string()))?;
        let id = self.send(method::CALL, value)?;
        loop {
            match self.inbox.recv_timeout(options.idle_timeout) {
                Ok(message) => match message? {
                    Incoming::Request(note) if note.method == method::PROGRESS => {
                        if let Ok(progress) = serde_json::from_value::<ProgressParams>(note.params)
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
                },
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
        write_frame(
            &mut Shared(Arc::clone(&self.stream)),
            &Request::notification(method, params),
            MAX_FRAME,
        )?;
        Ok(())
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

    fn send(&mut self, method: &str, params: Value) -> Result<u64, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        write_frame(
            &mut Shared(Arc::clone(&self.stream)),
            &Request::new(id, method, params),
            MAX_FRAME,
        )?;
        Ok(id)
    }
}

/// `&Stream` 은 `Read`·`Write` 다. 읽기 스레드와 쓰는 쪽이 한 연결을 나눠 쓴다.
#[derive(Debug)]
struct Shared(Arc<Stream>);

impl Read for Shared {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buf)
    }
}

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&*self.0).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&*self.0).flush()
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
