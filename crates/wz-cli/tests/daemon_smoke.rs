//! 데몬 차분(#60 `daemon-smoke`): 같은 `wz call` 을 `--daemon require` 와 `--daemon off` 로 돌려
//! 표준 출력과 종료 코드가 바이트 단위로 같은지 본다. CI 의 3 OS 테스트 잡에서 돈다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

use serde_json::json;

struct Daemon {
    socket: String,
    child: Child,
}

impl Daemon {
    fn start(dir: &Path) -> Self {
        // 테스트마다 따로 띄우도록 소켓 위치를 정한다.
        // 테스트가 동시에 돌므로 데몬마다 다른 파이프 이름을 쓴다(Windows 는 파이프가 기계 전체에 하나).
        let socket = if cfg!(windows) {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            format!(
                "wz-daemon-smoke-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            )
        } else {
            dir.join("sock").join("d.sock").display().to_string()
        };
        let child = Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(["daemon", "run", "--idle-exit", "120"])
            .env("WZ_DAEMON_SOCKET", &socket)
            .spawn()
            .unwrap();
        let daemon = Self { socket, child };
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if daemon.wz(&["daemon", "status"]).status.success() {
                return daemon;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("데몬이 20초 안에 뜨지 않았다");
    }

    fn wz(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(args)
            .env("WZ_DAEMON_SOCKET", &self.socket)
            .env_remove("WZ_DAEMON")
            .output()
            .unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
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
    data
}

#[test]
fn daemon_and_in_process_outputs_are_identical() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let artifacts = dir.path().join("artifacts");
    let artifacts_arg = artifacts.display().to_string();
    let item = root.join("Item").join("Item_000.wz");
    let string = root.join("String").join("String_000.wz");
    let daemon = Daemon::start(dir.path());

    let cases = [
        ("archive.detect", json!({ "path": item })),
        ("node.list", json!({ "root": root })),
        (
            "node.list",
            json!({ "root": root, "path": "Item", "limit": 2 }),
        ),
        (
            "node.get",
            json!({ "root": root, "path": "Item/01000000.img", "depth": 2 }),
        ),
        ("node.search", json!({ "root": root, "name": "icon" })),
        (
            "string.lookup",
            json!({ "root": root, "name_contains": "a" }),
        ),
        (
            "canvas.export_png",
            json!({ "root": root, "path": "Item/canvas.img" }),
        ),
        (
            "archive.diff",
            json!({ "old": item, "new": string, "limit": 5 }),
        ),
        // 오류도 같은 JSON·종료 코드여야 한다.
        ("node.get", json!({ "root": root, "path": "Item/없음.img" })),
        (
            "canvas.export_png",
            json!({ "root": root, "path": "Item/01000000.img/info" }),
        ),
        ("nope.op", json!({})),
    ];
    for (op, input) in cases {
        let input = input.to_string();
        let off = daemon.wz(&[
            "--daemon",
            "off",
            "call",
            op,
            "--input",
            &input,
            "--artifact-dir",
            &artifacts_arg,
        ]);
        // 두 번 불러 데몬 캐시를 탄 결과도 본다.
        for round in 0..2 {
            let on = daemon.wz(&[
                "--daemon",
                "require",
                "call",
                op,
                "--input",
                &input,
                "--artifact-dir",
                &artifacts_arg,
            ]);
            assert_eq!(
                on.status.code(),
                off.status.code(),
                "{op} {input} (round {round}): 종료 코드가 다르다\nstderr: {}",
                String::from_utf8_lossy(&on.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&on.stdout),
                String::from_utf8_lossy(&off.stdout),
                "{op} {input} (round {round}): 출력이 다르다"
            );
        }
    }

    // 상대 경로는 클라이언트 작업 디렉터리 기준이다(데몬의 작업 디렉터리가 아니다).
    let relative = [
        ("archive.detect", json!({ "path": "Item/Item_000.wz" })),
        ("node.list", json!({ "root": ".", "path": "Item" })),
        (
            "archive.diff",
            json!({ "old": "Item/Item_000.wz", "new": "String/String_000.wz", "limit": 3 }),
        ),
    ];
    for (op, input) in relative {
        let input = input.to_string();
        let run = |mode: &str| {
            Command::new(env!("CARGO_BIN_EXE_wz"))
                .args(["--daemon", mode, "call", op, "--input", &input])
                .current_dir(&root)
                .env("WZ_DAEMON_SOCKET", &daemon.socket)
                .env("TMPDIR", dir.path())
                .output()
                .unwrap()
        };
        let (off, on) = (run("off"), run("require"));
        assert_eq!(
            on.status.code(),
            Some(0),
            "{op} {input}: {}",
            String::from_utf8_lossy(&on.stdout)
        );
        assert_eq!(
            on.stdout, off.stdout,
            "{op} {input}: 상대 경로 결과가 다르다"
        );
    }

    let status = daemon.wz(&["daemon", "status", "--json"]);
    let report: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(report["running"], true);
    assert!(
        report["stats"]["engine"]["archive_hits"].as_u64().unwrap() > 0,
        "{report}"
    );
}

#[test]
fn require_without_daemon_exits_4_and_auto_falls_back() {
    let dir = tempfile::tempdir().unwrap();
    let socket = if cfg!(windows) {
        format!("wz-daemon-absent-{}", std::process::id())
    } else {
        dir.path().join("none").join("d.sock").display().to_string()
    };
    let run = |mode: &str| {
        Command::new(env!("CARGO_BIN_EXE_wz"))
            .args(["--daemon", mode, "call", "engine.stats"])
            .env("WZ_DAEMON_SOCKET", &socket)
            .output()
            .unwrap()
    };
    let required = run("require");
    assert_eq!(required.status.code(), Some(4));
    assert!(required.stdout.is_empty());
    let auto = run("auto");
    assert_eq!(auto.status.code(), Some(0));
    assert!(auto.stderr.is_empty(), "데몬이 없을 때 auto 는 조용하다");
}

/// `wz daemon stop` 은 잠금이 풀린 뒤에 끝나므로 바로 이어서 다시 띄울 수 있다.
#[test]
fn stop_then_start_again() {
    let dir = tempfile::tempdir().unwrap();
    let first = Daemon::start(dir.path());
    let stop = first.wz(&["daemon", "stop"]);
    assert!(
        stop.status.success(),
        "{}",
        String::from_utf8_lossy(&stop.stderr)
    );
    drop(first);
    let second = Daemon::start(dir.path());
    assert!(second.wz(&["daemon", "status"]).status.success());
}
