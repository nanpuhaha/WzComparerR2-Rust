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
