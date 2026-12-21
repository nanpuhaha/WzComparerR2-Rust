//! `wz daemon install|uninstall --print` 는 이 OS 의 등록 내용만 보여 주고 아무것도 바꾸지 않는다(#61).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

fn print(action: &str, home: &std::path::Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["daemon", action, "--print"])
        .env("HOME", home)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{action} --print 실패: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn print_shows_the_plan_and_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let install = print("install", home.path());
    let uninstall = print("uninstall", home.path());
    let exe = std::fs::canonicalize(env!("CARGO_BIN_EXE_wz")).unwrap();
    let exe_name = exe.file_name().unwrap().to_string_lossy().into_owned();
    assert!(install.contains(&exe_name), "{install}");
    if cfg!(target_os = "linux") {
        assert!(
            install.contains("ExecStart=") && install.contains("daemon run"),
            "{install}"
        );
        assert!(install.contains("systemctl --user enable --now wzcr.service"));
        assert!(uninstall.contains("systemctl --user disable --now wzcr.service"));
    } else if cfg!(target_os = "macos") {
        assert!(install.contains("<key>ProgramArguments</key>"), "{install}");
        assert!(install.contains("launchctl bootstrap gui/"));
        assert!(uninstall.contains("launchctl bootout gui/"));
    } else if cfg!(windows) {
        assert!(
            install.contains("schtasks /Create") && install.contains("daemon start"),
            "{install}"
        );
        assert!(uninstall.contains("schtasks /Delete"));
    }
    // 아무 파일도 만들지 않았다.
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}
