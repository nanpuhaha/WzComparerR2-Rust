//! `wz mcp` 를 stdio 로 띄워 `initialize` → `tools/list` → `tools/call` 을 한 번 주고받고
//! `golden/mcp_session.json` 과 비교한다(이슈 #59). `WZ_UPDATE_GOLDEN=1` 이면 다시 만든다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn initialize() -> [Value; 2] {
    [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "wz-test", "version": "0" }
        }}),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    ]
}

fn session() -> Value {
    let artifacts = std::env::temp_dir().join("wz-mcp-stdio-test");
    let mut requests = initialize().to_vec();
    requests.extend([
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "wz_engine_stats", "arguments": {} } }),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "wz_node_list", "arguments": { "root": "does/not/exist" } } }),
    ]);
    run(
        &[
            "mcp".as_ref(),
            "--artifact-dir".as_ref(),
            artifacts.as_os_str(),
        ],
        &requests,
    )
}

/// `wz` 를 띄워 요청을 하나씩 보내고, id 가 있는 요청의 응답을 순서대로 모은다.
fn run(args: &[&std::ffi::OsStr], requests: &[Value]) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wz"))
        // 떠 있는 데몬과 상관없이 프로세스 안에서 답한다(골든이 데몬에 따라 바뀌지 않게).
        .env("WZ_DAEMON", "off")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let mut lines = stdout.lines();
    let mut responses = Vec::new();
    // 요청마다 응답을 기다린다. 알림(id 없음)은 응답이 없다.
    for request in requests {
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

/// 리소스 읽기도 도구 호출과 같은 실행 경로를 탄다(#72 리뷰). 데이터 루트에 없는
/// 노드는 오류로, 엔진 통계는 JSON 으로 답한다.
#[test]
fn resource_reads_go_through_the_server() {
    let root = std::env::temp_dir().join("wz-mcp-stdio-empty-root");
    std::fs::create_dir_all(&root).unwrap();
    let artifacts = std::env::temp_dir().join("wz-mcp-stdio-test");
    let mut requests = initialize().to_vec();
    requests.extend([
        json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/read",
            "params": { "uri": "wz://node/Missing.wz/a.img" } }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/read",
            "params": { "uri": "wz://engine/stats" } }),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/read",
            "params": { "uri": format!("wz://artifact/{}", "0".repeat(64)) } }),
    ]);
    let responses = run(
        &[
            "mcp".as_ref(),
            "--data-root".as_ref(),
            root.as_os_str(),
            "--artifact-dir".as_ref(),
            artifacts.as_os_str(),
        ],
        &requests,
    );
    let node = &responses[1];
    assert!(node.get("error").is_some(), "없는 노드는 오류: {node}");
    let stats = &responses[2]["result"]["contents"][0];
    assert_eq!(stats["mimeType"], "application/json", "{stats}");
    let artifact = &responses[3];
    assert!(
        artifact.get("error").is_some(),
        "없는 산출물은 오류: {artifact}"
    );
}
