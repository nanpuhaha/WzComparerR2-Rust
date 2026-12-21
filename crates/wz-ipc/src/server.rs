//! 데몬 쪽 수신기(`server` 기능, tokio).

use std::io;
use std::sync::Arc;
use std::time::Duration;

use interprocess::local_socket::tokio::{Listener as TokioListener, Stream};
use interprocess::local_socket::traits::tokio::Listener as _;
use interprocess::local_socket::ListenerOptions;
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::sync::Mutex;

use crate::frame::{encode, FrameError, MAX_FRAME};
use crate::protocol::{error_code, method, Incoming, Response, RpcError};
use crate::Endpoint;

/// 연결을 받는 수신기.
#[derive(Debug)]
pub struct Listener {
    inner: TokioListener,
}

impl Listener {
    /// 수신을 시작한다. Unix 는 소켓 폴더를 0700 으로 만들고, 남아 있는 소켓 파일은 지운다
    /// (데몬은 잠금 파일로 하나만 뜨므로 그 파일은 죽은 데몬의 것이다). Windows 는 현재 사용자와
    /// SYSTEM 만 열 수 있는 보안 기술자를 붙이고, 원격 연결은 받지 않는다.
    ///
    /// # Errors
    /// 폴더 확인·소켓 생성 실패.
    pub fn bind(endpoint: &Endpoint) -> io::Result<Self> {
        endpoint.prepare_for_listen()?;
        let options = ListenerOptions::new()
            .name(endpoint.name()?)
            .reclaim_name(true)
            .try_overwrite(true)
            .max_spin_time(Duration::from_secs(1));
        #[cfg(windows)]
        let options = {
            use interprocess::os::windows::local_socket::ListenerOptionsExt;
            use interprocess::os::windows::security_descriptor::SecurityDescriptor;
            // 네트워크 로그온은 거부하고, 파이프 소유자(현재 사용자)와 SYSTEM 에게만 모든 권한.
            let sddl = widestring::U16CString::from_str("D:P(D;;GA;;;NU)(A;;GA;;;OW)(A;;GA;;;SY)")
                .map_err(io::Error::other)?;
            options.security_descriptor(SecurityDescriptor::deserialize(&sddl)?)
        };
        Ok(Self {
            inner: options.create_tokio()?,
        })
    }

    /// 다음 연결을 기다린다.
    ///
    /// # Errors
    /// 받기 실패.
    pub async fn accept(&self) -> io::Result<Connection> {
        let stream = self.inner.accept().await?;
        let (read, write) = tokio::io::split(stream);
        Ok(Connection {
            reader: BufReader::new(read),
            writer: Writer(Arc::new(Mutex::new(write))),
        })
    }
}

/// 연결 하나.
#[derive(Debug)]
pub struct Connection {
    reader: BufReader<ReadHalf<Stream>>,
    writer: Writer,
}

impl Connection {
    /// 보내는 쪽. 복제해 여러 작업이 함께 쓴다(응답과 `$/progress`).
    #[must_use]
    pub fn writer(&self) -> Writer {
        self.writer.clone()
    }

    /// 다음 메시지. 연결이 끝나거나 클라이언트가 `$/bye` 를 보내면 `Ok(None)`. 해석할 수 없는 줄은 `Ok(Some(Err(..)))` 로
    /// 돌려주므로 호출자가 오류 응답을 보내고 계속 읽는다.
    ///
    /// 한 줄이 [`MAX_FRAME`] 을 넘으면 JSON 을 해석하지 않고 `frame_too_large` 오류를 보낸 뒤
    /// `Err` 를 돌려준다. 호출자는 연결을 닫는다.
    ///
    /// # Errors
    /// 상한 초과나 읽기 실패.
    pub async fn next(&mut self) -> Result<Option<Result<Incoming, RpcError>>, FrameError> {
        match read_frame_async(&mut self.reader, MAX_FRAME).await {
            Ok(Some(line)) => match Incoming::parse(&line) {
                // 클라이언트가 연결을 놓았다. 닫아서 클라이언트의 읽기 스레드도 끝나게 한다.
                Ok(Incoming::Request(request)) if request.method == method::BYE => Ok(None),
                parsed => Ok(Some(parsed)),
            },
            Ok(None) => Ok(None),
            Err(FrameError::TooLarge { limit }) => {
                let error = RpcError::new(
                    error_code::FRAME_TOO_LARGE,
                    format!("메시지 한 줄이 {limit} 바이트를 넘는다. 연결을 닫는다"),
                )
                .with_data(serde_json::json!({ "kind": "frame_too_large", "limit": limit }));
                let _ = self
                    .writer
                    .send(&Response::err(serde_json::Value::Null, error))
                    .await;
                Err(FrameError::TooLarge { limit })
            }
            Err(err) => Err(err),
        }
    }
}

/// 연결의 보내는 쪽.
#[derive(Debug, Clone)]
pub struct Writer(Arc<Mutex<WriteHalf<Stream>>>);

impl Writer {
    /// 메시지 하나를 한 줄로 보낸다. 여러 작업이 동시에 불러도 줄이 섞이지 않는다.
    ///
    /// # Errors
    /// 직렬화 결과가 [`MAX_FRAME`] 을 넘거나 쓰기 실패.
    pub async fn send<T: Serialize>(&self, message: &T) -> Result<(), FrameError> {
        let mut line = encode(message)?;
        if line.len() > MAX_FRAME {
            return Err(FrameError::TooLarge { limit: MAX_FRAME });
        }
        line.push(b'\n');
        let mut half = self.0.lock().await;
        half.write_all(&line).await?;
        half.flush().await?;
        Ok(())
    }
}

/// [`crate::read_frame`] 의 비동기판. 상한을 넘으면 나머지를 쌓지 않고 멈춘다.
async fn read_frame_async<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> Result<Option<Vec<u8>>, FrameError> {
    let mut line = Vec::new();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok((!line.is_empty()).then_some(line));
        }
        let (chunk, found) = match available.iter().position(|&b| b == b'\n') {
            Some(at) => (&available[..at], true),
            None => (available, false),
        };
        if line.len() + chunk.len() > limit {
            return Err(FrameError::TooLarge { limit });
        }
        line.extend_from_slice(chunk);
        let used = chunk.len() + usize::from(found);
        reader.consume(used);
        if found {
            return Ok(Some(line));
        }
    }
}
