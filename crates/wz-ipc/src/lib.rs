//! 데몬과 클라이언트 사이의 IPC (ADR-0007, `docs/service-architecture.md` §5).
//!
//! * 전송: `interprocess` 로컬 소켓. Unix 는 사용자 전용(0700) 디렉터리 안의 소켓 파일,
//!   Windows 는 현재 사용자만 열 수 있는 이름 있는 파이프다. Linux 추상 네임스페이스는
//!   권한으로 막을 수 없어 쓰지 않는다.
//! * 메시지: 줄 단위 JSON-RPC 2.0. 한 줄은 최대 [`MAX_FRAME`] 바이트다.
//! * 클라이언트는 동기다(CLI 가 tokio 없이 쓴다). 데몬 쪽 수신기는 `server` 기능의 tokio 구현이다.
//!
//! 이 크레이트는 `wz-*` 크레이트에 의존하지 않는다. 연산 입력·출력은 `serde_json::Value` 로 나른다.

mod client;
mod endpoint;
mod frame;
mod protocol;
#[cfg(feature = "server")]
mod server;

pub use client::{CallOptions, Client, ClientError};
pub use endpoint::{Endpoint, SOCKET_ENV};
pub use frame::{read_frame, write_frame, FrameError, MAX_FRAME};
pub use protocol::{
    error_code, method, CallParams, CancelParams, HelloParams, HelloResult, Incoming,
    ProgressParams, Request, Response, RpcError, PROTOCOL_VERSION,
};
#[cfg(feature = "server")]
pub use server::{Connection, Listener, Writer};
