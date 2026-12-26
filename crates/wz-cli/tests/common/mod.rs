//! 여러 통합 시험이 함께 쓰는 도우미(시험 전용). 각 시험 파일은 `mod common;` 으로 쓴다.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// 프로세스 하나(명령 하나, MCP 세션 하나)가 끝나야 하는 한도. 응답하지 않는 데몬 때문에 CI 잡 전체의
/// 제한까지 멈춰 있지 않고, 어느 단계였는지 남기고 실패한다.
pub const STEP_LIMIT: Duration = Duration::from_secs(120);

/// 정리에 쓰는 `daemon stop` 의 한도.
const STOP_LIMIT: Duration = Duration::from_secs(20);

/// `command` 의 출력을 모은다. `limit` 안에 끝나지 않으면 자식을 죽이고 회수한 뒤 `step` 이 든 오류를
/// 돌려준다.
pub fn output_within(step: &str, command: &mut Command, limit: Duration) -> Result<Output, String> {
    let deadline = Instant::now() + limit;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("{step}: {err}"))?;
    let stdout = read_in_background(child.stdout.take().unwrap());
    let stderr = read_in_background(child.stderr.take().unwrap());
    let status = wait_until(step, &mut child, deadline)?;
    // 손자 프로세스가 파이프를 물려받아 쥐고 있을 수 있어 읽기도 같은 마감까지만 기다린다.
    let collect = |from: Receiver<Vec<u8>>| {
        from.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| format!("{step}: 끝났지만 출력이 닫히지 않는다"))
    };
    Ok(Output {
        status,
        stdout: collect(stdout)?,
        stderr: collect(stderr)?,
    })
}

fn read_in_background(mut from: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        let _ = send.send(bytes);
    });
    receive
}

/// `child` 가 끝나기를 `deadline` 까지 기다린다. 넘으면 죽이고 회수한다.
fn wait_until(step: &str, child: &mut Child, deadline: Instant) -> Result<ExitStatus, String> {
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{step}: 제한 시간 안에 끝나지 않아 멈췄다"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `wz --daemon <mode> mcp` 를 `dir` 에서 띄워(산출물은 `dir/artifacts`) `initialize` 뒤 `calls` 를
/// 보내고, id 가 있는 요청의 응답을 차례로 모은다(`initialize` 응답은 빼고). `socket` 은 데몬
/// 소켓(`WZ_DAEMON_SOCKET`). 세션 전체가 [`STEP_LIMIT`] 안에 끝나야 한다.
pub fn mcp_stdio_session(socket: &str, mode: &str, dir: &Path, calls: &[Value]) -> Vec<Value> {
    let deadline = Instant::now() + STEP_LIMIT;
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
    let (send, lines) = mpsc::channel();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    std::thread::spawn(move || stdout.lines().try_for_each(|line| send.send(line)));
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
            let left = deadline.saturating_duration_since(Instant::now());
            let line = lines.recv_timeout(left).unwrap_or_else(|err| {
                let _ = child.kill();
                let _ = child.wait();
                panic!("wz mcp: 요청 {id} 의 응답이 없다({err}): {request}")
            });
            let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
            if message.get("id") == Some(id) {
                if id != 1 {
                    responses.push(message);
                }
                break;
            }
        }
    }
    drop(stdin);
    let status = wait_until("wz mcp 끝내기", &mut child, deadline);
    assert!(status.unwrap_or_else(|err| panic!("{err}")).success());
    responses
}

/// 데몬 소켓 `socket` 을 쓰는 `wz <args>` 를 `dir` 에서 돌린다. [`STEP_LIMIT`] 을 넘으면 실패한다.
pub fn wz(socket: &str, dir: &Path, args: &[&str]) -> Output {
    wz_within(socket, dir, args, STEP_LIMIT).unwrap_or_else(|err| panic!("{err}"))
}

fn wz_within(socket: &str, dir: &Path, args: &[&str], limit: Duration) -> Result<Output, String> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wz"));
    command
        .args(args)
        .current_dir(dir)
        .env("WZ_DAEMON_SOCKET", socket)
        .env_remove("WZ_DAEMON");
    output_within(&format!("wz {}", args.join(" ")), &mut command, limit)
}

/// 시험이 끝나면(실패해도) 데몬을 멈춘다.
pub struct StopOnDrop<'a> {
    pub socket: &'a str,
    pub dir: &'a Path,
}

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        if let Err(err) = wz_within(self.socket, self.dir, &["daemon", "stop"], STOP_LIMIT) {
            eprintln!("{err}");
        }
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
