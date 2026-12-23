//! GUI 가 데몬을 띄우고 쓴 뒤 닫혀도 데몬이 남는다(#183 관문).
//!
//! GUI(`wz-gui`) 는 켜질 때 `wz_client::ensure_running` 으로 데몬에 붙거나 `wz daemon start` 로
//! 띄우고, 연산은 `wz_client::relay_op` 로 맡긴다. 이 시험은 GUI 와 같은 두 함수로 데몬을 띄워
//! 연산한 뒤 클라이언트를 버리고(GUI 닫기), `wz --daemon require call` 과 `wz --daemon require mcp`
//! 가 그 데몬으로 성공하는지 본다. CI 의 3 OS 테스트 잡에서 돈다.
//!
//! 소켓 위치는 이 프로세스의 환경 변수로 정하므로 이 파일에는 시험을 하나만 둔다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::{Command, Output};
use std::sync::atomic::AtomicBool;

use serde_json::json;

fn wz(socket: &str, dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(args)
        .current_dir(dir)
        .env("WZ_DAEMON_SOCKET", socket)
        .env_remove("WZ_DAEMON")
        .output()
        .unwrap()
}

/// 시험이 끝나면(실패해도) 데몬을 멈춘다.
struct StopOnDrop<'a> {
    socket: &'a str,
    dir: &'a Path,
}

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        let _ = wz(self.socket, self.dir, &["daemon", "stop"]);
    }
}

#[test]
fn daemon_started_by_the_gui_outlives_it() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data").join("Item");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("Item_000.wz"), corpus_builder::props_pkg1()).unwrap();
    let root = dir.path().join("Data");
    let socket = if cfg!(windows) {
        format!("wz-gui-daemon-{}", std::process::id())
    } else {
        dir.path().join("sock").join("d.sock").display().to_string()
    };
    // 이 프로세스(=GUI 역할)와 그것이 띄우는 `wz daemon start` 가 같은 소켓을 쓴다. 시험이 하나라
    // 다른 스레드가 환경을 읽는 중에 바꾸는 일이 없다.
    std::env::set_var("WZ_DAEMON_SOCKET", &socket);
    std::env::remove_var("WZ_DAEMON");
    let _stop = StopOnDrop {
        socket: &socket,
        dir: dir.path(),
    };

    // GUI 가 켜진다: 데몬이 없으므로 띄운다.
    assert!(matches!(
        wz_client::connect(),
        Err(wz_client::Unavailable::NotRunning)
    ));
    let info = wz_client::ensure_running(Path::new(env!("CARGO_BIN_EXE_wz"))).unwrap();
    // 이미 떠 있으면 새로 띄우지 않는다.
    assert_eq!(
        wz_client::ensure_running(Path::new(env!("CARGO_BIN_EXE_wz")))
            .unwrap()
            .pid,
        info.pid
    );

    // GUI 워커가 트리 목록과 PNG 를 데몬에 맡긴다.
    let artifacts = dir.path().join("gui-artifacts");
    let relay = |op: &str, input: serde_json::Value| match wz_client::relay_op(
        wz_client::Mode::Auto,
        op,
        &input,
        &artifacts,
        &AtomicBool::new(false),
    ) {
        wz_client::Relayed::Done(result) => result.unwrap(),
        other => panic!("데몬이 답하지 않았다: {other:?}"),
    };
    let listed = relay("node.list", json!({ "root": root, "path": "Item" }));
    assert!(listed["total"].as_u64().unwrap() > 0, "{listed}");
    let png = relay(
        "canvas.export_png",
        json!({ "root": root, "path": "Item/canvas.img" }),
    );
    let bytes = wz_app::read_artifact(&png["png"]).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");

    // GUI 를 닫는다: 클라이언트 쪽에 남는 것이 없다. 데몬은 그대로다.
    let call = wz(
        &socket,
        dir.path(),
        &[
            "--daemon",
            "require",
            "call",
            "node.list",
            "--input",
            &json!({ "root": "Data", "path": "Item" }).to_string(),
        ],
    );
    assert!(
        call.status.success(),
        "{}",
        String::from_utf8_lossy(&call.stderr)
    );
    let from_cli: serde_json::Value = serde_json::from_slice(&call.stdout).unwrap();
    assert_eq!(from_cli["total"], listed["total"]);

    // 에이전트(`wz mcp`)도 같은 데몬으로 답한다.
    let mcp = mcp_list(&socket, dir.path());
    assert_eq!(mcp["result"]["isError"], false, "{mcp}");

    // 같은 데몬이다(GUI 가 띄운 pid). GUI·CLI·MCP 가 같은 아카이브를 네 번 열었지만 데몬은
    // 한 번만 열고 나머지는 캐시에서 썼다(#184).
    let status = wz(&socket, dir.path(), &["daemon", "status", "--json"]);
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["hello"]["pid"], info.pid);
    let engine = &status["stats"]["engine"];
    assert_eq!(engine["archive_misses"], 1, "{status}");
    assert!(engine["archive_hits"].as_u64().unwrap() >= 3, "{status}");
    assert_eq!(engine["open_archives"], 1, "{status}");
    let human = wz(&socket, dir.path(), &["daemon", "status"]);
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.contains("새로 연 횟수 1"), "{human}");
}

/// `wz --daemon require mcp` 로 `wz_node_list` 하나를 부른 응답.
fn mcp_list(socket: &str, dir: &Path) -> serde_json::Value {
    use std::io::{BufRead, BufReader, Write};
    let mut child = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["--daemon", "require", "mcp", "--artifact-dir", "artifacts"])
        .current_dir(dir)
        .env("WZ_DAEMON_SOCKET", socket)
        .env_remove("WZ_DAEMON")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let requests = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "wz-test", "version": "0" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "wz_node_list", "arguments": { "root": "Data", "path": "Item" } } }),
    ];
    let mut answer = None;
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let Some(id) = request.get("id") else {
            continue;
        };
        loop {
            let message: serde_json::Value =
                serde_json::from_str(&lines.next().expect("응답 없이 끝났다").unwrap()).unwrap();
            if message.get("id") == Some(id) {
                answer = Some(message);
                break;
            }
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    answer.unwrap()
}
