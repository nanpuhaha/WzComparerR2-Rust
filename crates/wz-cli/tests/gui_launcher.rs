//! `wz gui` 는 GUI 실행 파일을 찾아 인자를 넘겨 띄운다(#62). 여기서는 `WZ_GUI` 로 `wz` 자신을
//! GUI 자리에 넣어, 인자 전달과 `--wait` 종료 코드를 OS 마다 같은 방법으로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

fn wz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wz"))
}

#[test]
fn wait_passes_arguments_and_exit_code_through() {
    let out = wz()
        .env("WZ_GUI", env!("CARGO_BIN_EXE_wz"))
        .args(["gui", "--wait", "--", "version"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.stdout.is_empty());

    // GUI 자리의 프로그램이 실패하면 그 종료 코드(clap 사용 오류는 2)로 끝난다.
    let out = wz()
        .env("WZ_GUI", env!("CARGO_BIN_EXE_wz"))
        .args(["gui", "--wait", "--", "no-such-command"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn missing_gui_is_a_clear_error() {
    let dir = tempfile::tempdir().unwrap();
    let out = wz()
        .env("WZ_GUI", dir.path().join("nope"))
        .args(["gui"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("WZ_GUI"), "{stderr}");
}

/// `wz --daemon off gui` 는 GUI 자식에게 `WZ_DAEMON=off` 를 넘긴다(#192). 여기서는 GUI 자리의
/// `wz` 가 물려받은 `WZ_DAEMON=require` 를 무시하고 프로세스 안에서 답하는지로 본다(없는 소켓이라
/// require 이면 종료 코드 4). 옵션을 생략하면 물려받은 값 그대로다.
#[test]
fn explicit_daemon_off_reaches_the_gui() {
    let dir = tempfile::tempdir().unwrap();
    let socket = if cfg!(windows) {
        format!("wz-gui-launcher-{}", std::process::id())
    } else {
        dir.path().join("none.sock").display().to_string()
    };
    let run = |extra: &[&str]| {
        wz().env("WZ_GUI", env!("CARGO_BIN_EXE_wz"))
            .env("WZ_DAEMON", "require")
            .env("WZ_DAEMON_SOCKET", &socket)
            .args(extra)
            .args(["gui", "--wait", "--", "call", "engine.stats"])
            .output()
            .unwrap()
    };
    let off = run(&["--daemon", "off"]);
    assert!(
        off.status.success(),
        "{}",
        String::from_utf8_lossy(&off.stderr)
    );
    let inherited = run(&[]);
    assert_eq!(
        inherited.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&inherited.stderr)
    );
}
