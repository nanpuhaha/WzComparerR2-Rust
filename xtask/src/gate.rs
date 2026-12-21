//! 머지 전 전체 검증 (`cargo xtask gate`).
//!
//! 완료의 정의는 이 명령의 통과다(`AGENTS.md`). CI(`ci.yml`)도 이 명령 하나를 돌린다.

use std::process::{Command, ExitCode};

use crate::arch;

/// GUI 는 워크스페이스 밖이다(ADR-0003). 자체 매니페스트로 따로 돈다.
const GUI_MANIFEST: &str = "crates/wz-gui/Cargo.toml";

pub(crate) fn run() -> ExitCode {
    println!("== wz gate ==");

    if arch::run() != ExitCode::SUCCESS {
        return fail("verify-arch");
    }

    for (name, step_args) in workspace_steps() {
        // rustdoc 출력 폴더 삭제 실패는 Windows 에서 일시적으로 난다.
        let attempts = if name == "doc" { 2 } else { 1 };
        if !(1..=attempts).any(|_| cargo(&step_args)) {
            return fail(name);
        }
    }

    if deny_available() {
        let root_deny = args(&["deny", "--color", "never", "check", "bans"]);
        let gui_deny = args(&[
            "deny",
            "--color",
            "never",
            "--manifest-path",
            GUI_MANIFEST,
            "--config",
            "crates/wz-gui/deny.toml",
            "check",
            "bans",
        ]);
        if !cargo(&root_deny) {
            return fail("cargo deny (workspace)");
        }
        if !cargo(&gui_deny) {
            return fail("cargo deny (wz-gui)");
        }
    } else {
        println!(
            "\n  참고: cargo-deny 가 없어 의존성 금지 규칙 검사를 건너뛴다.\n  \
             CI 의 crate-boundaries.yml 이 같은 검사를 돌린다(`cargo install cargo-deny`)."
        );
    }

    if std::env::var_os("WZ_GATE_SKIP_GUI").is_some() {
        println!("\n  참고: WZ_GATE_SKIP_GUI 가 있어 wz-gui 검사를 건너뛴다.");
    } else {
        for (name, step_args) in gui_steps() {
            if !cargo(&step_args) {
                return fail(name);
            }
        }
    }

    println!("\n== gate PASS ==");
    ExitCode::SUCCESS
}

fn workspace_steps() -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("fmt", args(&["fmt", "--all", "--check"])),
        (
            "clippy",
            args(&[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ]),
        ),
        (
            "lint-ratchet",
            args(&["run", "--package", "xtask", "--quiet", "--", "lint-ratchet"]),
        ),
        ("test", args(&["test", "--workspace"])),
        ("doc", args(&["doc", "--workspace", "--no-deps"])),
    ]
}

/// GUI 검사는 기존 CI 규칙을 그대로 옮겼다. Linux 러너에는 GPU 어댑터가 없어
/// `--no-default-features` 로 린트만 하고, 오프스크린 렌더 테스트는 WARP 가 있는
/// Windows 에서만 돈다.
fn gui_steps() -> Vec<(&'static str, Vec<String>)> {
    let mut steps = vec![(
        "wz-gui fmt",
        args(&["fmt", "--manifest-path", GUI_MANIFEST, "--all", "--check"]),
    )];

    if cfg!(target_os = "linux") {
        steps.push((
            "wz-gui clippy",
            args(&[
                "clippy",
                "--manifest-path",
                GUI_MANIFEST,
                "--no-default-features",
                "--",
                "-D",
                "warnings",
            ]),
        ));
    } else {
        steps.push((
            "wz-gui clippy",
            args(&[
                "clippy",
                "--manifest-path",
                GUI_MANIFEST,
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ]),
        ));
    }

    if cfg!(target_os = "windows") {
        steps.push((
            "wz-gui test",
            args(&["test", "--manifest-path", GUI_MANIFEST]),
        ));
    }

    steps
}

fn deny_available() -> bool {
    Command::new(cargo_bin())
        .args(["deny", "--version"])
        .output()
        .is_ok_and(|output| output.status.success())
}

fn cargo_bin() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned())
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn cargo(step_args: &[String]) -> bool {
    println!("\n$ cargo {}", step_args.join(" "));

    match Command::new(cargo_bin())
        .args(step_args)
        .current_dir(arch::repo_root())
        .status()
    {
        Ok(status) if status.success() => {
            println!("  PASS");
            true
        }
        Ok(status) => {
            eprintln!("  FAIL (exit {status})");
            false
        }
        Err(err) => {
            eprintln!("  FAIL (실행 불가: {err})");
            false
        }
    }
}

fn fail(step: &str) -> ExitCode {
    eprintln!("\n== gate FAIL: {step} ==");
    ExitCode::FAILURE
}
