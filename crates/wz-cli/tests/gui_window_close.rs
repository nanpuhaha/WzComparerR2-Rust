//! 실제 `wz-gui` 창을 닫아도 GUI 가 띄운 데몬이 남아 CLI·MCP 가 쓴다(#195).
//!
//! `gui_daemon.rs` 는 GUI 와 같은 함수를 부를 뿐 창을 띄우지 않는다. 이 시험은 빌드한 `wz-gui` 를
//! `wz gui` 로 띄우고, 창의 X 를 누른 것과 같은 닫기 요청을 운영체제로 보내 정상 종료시킨 뒤 같은
//! pid 의 데몬이 답하는지 본다. 게임 데이터는 쓰지 않는다.
//!
//! 화면과 GUI 빌드가 필요해 보통은 건너뛴다. 돌리는 법(CI 는 `test (windows-latest)` 에서 돌린다):
//!
//! ```text
//! cargo build --manifest-path crates/wz-gui/Cargo.toml
//! WZ_GUI=<wz-gui 실행 파일> cargo test -p wz-cli --test gui_window_close -- --ignored
//! ```
//!
//! Linux 는 창 관리자와 `wmctrl` 이 있어야 한다. macOS 는 다른 앱의 창을 닫는 데 손쉬운 사용 권한이
//! 필요해 다루지 않는다.

#![cfg(any(windows, target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use common::{wz, StopOnDrop};
use serde_json::{json, Value};

/// 창이 뜨거나 닫히기를 기다리는 한도. 소프트웨어 렌더러를 쓰는 CI 의 첫 실행은 느리다.
const PATIENCE: Duration = Duration::from_secs(90);

/// 실패한 시험의 GUI 를 끝내는 명령의 한도.
const KILL_LIMIT: Duration = Duration::from_secs(20);

#[test]
#[ignore = "화면과 빌드한 wz-gui(WZ_GUI)가 필요하다"]
fn closing_the_window_leaves_the_daemon_for_cli_and_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data").join("Item");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("Item_000.wz"), corpus_builder::props_pkg1()).unwrap();
    // 이 컴퓨터의 `daemon.toml`(MCP HTTP 포트 등)을 따르지 않게 빈 설정을 준다.
    let config = dir.path().join("daemon.toml");
    std::fs::write(&config, "").unwrap();
    let socket = socket(dir.path(), "wz-gui-window");
    let _stop = StopOnDrop {
        socket: &socket,
        dir: dir.path(),
    };
    assert_eq!(daemon_pid(&socket, dir.path()), None);

    // 사용자가 GUI 를 켠다: 데몬이 없으므로 GUI 가 띄운다.
    let mut launch = gui_command(dir.path());
    launch
        .env("WZ_DAEMON_SOCKET", &socket)
        .env("WZ_DAEMON_CONFIG", &config)
        .env_remove("WZ_DAEMON");
    let mut gui = Gui::open(&mut launch);
    let pid = wait_for("GUI 가 데몬을 띄우기", || {
        gui.assert_running();
        daemon_pid(&socket, dir.path())
    });

    // 창을 닫는다.
    let status = gui.close();
    assert!(
        status.success(),
        "GUI 가 정상으로 끝나지 않았다: {status:?}"
    );

    // 데몬을 다시 띄우지 않고 그대로 CLI 와 에이전트(MCP)가 쓴다.
    assert_eq!(daemon_pid(&socket, dir.path()), Some(pid));
    let input = json!({ "root": "Data", "path": "Item" }).to_string();
    let call = wz(
        &socket,
        dir.path(),
        &[
            "--daemon",
            "require",
            "call",
            "node.list",
            "--input",
            &input,
        ],
    );
    assert!(
        call.status.success(),
        "{}",
        String::from_utf8_lossy(&call.stderr)
    );
    let listed: Value = serde_json::from_slice(&call.stdout).unwrap();
    assert!(listed["total"].as_u64().unwrap() > 0, "{listed}");
    let mcp = common::mcp_node_list(&socket, dir.path());
    assert_eq!(mcp["result"]["isError"], false, "{mcp}");
    assert_eq!(daemon_pid(&socket, dir.path()), Some(pid));
}

/// 시험이 GUI 의 pid 를 찾기 전에 실패해도 `wz-gui` 가 남지 않는다.
#[test]
#[ignore = "화면과 빌드한 wz-gui(WZ_GUI)가 필요하다"]
fn a_failed_test_leaves_no_gui_even_before_its_pid_is_known() {
    dropped_gui_exits(|gui| gui.pid = 0);
}

/// 자손까지 끝내는 명령이 실패하면 아는 GUI pid 로 직접 끝낸다.
#[test]
#[ignore = "화면과 빌드한 wz-gui(WZ_GUI)가 필요하다"]
fn a_failed_tree_kill_falls_back_to_the_gui_pid() {
    // 두 OS 모두 이 pid 를 쓰지 않는다.
    let nobody = i32::MAX.unsigned_abs();
    assert!(desktop::kill_tree(nobody).is_err());
    dropped_gui_exits(|gui| gui.tree = nobody);
}

/// GUI 를 띄워 `break_it` 으로 정리 정보를 망가뜨린 뒤 버리고, `wz-gui` 가 끝나는지 본다.
fn dropped_gui_exits(break_it: impl FnOnce(&mut Gui)) {
    let dir = tempfile::tempdir().unwrap();
    let mut launch = gui_command(dir.path());
    launch.env("WZ_DAEMON", "off");
    let mut gui = Gui::open(&mut launch);
    let pid = gui.pid;
    assert!(desktop::is_running(pid));
    break_it(&mut gui);
    drop(gui);
    wait_for("남은 GUI 가 끝나기", || {
        (!desktop::is_running(pid)).then_some(())
    });
}

/// 끝나지 않는 단계는 마감에 이름을 남기고 멈춘다. 끝나지 않는 프로세스로 앞에서 도는 데몬을 쓴다.
#[test]
fn a_step_past_its_deadline_is_named_and_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let socket = socket(dir.path(), "wz-step-limit");
    let config = dir.path().join("daemon.toml");
    std::fs::write(&config, "").unwrap();
    let mut endless = Command::new(env!("CARGO_BIN_EXE_wz"));
    endless
        .args(["daemon", "run"])
        .env("WZ_DAEMON_SOCKET", &socket)
        .env("WZ_DAEMON_CONFIG", &config);
    let err = common::output_within("끝나지 않는 단계", &mut endless, Duration::from_secs(2))
        .expect_err("앞에서 도는 데몬은 스스로 끝나지 않는다");
    assert!(err.contains("끝나지 않는 단계"), "{err}");
    assert_eq!(daemon_pid(&socket, dir.path()), None);
}

/// 이 시험만 쓰는 데몬 소켓.
fn socket(dir: &Path, name: &str) -> String {
    if cfg!(windows) {
        format!("{name}-{}", std::process::id())
    } else {
        dir.join("sock").join("d.sock").display().to_string()
    }
}

/// 떠 있는 데몬의 pid.
fn daemon_pid(socket: &str, dir: &Path) -> Option<u64> {
    let out = wz(socket, dir, &["daemon", "status", "--json"]);
    if !out.status.success() {
        return None;
    }
    let status: Value = serde_json::from_slice(&out.stdout).unwrap();
    status["hello"]["pid"].as_u64()
}

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(
            start.elapsed() < PATIENCE,
            "{what}: {PATIENCE:?} 안에 되지 않았다"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// `WZ_GUI` 의 `wz-gui` 를 띄우는 `wz gui --wait`. 정리할 때 자식까지 함께 끝낼 수 있게 띄운다.
fn gui_command(dir: &Path) -> Command {
    let exe = std::env::var_os("WZ_GUI").expect("WZ_GUI 로 wz-gui 실행 파일을 준다");
    let mut command = Command::new(env!("CARGO_BIN_EXE_wz"));
    command
        .args(["gui", "--wait"])
        .current_dir(dir)
        .env("WZ_GUI", std::fs::canonicalize(exe).unwrap());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command
}

/// `wz gui --wait` 와 그 자식 `wz-gui`. `--wait` 라 종료 코드가 GUI 의 것이다.
struct Gui {
    launcher: Child,
    /// 정리할 때 자손까지 끝낼 프로세스(실행기).
    tree: u32,
    pid: u32,
}

impl Gui {
    fn open(command: &mut Command) -> Self {
        // 여기서부터 실패하면 `Drop` 이 정리한다. 그때 `pid` 는 아직 모를 수 있다.
        let launcher = command.spawn().unwrap();
        let mut gui = Self {
            tree: launcher.id(),
            launcher,
            pid: 0,
        };
        gui.pid = wait_for("wz gui 가 wz-gui 를 띄우기", || {
            gui.assert_running();
            desktop::gui_child_of(gui.launcher.id())
        });
        gui
    }

    fn assert_running(&mut self) {
        if let Some(status) = self.launcher.try_wait().unwrap() {
            panic!("창을 닫기 전에 GUI 가 끝났다: {status:?}");
        }
    }

    /// 창이 뜨기를 기다려 닫기를 요청하고 GUI 가 끝나기를 기다린다.
    fn close(mut self) -> ExitStatus {
        wait_for("GUI 창에 닫기 요청", || {
            self.assert_running();
            desktop::request_close(self.pid).then_some(())
        });
        wait_for("창을 닫은 GUI 가 끝나기", || {
            self.launcher.try_wait().unwrap()
        })
    }
}

impl Drop for Gui {
    /// 시험이 도중에 실패해도 창을 남기지 않는다. GUI 의 pid 를 찾기 전일 수 있고 실행기만 죽이면
    /// GUI 는 살아남으므로, 실행기가 살아 있을 때 자식까지 한꺼번에 끝낸다. 패닉 중에도 불리니
    /// 여기서는 패닉하지 않는다.
    fn drop(&mut self) {
        if matches!(self.launcher.try_wait(), Ok(None)) {
            if let Err(err) = desktop::kill_tree(self.tree) {
                complain(&err);
                // 한꺼번에 끝내지 못했으면 아는 GUI 라도 직접 끝낸다.
                if self.pid != 0 {
                    if let Err(err) = desktop::kill(self.pid) {
                        complain(&err);
                    }
                }
            }
            let _ = self.launcher.kill();
            let _ = self.launcher.wait();
        }
    }
}

/// 정리용 명령을 돌린다. 패닉 중인 `Drop` 에서 부르므로 스레드를 만들지 않고 어떤 실패도 패닉 대신
/// 오류로 돌려준다. 0 이 아닌 종료 코드도 stderr 와 함께 오류다.
fn run_cleanup(command: &mut Command) -> Result<(), String> {
    let deadline = Instant::now() + KILL_LIMIT;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("{command:?}: {err}"))?;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            unfinished => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{command:?}: 끝나지 않아 멈췄다({unfinished:?})"));
            }
        }
    };
    if status.success() {
        return Ok(());
    }
    // 메시지는 OS 의 코드 페이지일 수 있어 바이트로 읽는다.
    let mut stderr = Vec::new();
    if let Some(mut from) = child.stderr.take() {
        let _ = from.read_to_end(&mut stderr);
    }
    let stderr = String::from_utf8_lossy(&stderr);
    Err(format!("{command:?}: {status}: {}", stderr.trim()))
}

/// `eprintln!` 과 달리 stderr 에 쓰지 못해도 패닉하지 않는다.
fn complain(message: &str) {
    let _ = writeln!(std::io::stderr(), "GUI 정리: {message}");
}

/// 창을 다루는 도구 하나를 돌린다.
fn run(command: &mut Command) -> Output {
    common::output_within(&format!("{command:?}"), command, PATIENCE)
        .unwrap_or_else(|err| panic!("{err}"))
}

#[cfg(target_os = "linux")]
mod desktop {
    use std::process::Command;

    use super::{run, run_cleanup};

    /// `parent` 가 띄운 프로세스(`wz gui --wait` 의 자식은 GUI 하나다). `wz` 는 명령을 주 스레드가
    /// 아닌 스레드에서 돌리므로 모든 스레드의 자식을 본다.
    pub fn gui_child_of(parent: u32) -> Option<u32> {
        let tasks = std::fs::read_dir(format!("/proc/{parent}/task")).ok()?;
        tasks.flatten().find_map(|task| {
            let children = std::fs::read_to_string(task.path().join("children")).ok()?;
            children.split_whitespace().next()?.parse().ok()
        })
    }

    /// `pid` 의 창을 찾아 창 관리자에 닫기를 부탁한다(`WM_DELETE_WINDOW`). 창이 아직 없으면 거짓.
    pub fn request_close(pid: u32) -> bool {
        let listed = run(Command::new("wmctrl").args(["-l", "-p"]));
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        // `<창 id> <데스크톱> <pid> <호스트> <제목>`
        let window = listed.lines().find_map(|line| {
            let mut columns = line.split_whitespace();
            let id = columns.next()?;
            (columns.nth(1)? == pid.to_string()).then_some(id)
        });
        window.is_some_and(|id| {
            run(Command::new("wmctrl").args(["-i", "-c", id]))
                .status
                .success()
        })
    }

    /// `gui_command` 가 만든 프로세스 그룹을 모두 끝낸다.
    pub fn kill_tree(launcher: u32) -> Result<(), String> {
        run_cleanup(Command::new("kill").args(["-KILL", "--", &format!("-{launcher}")]))
    }

    pub fn kill(pid: u32) -> Result<(), String> {
        run_cleanup(Command::new("kill").args(["-KILL", &pid.to_string()]))
    }

    pub fn is_running(pid: u32) -> bool {
        // 부모가 회수하지 않은 좀비는 끝난 것으로 본다.
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| !stat.contains(") Z "))
    }
}

#[cfg(windows)]
mod desktop {
    use std::process::Command;

    use super::{run, run_cleanup};

    fn powershell(script: &str) -> String {
        let out = run(Command::new("powershell").args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ]));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// `parent` 가 띄운 `wz-gui`.
    pub fn gui_child_of(parent: u32) -> Option<u32> {
        powershell(&format!(
            "(Get-CimInstance Win32_Process -Filter \"ParentProcessId={parent} AND Name='wz-gui.exe'\").ProcessId"
        ))
        .parse()
        .ok()
    }

    /// `pid` 의 주 창에 `WM_CLOSE`(X 단추와 같다)를 보낸다. 창이 아직 없으면 거짓.
    pub fn request_close(pid: u32) -> bool {
        powershell(&format!("(Get-Process -Id {pid}).CloseMainWindow()")) == "True"
    }

    /// 실행기와 그 자손을 모두 끝낸다.
    pub fn kill_tree(launcher: u32) -> Result<(), String> {
        run_cleanup(Command::new("taskkill").args(["/F", "/T", "/PID", &launcher.to_string()]))
    }

    pub fn kill(pid: u32) -> Result<(), String> {
        run_cleanup(Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]))
    }

    pub fn is_running(pid: u32) -> bool {
        powershell(&format!(
            "[bool](Get-Process -Id {pid} -ErrorAction SilentlyContinue)"
        )) == "True"
    }
}
