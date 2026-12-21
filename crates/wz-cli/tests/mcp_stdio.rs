//! `wz mcp` 를 stdio 로 띄워 `initialize` → `tools/list` → `tools/call` 을 한 번 주고받고
//! `golden/mcp_session.json` 과 비교한다(이슈 #59). `WZ_UPDATE_GOLDEN=1` 이면 다시 만든다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn session() -> Value {
    let artifacts = std::env::temp_dir().join("wz-mcp-stdio-test");
    let mut child = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["mcp", "--artifact-dir"])
        .arg(&artifacts)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let requests = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "wz-test", "version": "0" }
        }}),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "wz_engine_stats", "arguments": {} } }),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "wz_node_list", "arguments": { "root": "does/not/exist" } } }),
    ];
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let mut lines = stdout.lines();
    let mut responses = Vec::new();
    // 요청마다 응답을 기다린다. 알림(id 없음)은 응답이 없다.
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        if request.get("id").is_none() {
            continue;
        }
        loop {
            let line = lines.next().expect("응답 없이 끝났다").unwrap();
            let message: Value = serde_json::from_str(&line).unwrap();
            if message.get("id") == request.get("id") {
                responses.push(message);
                break;
            }
        }
    }
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success(), "{status}");
    Value::Array(responses)
}

#[test]
fn stdio_session_matches_golden() {
    let actual = session();
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../golden/mcp_session.json");
    let text = serde_json::to_string_pretty(&actual).unwrap() + "\n";
    if std::env::var_os("WZ_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .expect("golden/mcp_session.json 이 없다. WZ_UPDATE_GOLDEN=1 로 만든다")
        .replace("\r\n", "\n");
    assert_eq!(
        text, expected,
        "MCP 세션이 골든과 다르다. 의도한 변경이면 WZ_UPDATE_GOLDEN=1 로 갱신"
    );
}
