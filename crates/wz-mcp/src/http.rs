//! MCP Streamable HTTP (#185, `http` 기능).
//!
//! 데몬 안에서 돌린다. 바깥(tailnet)에 열 때는 `tailscale serve` 가 이 주소로 넘긴다. 그래서 이
//! 서버 자신은 다음만 받는다.
//!
//! * 루프백 주소(`127.0.0.1`, `::1`)에만 묶는다. 그 밖의 주소는 [`bind`] 가 거부한다.
//! * 모든 요청에 `Authorization: Bearer <토큰>` 이 있어야 한다. 없거나 틀리면 401.
//! * `Host` 는 루프백과 설정에 적은 이름(예: tailnet 의 `기계.tailnet.ts.net`)만 받는다
//!   (DNS 리바인딩 방어, rmcp 가 검사한다).
//! * 파일 경로 입력은 [`Config::data_roots`] 안이어야 한다([`crate::WzServer::call`] 이 검사한다).

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;

use http_body_util::{BodyExt as _, Full};
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tower_service::Service as _;

use crate::{Config, ServeError, WzServer};
use wz_app::Registry;

/// MCP 엔드포인트 경로.
pub const PATH: &str = "/mcp";

/// HTTP 설정.
#[derive(Debug, Clone)]
pub struct HttpConfig {
    /// 요청마다 요구하는 토큰.
    pub token: String,
    /// 루프백 밖에서 받을 `Host` 이름(예: `tailscale serve` 가 넘기는 tailnet 이름).
    pub extra_hosts: Vec<String>,
}

/// 루프백 주소에만 묶는다.
///
/// # Errors
///
/// 루프백이 아니거나 묶지 못하면 [`ServeError`].
pub async fn bind(addr: SocketAddr) -> Result<TcpListener, ServeError> {
    if !addr.ip().is_loopback() {
        return Err(ServeError(format!(
            "MCP HTTP 는 루프백 주소(127.0.0.1, ::1)에만 연다: {addr}. 밖에서 쓰려면 tailscale serve 로 넘긴다"
        )));
    }
    TcpListener::bind(addr)
        .await
        .map_err(|err| ServeError(format!("{addr} 에 묶지 못했다: {err}")))
}

/// 새 토큰(128비트 둘, 16진수 64자).
#[must_use]
pub fn new_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// `listener` 로 들어오는 연결을 `stop` 이 끝날 때까지 받는다.
///
/// # Errors
///
/// [`Config::data_roots`] 가 비었거나, 기본 데이터 루트가 그 밖이거나, 토큰이 짧으면
/// [`ServeError`]: HTTP 는 언제나 경로를 제한하고 토큰을 요구한다.
pub async fn serve(
    listener: TcpListener,
    config: Config,
    http: HttpConfig,
    stop: impl std::future::Future<Output = ()> + Send,
) -> Result<(), ServeError> {
    if config.data_roots.as_ref().is_none_or(Vec::is_empty) {
        return Err(ServeError(
            "MCP HTTP 는 data_roots 를 하나 이상 줘야 연다".into(),
        ));
    }
    if let (Some(root), Some(roots)) = (&config.data_root, &config.data_roots) {
        if crate::outside_roots(root, roots) {
            return Err(ServeError(format!(
                "기본 데이터 루트 {} 가 data_roots 밖이다",
                root.display()
            )));
        }
    }
    if http.token.len() < 16 {
        return Err(ServeError("MCP HTTP 토큰이 너무 짧다(16자 이상)".into()));
    }
    let mut hosts: Vec<String> = vec!["localhost".into(), "127.0.0.1".into(), "::1".into()];
    hosts.extend(http.extra_hosts.iter().cloned());
    let shutdown = CancellationToken::new();
    let stopper = shutdown.clone();
    let server = WzServer::new(config, Registry::builtin());
    let mcp = StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_allowed_hosts(hosts)
            .with_cancellation_token(shutdown.child_token()),
    );
    let token: Arc<[u8]> = Arc::from(http.token.into_bytes());
    tokio::pin!(stop);
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = &mut stop => break,
        };
        let Ok((stream, _)) = accepted else {
            continue;
        };
        let mcp = mcp.clone();
        let token = Arc::clone(&token);
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |req: Request<Incoming>| {
                let mut mcp = mcp.clone();
                let token = Arc::clone(&token);
                async move { Ok::<_, Infallible>(route(&mut mcp, &token, req).await) }
            });
            let conn = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service);
            tokio::pin!(conn);
            tokio::select! {
                _ = conn.as_mut() => {}
                () = shutdown.cancelled() => conn.as_mut().graceful_shutdown(),
            }
        });
    }
    stopper.cancel();
    Ok(())
}

type Body = http_body_util::combinators::BoxBody<Bytes, Infallible>;

async fn route(
    mcp: &mut StreamableHttpService<WzServer, LocalSessionManager>,
    token: &[u8],
    req: Request<Incoming>,
) -> Response<Body> {
    if req.uri().path() != PATH {
        return plain(StatusCode::NOT_FOUND, "MCP 경로는 /mcp 다");
    }
    if !authorized(req.headers().get(hyper::header::AUTHORIZATION), token) {
        let mut response = plain(StatusCode::UNAUTHORIZED, "토큰이 없거나 틀렸다");
        response.headers_mut().insert(
            hyper::header::WWW_AUTHENTICATE,
            hyper::header::HeaderValue::from_static("Bearer"),
        );
        return response;
    }
    match mcp.call(req).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

fn plain(status: StatusCode, message: &'static str) -> Response<Body> {
    let mut response = Response::new(Full::new(Bytes::from_static(message.as_bytes())).boxed());
    *response.status_mut() = status;
    response.headers_mut().insert(
        hyper::header::CONTENT_TYPE,
        hyper::header::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

/// `Bearer <토큰>` 을 길이·내용 모두 시간이 같은 비교로 본다.
fn authorized(header: Option<&hyper::header::HeaderValue>, token: &[u8]) -> bool {
    let Some(given) = header
        .map(hyper::header::HeaderValue::as_bytes)
        .and_then(|v| v.strip_prefix(b"Bearer "))
    else {
        return false;
    };
    if given.len() != token.len() {
        return false;
    }
    given
        .iter()
        .zip(token)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer_must_match_exactly() {
        let token = b"0123456789abcdef0123";
        let header = |s: &str| hyper::header::HeaderValue::from_str(s).ok();
        assert!(authorized(
            header("Bearer 0123456789abcdef0123").as_ref(),
            token
        ));
        assert!(!authorized(None, token));
        assert!(!authorized(header("0123456789abcdef0123").as_ref(), token));
        assert!(!authorized(
            header("Bearer 0123456789abcdef012").as_ref(),
            token
        ));
        assert!(!authorized(
            header("Bearer 0123456789abcdef0124").as_ref(),
            token
        ));
        assert!(!authorized(
            header("Basic 0123456789abcdef0123").as_ref(),
            token
        ));
    }

    #[test]
    fn tokens_are_long_and_fresh() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }

    #[tokio::test]
    async fn only_loopback_binds() {
        assert!(bind("0.0.0.0:0".parse().unwrap()).await.is_err());
        assert!(bind("192.168.0.10:0".parse().unwrap()).await.is_err());
        assert!(bind("127.0.0.1:0".parse().unwrap()).await.is_ok());
    }
}
