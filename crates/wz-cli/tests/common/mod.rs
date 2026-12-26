//! 여러 통합 시험이 함께 쓰는 도우미(시험 전용). 각 시험 파일은 `mod common;` 으로 쓴다.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};

/// `wz --daemon <mode> mcp` 를 `dir` 에서 띄워(산출물은 `dir/artifacts`) `initialize` 뒤 `calls` 를
/// 보내고, id 가 있는 요청의 응답을 차례로 모은다(`initialize` 응답은 빼고). `socket` 은 데몬
/// 소켓(`WZ_DAEMON_SOCKET`).
pub fn mcp_stdio_session(socket: &str, mode: &str, dir: &Path, calls: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["--daemon", mode, "mcp", "--artifact-dir", "artifacts"])
        .current_dir(dir)
        .env("WZ_DAEMON_SOCKET", socket)
        .env_remove("WZ_DAEMON")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut requests = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "wz-test", "version": "0" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    ];
    requests.extend_from_slice(calls);
    let mut responses = Vec::new();
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let Some(id) = request.get("id") else {
            continue;
        };
        loop {
            let message: Value =
                serde_json::from_str(&lines.next().expect("응답 없이 끝났다").unwrap()).unwrap();
            if message.get("id") == Some(id) {
                if id != 1 {
                    responses.push(message);
                }
                break;
            }
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    responses
}

/// 데몬 소켓 `socket` 을 쓰는 `wz <args>` 를 `dir` 에서 돌린다.
pub fn wz(socket: &str, dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(args)
        .current_dir(dir)
        .env("WZ_DAEMON_SOCKET", socket)
        .env_remove("WZ_DAEMON")
        .output()
        .unwrap()
}

/// 시험이 끝나면(실패해도) 데몬을 멈춘다.
pub struct StopOnDrop<'a> {
    pub socket: &'a str,
    pub dir: &'a Path,
}

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        let _ = wz(self.socket, self.dir, &["daemon", "stop"]);
    }
}

/// `wz --daemon require mcp` 로 `Data` 의 `Item` 에 `wz_node_list` 하나를 부른 응답.
pub fn mcp_node_list(socket: &str, dir: &Path) -> Value {
    let call = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "wz_node_list", "arguments": { "root": "Data", "path": "Item" } } });
    mcp_stdio_session(socket, "require", dir, &[call])
        .pop()
        .unwrap()
}
