//! 데몬 안의 MCP Streamable HTTP(#185). `daemon.toml` 의 `[mcp_http]` 로 켜고, 맨 HTTP/1.1 로
//! `initialize` → `tools/list` → `tools/call` 을 주고받아 `golden/mcp_http_session.json` 과 비교한다
//! (`WZ_UPDATE_GOLDEN=1` 이면 다시 만든다). 토큰 없음·틀림, 모르는 Host, data_roots 밖 경로,
//! 루프백 밖 주소는 거부한다. CI 의 3 OS 테스트 잡에서 돈다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const TAILNET_HOST: &str = "wz-test.tailnet.ts.net";

struct Daemon {
    socket: String,
    config: PathBuf,
    child: Child,
}

impl Daemon {
    fn start(dir: &Path, config: &Path) -> Self {
        Self::start_idle(dir, config, 120)
    }

    /// `--idle-exit <idle_exit>` 로 띄운다.
    fn start_idle(dir: &Path, config: &Path, idle_exit: u64) -> Self {
        let socket = socket_name(dir);
        let child = Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(["daemon", "run", "--idle-exit", &idle_exit.to_string()])
            .env("WZ_DAEMON_SOCKET", &socket)
            .env("WZ_DAEMON_CONFIG", config)
            .spawn()
            .unwrap();
        Self {
            socket,
            config: config.to_path_buf(),
            child,
        }
    }

    fn wz(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(args)
            .env("WZ_DAEMON_SOCKET", &self.socket)
            .env("WZ_DAEMON_CONFIG", &self.config)
            .env_remove("WZ_DAEMON")
            .output()
            .unwrap()
    }

    /// `wz daemon status --json` 의 `stats.services.mcp_http` 에 주소가 뜰 때까지 기다린다.
    fn mcp_url(&self) -> String {
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            let out = self.wz(&["daemon", "status", "--json"]);
            if out.status.success() {
                let status: Value = serde_json::from_slice(&out.stdout).unwrap();
                let http = &status["stats"]["services"]["mcp_http"];
                assert!(http.get("error").is_none(), "MCP HTTP 오류: {http}");
                if let Some(url) = http["url"].as_str() {
                    return url.to_owned();
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("MCP HTTP 주소가 30초 안에 뜨지 않았다");
    }
}

impl Daemon {
    /// `wz daemon stop` 이 성공하고 같은 프로세스가 강제 종료 없이 제한 시간 안에 정상으로
    /// 끝나는지 본다. 실패하면 `Drop` 이 정리한다.
    fn stop_gracefully(&mut self) {
        let out = self.wz(&["daemon", "stop"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "데몬 종료 코드: {status}");
                return;
            }
            assert!(Instant::now() < deadline, "데몬이 15초 안에 끝나지 않았다");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Ok(Some(_)) = self.child.try_wait() {
            return;
        }
        let _ = self.wz(&["daemon", "stop"]);
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
    }
}

fn socket_name(dir: &Path) -> String {
    if cfg!(windows) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        format!(
            "wz-mcp-http-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        )
    } else {
        dir.join("sock").join("d.sock").display().to_string()
    }
}

fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    std::fs::create_dir_all(data.join("String")).unwrap();
    std::fs::create_dir_all(data.join("Item")).unwrap();
    std::fs::write(
        data.join("String").join("String_000.wz"),
        corpus_builder::strings_pkg1(),
    )
    .unwrap();
    std::fs::write(
        data.join("Item").join("Item_000.wz"),
        corpus_builder::props_pkg1(),
    )
    .unwrap();
    std::fs::create_dir_all(data.join("Mob")).unwrap();
    std::fs::write(data.join("Mob").join("Mob_000.wz"), big_canvas_pkg()).unwrap();
    data
}

/// PNG 가 256 KiB(산출물 인라인 한도)를 넘도록 잡음 픽셀을 채운 캔버스(`big.img/canvas`).
fn big_canvas_pkg() -> Vec<u8> {
    const SIDE: i32 = 360;
    let mut seed = 0x2545_f491_u32;
    let texels: Vec<u8> = (0..SIDE * SIDE * 4)
        .map(|_| {
            // xorshift: 결정적이고 압축이 거의 안 된다.
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 24) as u8
        })
        .collect();
    let mut b = corpus_builder::WzBuilder::new();
    let root = b.root_property_begin();
    b.canvas_plain_with_props("canvas", SIDE, SIDE, &texels, |_| 0);
    b.root_property_end(root, 1);
    let body = b.into_vec();
    corpus_builder::pkg1_with_images(&[("big.img", &body)])
}

fn write_config(dir: &Path, data: &Path, listen: &str) -> PathBuf {
    let config = dir.join("daemon.toml");
    let text = format!(
        "artifact_dir = {artifacts:?}\n\n[mcp_http]\nenabled = true\nlisten = {listen:?}\ndata_roots = [{data:?}]\nallowed_hosts = [{TAILNET_HOST:?}]\ntoken_file = {token:?}\n",
        artifacts = dir.join("artifacts").display().to_string(),
        data = data.display().to_string(),
        token = dir.join("mcp-token").display().to_string(),
    );
    std::fs::write(&config, text).unwrap();
    config
}

/// HTTP 응답 하나.
struct Reply {
    status: u16,
    headers: HashMap<String, String>,
    /// SSE 면 `id` 가 맞는 메시지, JSON 이면 본문.
    message: Option<Value>,
}

struct Client {
    addr: String,
    token: Option<String>,
    host: String,
    session: Option<String>,
}

impl Client {
    fn post(&self, path: &str, body: &Value) -> Reply {
        let body = body.to_string();
        let mut head = format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-06-18\r\nConnection: close\r\nContent-Length: {len}\r\n",
            host = self.host,
            len = body.len(),
        );
        if let Some(token) = &self.token {
            head.push_str(&format!("Authorization: Bearer {token}\r\n"));
        }
        if let Some(session) = &self.session {
            head.push_str(&format!("Mcp-Session-Id: {session}\r\n"));
        }
        head.push_str("\r\n");
        let mut stream = TcpStream::connect(&self.addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body.as_bytes()).unwrap();
        stream.flush().unwrap();
        let want_id = serde_json::from_str::<Value>(&body)
            .unwrap()
            .get("id")
            .cloned();
        read_reply(&mut stream, want_id.as_ref())
    }

    fn call(&self, id: u64, method: &str, params: Value) -> Value {
        let reply = self.post(
            "/mcp",
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        );
        assert_eq!(reply.status, 200, "{method}");
        reply.message.expect("응답 메시지가 없다")
    }
}

/// 헤더를 읽고, 본문(고정 길이·chunked)을 풀어 SSE `data:` 나 JSON 에서 `want_id` 응답을 찾는다.
/// SSE 스트림이 바로 닫히지 않을 수 있어 응답을 찾으면 그만 읽는다.
fn read_reply(stream: &mut TcpStream, want_id: Option<&Value>) -> Reply {
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    let header_end = loop {
        if let Some(pos) = find(&raw, b"\r\n\r\n") {
            break pos;
        }
        let n = stream.read(&mut buf).unwrap();
        assert!(n > 0, "헤더 전에 연결이 끊겼다");
        raw.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let mut rest = raw[header_end + 4..].to_vec();
    let chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.contains("chunked"));
    let length: Option<usize> = headers.get("content-length").map(|v| v.parse().unwrap());
    let is_sse = headers
        .get("content-type")
        .is_some_and(|v| v.starts_with("text/event-stream"));
    let mut body = Vec::new();
    let mut done = false;
    loop {
        if chunked {
            // 끝난 chunk 들을 body 로 옮긴다.
            while let Some(line_end) = find(&rest, b"\r\n") {
                let size_text = String::from_utf8_lossy(&rest[..line_end]).into_owned();
                let size =
                    usize::from_str_radix(size_text.split(';').next().unwrap().trim(), 16).unwrap();
                if size == 0 {
                    done = true;
                    break;
                }
                if rest.len() < line_end + 2 + size + 2 {
                    break;
                }
                body.extend_from_slice(&rest[line_end + 2..line_end + 2 + size]);
                rest.drain(..line_end + 2 + size + 2);
            }
        } else {
            body.append(&mut rest);
            if length.is_some_and(|len| body.len() >= len) {
                done = true;
            }
        }
        if is_sse {
            if let Some(message) = sse_message(&body, want_id) {
                return Reply {
                    status,
                    headers,
                    message: Some(message),
                };
            }
        }
        if done {
            break;
        }
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            if !chunked {
                body.append(&mut rest);
            }
            break;
        }
        rest.extend_from_slice(&buf[..n]);
    }
    let message = if is_sse {
        sse_message(&body, want_id)
    } else {
        serde_json::from_slice(&body).ok()
    };
    Reply {
        status,
        headers,
        message,
    }
}

fn sse_message(body: &[u8], want_id: Option<&Value>) -> Option<Value> {
    let text = String::from_utf8_lossy(body).replace("\r\n", "\n");
    // 끝난 이벤트(빈 줄로 끝남)만 본다.
    let complete = &text[..text.rfind("\n\n")? + 2];
    complete.split("\n\n").find_map(|event| {
        let data: Vec<&str> = event
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim_start)
            .collect();
        let message: Value = serde_json::from_str(&data.join("\n")).ok()?;
        (want_id.is_none() || message.get("id") == want_id).then_some(message)
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn initialize(client: &mut Client) -> Value {
    let reply = client.post(
        "/mcp",
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "wz-test", "version": "0" }
        }}),
    );
    assert_eq!(reply.status, 200, "initialize");
    client.session = reply.headers.get("mcp-session-id").cloned();
    assert!(client.session.is_some(), "세션 id 가 없다");
    let notified = client.post(
        "/mcp",
        &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    );
    assert!(
        notified.status == 202 || notified.status == 200,
        "initialized: {}",
        notified.status
    );
    reply.message.unwrap()
}

fn tool_text(result: &Value) -> String {
    result["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn http_session_matches_golden_and_rejects_strangers() {
    let dir = tempfile::tempdir().unwrap();
    let data = data_root(dir.path());
    let config = write_config(dir.path(), &data, "127.0.0.1:0");
    let mut daemon = Daemon::start(dir.path(), &config);
    let url = daemon.mcp_url();
    let addr = url
        .strip_prefix("http://")
        .and_then(|u| u.strip_suffix("/mcp"))
        .unwrap()
        .to_owned();
    let token = std::fs::read_to_string(dir.path().join("mcp-token"))
        .unwrap()
        .trim()
        .to_owned();
    assert_eq!(token.len(), 64, "새로 만든 토큰");

    // 사람이 읽는 상태에도 주소와 tailscale serve 명령이 보인다(#186).
    let human = daemon.wz(&["daemon", "status"]);
    let human = String::from_utf8_lossy(&human.stdout);
    assert!(human.contains(&format!("MCP HTTP: {url}")), "{human}");
    let target = url.strip_suffix("/mcp").unwrap();
    // 명령 줄은 그대로 복사해 셸에 붙일 수 있게 대상 주소로 끝난다.
    let command = format!("tailscale serve --bg {target}");
    assert!(human.lines().any(|line| line.trim() == command), "{human}");

    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": { "name": "wz-test", "version": "0" } } });
    let client = |token: Option<&str>, host: &str| Client {
        addr: addr.clone(),
        token: token.map(str::to_owned),
        host: host.to_owned(),
        session: None,
    };

    // 토큰 없음·틀림은 401, 다른 경로는 404.
    assert_eq!(client(None, "127.0.0.1").post("/mcp", &init).status, 401);
    let wrong = "0".repeat(64);
    assert_eq!(
        client(Some(&wrong), "127.0.0.1").post("/mcp", &init).status,
        401
    );
    assert_eq!(
        client(Some(&token), "127.0.0.1")
            .post("/other", &init)
            .status,
        404
    );
    // 모르는 Host(DNS 리바인딩)는 거부, 설정한 tailnet 이름은 받는다.
    let evil = client(Some(&token), "evil.example").post("/mcp", &init);
    assert!(
        (400..500).contains(&evil.status),
        "모르는 Host: {}",
        evil.status
    );
    let mut tailnet = client(Some(&token), TAILNET_HOST);
    initialize(&mut tailnet);

    // CLI 가 먼저 연 아카이브를 HTTP 가 다시 쓴다(#184 캐시 공유를 HTTP 까지).
    let cli = daemon.wz(&[
        "--daemon",
        "require",
        "call",
        "node.get",
        "--input",
        &json!({ "root": data, "path": "Item/01000000.img", "depth": 1 }).to_string(),
    ]);
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let engine = |daemon: &Daemon| {
        let out = daemon.wz(&["daemon", "status", "--json"]);
        let status: Value = serde_json::from_slice(&out.stdout).unwrap();
        status["stats"]["engine"].clone()
    };
    let after_cli = engine(&daemon);

    // 골든 세션. 도구 목록은 stdio 골든에서 `required` 의 `root` 를 뺀 것과 같아야 한다
    // (HTTP 는 기본 데이터 루트를 주므로). 목록을 두 곳에 두지 않는다.
    let mut c = client(Some(&token), "127.0.0.1");
    let mut session = vec![initialize(&mut c)];
    let tools = c.call(2, "tools/list", json!({}));
    assert!(
        tools["result"] == expected_http_tools(),
        "HTTP 도구 목록이 stdio 골든(root 선택)과 다르다"
    );
    session.push(c.call(
        3,
        "tools/call",
        json!({ "name": "wz_node_list", "arguments": {} }),
    ));
    session.push(c.call(
        4,
        "tools/call",
        json!({ "name": "wz_node_get", "arguments": { "path": "Item/01000000.img", "depth": 2 } }),
    ));
    let after_http = engine(&daemon);
    assert_eq!(
        after_http["archive_misses"], after_cli["archive_misses"],
        "HTTP 가 아카이브를 새로 열었다: {after_cli} → {after_http}"
    );
    assert!(
        after_http["archive_hits"].as_u64() > after_cli["archive_hits"].as_u64(),
        "{after_cli} → {after_http}"
    );
    let actual = Value::Array(session);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../golden/mcp_http_session.json");
    let text = serde_json::to_string_pretty(&actual).unwrap() + "\n";
    if std::env::var_os("WZ_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &text).unwrap();
    } else {
        let expected = std::fs::read_to_string(&path)
            .expect("golden/mcp_http_session.json 이 없다. WZ_UPDATE_GOLDEN=1 로 만든다")
            .replace("\r\n", "\n");
        assert_eq!(
            text, expected,
            "MCP HTTP 세션이 골든과 다르다. 의도한 변경이면 WZ_UPDATE_GOLDEN=1 로 갱신"
        );
    }

    // 256 KiB 를 넘는 PNG 는 파일 산출물이 되고, 같은 클라이언트가 그 링크를 읽는다.
    assert_file_artifact_round_trip(&c);

    // data_roots 밖 경로는 도구 오류다(root·path·old/new 모두).
    let outside = dir.path().join("Outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("x.wz"), corpus_builder::strings_pkg1()).unwrap();
    let cases = [
        json!({ "name": "wz_node_list", "arguments": { "root": outside } }),
        json!({ "name": "wz_node_list", "arguments": { "root": data.join("..").join("Outside") } }),
        json!({ "name": "wz_archive_detect", "arguments": { "path": outside.join("x.wz") } }),
        json!({ "name": "wz_archive_diff", "arguments": {
            "old": data.join("String").join("String_000.wz"), "new": outside.join("x.wz") } }),
    ];
    for (i, case) in cases.iter().enumerate() {
        let result = c.call(10 + i as u64, "tools/call", case.clone());
        assert_eq!(result["result"]["isError"], json!(true), "{case}: {result}");
        assert!(
            tool_text(&result).contains("data_roots"),
            "{case}: {result}"
        );
    }
    // 안쪽 경로는 그대로 된다.
    let inside = c.call(
        20,
        "tools/call",
        json!({ "name": "wz_archive_detect", "arguments": {
            "path": data.join("Item").join("Item_000.wz") } }),
    );
    assert_eq!(inside["result"]["isError"], json!(false), "{inside}");

    // 도구 호출은 데몬 엔진을 쓴다: 위에서 연 아카이브가 데몬 통계에 보인다.
    let status = daemon.wz(&["daemon", "status", "--json"]);
    let status: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert!(
        status["stats"]["engine"]["open_archives"].as_u64().unwrap() >= 1,
        "{status}"
    );
    drop(c);
    drop(tailnet);
    daemon.stop_gracefully();
}

/// 256 KiB 를 넘는 PNG 를 만들어 파일 산출물이 되는지 보고, 같은 세션에서 그 `wz://artifact` 링크를
/// `resources/read` 로 읽어 받은 바이트의 길이·sha256 이 도구 결과와 같은지 확인한다.
fn assert_file_artifact_round_trip(c: &Client) {
    let png = c.call(
        5,
        "tools/call",
        json!({ "name": "wz_canvas_export_png", "arguments": { "path": "Mob/big.img/canvas" } }),
    );
    assert_eq!(png["result"]["isError"], json!(false), "{png}");
    let artifact = png["result"]["structuredContent"]["png"].clone();
    assert_eq!(artifact["location"]["kind"], "file", "{artifact}");
    let link = png["result"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "resource_link")
        .unwrap_or_else(|| panic!("산출물 링크가 없다: {png}"));
    let uri = link["uri"].as_str().unwrap();
    assert_eq!(
        uri,
        format!("wz://artifact/{}", artifact["sha256"].as_str().unwrap())
    );
    let read = c.call(6, "resources/read", json!({ "uri": uri }));
    let contents = &read["result"]["contents"][0];
    assert_eq!(contents["mimeType"], "image/png", "{read}");
    // 받은 바이트의 길이·sha256 이 도구 결과와 같은지 wz-app 의 검사로 본다.
    let fetched = json!({
        "sha256": artifact["sha256"],
        "bytes_len": artifact["bytes_len"],
        "location": { "kind": "inline", "base64": contents["blob"] },
    });
    let bytes = wz_app::read_artifact(&fetched).unwrap();
    assert!(bytes.len() > 256 * 1024, "{}", bytes.len());
    assert!(bytes.starts_with(b"\x89PNG"));
}

/// stdio 골든의 도구 목록에서 `root` 를 필수에서 뺀 것(HTTP 는 기본 데이터 루트가 있다).
fn expected_http_tools() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../golden/mcp_session.json");
    let stdio: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut result = stdio
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == 2)
        .unwrap()["result"]
        .clone();
    for tool in result["tools"].as_array_mut().unwrap() {
        let schema = &mut tool["inputSchema"];
        let takes_root = schema["properties"].get("root").is_some();
        // `schema["required"]` 로 쓰면 없는 키가 null 로 생긴다.
        let required = schema.get_mut("required").and_then(Value::as_array_mut);
        if let (true, Some(required)) = (takes_root, required) {
            required.retain(|r| r != "root");
        }
    }
    result
}

/// 루프백 밖 주소·빈 data_roots 는 데몬을 띄우지 않고 무엇이 틀렸는지 알린다.
#[test]
fn non_loopback_listen_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let data = data_root(dir.path());
    for listen in ["0.0.0.0:0", "[::]:0"] {
        let config = write_config(dir.path(), &data, listen);
        let out = Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(["daemon", "run", "--idle-exit", "5"])
            .env("WZ_DAEMON_SOCKET", socket_name(dir.path()))
            .env("WZ_DAEMON_CONFIG", &config)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{listen}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("루프백"), "{listen}: {stderr}");
    }
    let config = dir.path().join("empty.toml");
    std::fs::write(&config, "[mcp_http]\nenabled = true\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["daemon", "config"])
        .env("WZ_DAEMON_CONFIG", &config)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("data_roots"));
}

/// 연산을 부르지 않는 MCP 요청(`tools/list`)만 계속해도 데몬의 유휴 종료가 미뤄지고, 멈추면
/// 유휴 종료한다(#198).
#[test]
fn listing_tools_keeps_the_daemon_from_idle_exit() {
    let dir = tempfile::tempdir().unwrap();
    let data = data_root(dir.path());
    let config = write_config(dir.path(), &data, "127.0.0.1:0");
    let mut daemon = Daemon::start_idle(dir.path(), &config, 2);
    let url = daemon.mcp_url();
    let addr = url
        .strip_prefix("http://")
        .and_then(|u| u.strip_suffix("/mcp"))
        .unwrap()
        .to_owned();
    let token = std::fs::read_to_string(dir.path().join("mcp-token"))
        .unwrap()
        .trim()
        .to_owned();
    let mut c = Client {
        addr,
        token: Some(token),
        host: "127.0.0.1".into(),
        session: None,
    };
    initialize(&mut c);
    // 유휴 한도(2초)의 세 배 넘게 목록만 묻는다.
    let busy_until = Instant::now() + Duration::from_secs(7);
    let mut id = 100;
    while Instant::now() < busy_until {
        let list = c.call(id, "tools/list", json!({}));
        assert!(list["result"]["tools"].is_array(), "{list}");
        assert!(
            daemon.child.try_wait().unwrap().is_none(),
            "목록을 묻는 동안 데몬이 유휴 종료했다"
        );
        id += 1;
        std::thread::sleep(Duration::from_millis(300));
    }
    // 멈추면 유휴 종료한다.
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(status) = daemon.child.try_wait().unwrap() {
            assert!(status.success(), "데몬 종료 코드: {status}");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "요청을 멈춰도 유휴 종료하지 않았다"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}
