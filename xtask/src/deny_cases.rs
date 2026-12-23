//! `cargo xtask verify-deny-cases` — 경계 규칙이 위반을 실제로 잡는지 본다(이슈 #63).
//!
//! `scripts/check-crate-boundaries.py` 를 옮겼다. 사례마다 임시 git worktree 에서 크레이트 매니페스트에
//! 의존성 한 줄을 넣고, `cargo deny check bans`(또는 `verify-arch`)가 기대대로 막거나 통과시키는지
//! 확인한다. 규칙을 고치다 실수로 구멍을 내면 여기서 드러난다.
//!
//! * worktree 는 HEAD 에서 만들고, 작업 사본의 `deny.toml` 을 덮어쓴다(고친 규칙을 시험한다).
//! * `git worktree add/remove` 는 저장소 잠금을 다투므로 차례로, 검사는 동시에 돌린다.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Mutex;

use crate::arch;

#[derive(Debug, Clone, Copy)]
enum Graph {
    /// 워크스페이스(`Cargo.toml`, `deny.toml`).
    Root,
    /// 워크스페이스 밖 GUI(ADR-0003): 자기 Cargo.lock 과 deny.toml.
    Gui,
}

impl Graph {
    fn files(self) -> (&'static str, &'static str) {
        match self {
            Self::Root => ("Cargo.toml", "deny.toml"),
            Self::Gui => ("crates/wz-gui/Cargo.toml", "crates/wz-gui/deny.toml"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Expect {
    /// `cargo deny check bans` 가 통과한다.
    Pass,
    /// `cargo deny` 가 이 크레이트를 `error[banned]` 로 막는다.
    Banned(&'static str),
    /// `cargo deny` 는 통과하지만 `verify-arch` 가 이 직접 의존성을 막는다.
    Arch(&'static str),
}

#[derive(Debug, Clone, Copy)]
struct Case {
    label: &'static str,
    graph: Graph,
    /// 고칠 크레이트(`crates/<이름>/Cargo.toml`). 없으면 그대로 검사한다.
    krate: Option<&'static str>,
    declaration: &'static str,
    expect: Expect,
}

const EFRAME: &str =
    r#"eframe = { version = "0.37", default-features = false, features = ["wgpu"] }"#;

const CASES: &[Case] = &[
    case("baseline", Graph::Root, None, "", Expect::Pass),
    case(
        "legit wz-diff+indexmap",
        Graph::Root,
        Some("wz-diff"),
        "indexmap.workspace = true",
        Expect::Pass,
    ),
    case(
        "wz-core->wz-render",
        Graph::Root,
        Some("wz-core"),
        "wz-render.workspace = true",
        Expect::Banned("wz-render"),
    ),
    case(
        "wz-db->wgpu",
        Graph::Root,
        Some("wz-db"),
        "wgpu.workspace = true",
        Expect::Banned("wgpu"),
    ),
    case(
        "wz-diff->wz-avatar",
        Graph::Root,
        Some("wz-diff"),
        "wz-avatar.workspace = true",
        Expect::Banned("wz-avatar"),
    ),
    case(
        "wz-core->mlua",
        Graph::Root,
        Some("wz-core"),
        "mlua.workspace = true",
        Expect::Banned("mlua"),
    ),
    case(
        "wz-core->wz-lua",
        Graph::Root,
        Some("wz-core"),
        "wz-lua.workspace = true",
        Expect::Banned("wz-lua"),
    ),
    case(
        "wz-db->eframe",
        Graph::Root,
        Some("wz-db"),
        EFRAME,
        Expect::Banned("wgpu"),
    ),
    // ADR-0007 서비스 계층. wz-core->wz-app 은 순환이라 cargo 가 먼저 거부하므로, 순환이 없는
    // 도메인 크레이트로 "도메인이 서비스 계층을 쓰면 막힌다" 를 본다. wz-render 는 #64 부터
    // wz-app → wz-avatar → wz-render(선택 의존) 로 이어져 순환이 되므로 wz-lua 를 쓴다.
    case(
        "wz-lua->wz-app",
        Graph::Root,
        Some("wz-lua"),
        "wz-app.workspace = true",
        Expect::Banned("wz-app"),
    ),
    case(
        "wz-app->rmcp",
        Graph::Root,
        Some("wz-app"),
        r#"rmcp = { version = "3.16.0", default-features = false, features = ["server"] }"#,
        Expect::Banned("rmcp"),
    ),
    // #185: rand 는 rmcp(HTTP 서버) 경유로만 들어온다. 다른 크레이트가 직접 쓰면 막힌다.
    case(
        "wz-mcp->rand",
        Graph::Root,
        Some("wz-mcp"),
        r#"rand = "0.10""#,
        Expect::Banned("rand"),
    ),
    // #64: wz-app 은 wz-avatar 를 렌더러 없이 쓴다. 렌더러를 직접 들이면 막힌다.
    case(
        "wz-app->wz-render",
        Graph::Root,
        Some("wz-app"),
        "wz-render.workspace = true",
        Expect::Banned("wz-render"),
    ),
    case(
        "wz-app->tokio",
        Graph::Root,
        Some("wz-app"),
        r#"tokio = { version = "1", default-features = false }"#,
        Expect::Arch("tokio"),
    ),
    // IPC 는 프로토콜만 안다. 도메인 크레이트를 쓰면 verify-arch 가 막는다.
    case(
        "wz-ipc->wz-core",
        Graph::Root,
        Some("wz-ipc"),
        "wz-core.workspace = true",
        Expect::Arch("wz-core"),
    ),
    // 로컬 소켓 구현은 wz-ipc 밖으로 나가지 않는다.
    case(
        "wz-core->interprocess",
        Graph::Root,
        Some("wz-core"),
        r#"interprocess = { version = "2.4.11", default-features = false }"#,
        Expect::Banned("interprocess"),
    ),
    case("gui baseline", Graph::Gui, None, "", Expect::Pass),
    case(
        "gui legit wz-gui+log",
        Graph::Gui,
        Some("wz-gui"),
        r#"log = "0.4""#,
        Expect::Pass,
    ),
    // #183: GUI 는 wz-client 로만 데몬에 붙는다. 소켓 크레이트를 직접 쓰면 막힌다.
    case(
        "gui wz-gui->wz-ipc",
        Graph::Gui,
        Some("wz-gui"),
        r#"wz-ipc = { path = "../../crates/wz-ipc" }"#,
        Expect::Banned("wz-ipc"),
    ),
    case(
        "gui wz-gui->wz-daemon",
        Graph::Gui,
        Some("wz-gui"),
        r#"wz-daemon = { path = "../../crates/wz-daemon" }"#,
        Expect::Banned("wz-daemon"),
    ),
    case(
        "gui wz-core->wz-render",
        Graph::Gui,
        Some("wz-core"),
        "wz-render.workspace = true",
        Expect::Banned("wz-render"),
    ),
    case(
        "gui wz-core->wz-lua",
        Graph::Gui,
        Some("wz-core"),
        "wz-lua.workspace = true",
        Expect::Banned("wz-lua"),
    ),
    case(
        "gui wz-db->eframe",
        Graph::Gui,
        Some("wz-db"),
        EFRAME,
        Expect::Banned("eframe"),
    ),
    case(
        "gui wz-db->egui-wgpu",
        Graph::Gui,
        Some("wz-db"),
        r#"egui-wgpu = "0.37""#,
        Expect::Banned("egui-wgpu"),
    ),
];

const fn case(
    label: &'static str,
    graph: Graph,
    krate: Option<&'static str>,
    declaration: &'static str,
    expect: Expect,
) -> Case {
    Case {
        label,
        graph,
        krate,
        declaration,
        expect,
    }
}

static WORKTREE: Mutex<()> = Mutex::new(());

pub(crate) fn run() -> ExitCode {
    if !deny_available() {
        eprintln!("verify-deny-cases: cargo-deny 가 없다 (`cargo install cargo-deny`)");
        return ExitCode::from(2);
    }
    let root = arch::repo_root();
    let scratch = std::env::temp_dir().join(format!("wz-deny-cases-{}", std::process::id()));
    if let Err(err) = std::fs::create_dir_all(&scratch) {
        eprintln!("verify-deny-cases: {}: {err}", scratch.display());
        return ExitCode::FAILURE;
    }
    let results: Vec<(&str, Result<(), String>)> = std::thread::scope(|s| {
        let handles: Vec<_> = CASES
            .iter()
            .enumerate()
            .map(|(index, case)| {
                let (root, scratch) = (&root, &scratch);
                s.spawn(move || (case.label, run_case(root, scratch, index, case)))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or(("?", Err("검사 스레드가 패닉했다".to_owned())))
            })
            .collect()
    });
    let _ = std::fs::remove_dir_all(&scratch);
    let mut failed = false;
    for (label, result) in &results {
        match result {
            Ok(()) => println!("PASS {label}"),
            Err(detail) => {
                failed = true;
                println!("FAIL {label}: {detail}");
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn run_case(root: &Path, scratch: &Path, index: usize, case: &Case) -> Result<(), String> {
    let Some(krate) = case.krate else {
        return check(root, case);
    };
    let checkout = scratch.join(format!("case-{index}"));
    git_worktree(root, &["add", "--detach", &path_str(&checkout), "HEAD"])?;
    let result = (|| {
        for graph in [Graph::Root, Graph::Gui] {
            let (_, config) = graph.files();
            std::fs::copy(root.join(config), checkout.join(config))
                .map_err(|err| format!("{config} 복사: {err}"))?;
        }
        add_dependency(
            &checkout.join("crates").join(krate).join("Cargo.toml"),
            case.declaration,
        )?;
        check(&checkout, case)
    })();
    git_worktree(root, &["remove", "--force", &path_str(&checkout)])?;
    result
}

fn check(dir: &Path, case: &Case) -> Result<(), String> {
    let (manifest, config) = case.graph.files();
    let output = Command::new(cargo())
        .args([
            "deny",
            "--color",
            "never",
            "--manifest-path",
            manifest,
            "--config",
            config,
        ])
        .args(["check", "bans"])
        .current_dir(dir)
        .output()
        .map_err(|err| format!("cargo deny 실행 실패: {err}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let passed = output.status.success() && text.contains("bans ok");
    let tail = || {
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(5)..].join("\n")
    };
    match case.expect {
        Expect::Pass if passed => Ok(()),
        Expect::Pass => Err(format!("cargo deny 가 통과해야 한다\n{}", tail())),
        Expect::Banned(name) => {
            let needle = format!("error[banned]: crate '{name} = ");
            if !output.status.success() && text.contains(&needle) {
                Ok(())
            } else {
                Err(format!(
                    "`{name}` 이 error[banned] 로 막혀야 한다\n{}",
                    tail()
                ))
            }
        }
        Expect::Arch(dep) => {
            if !passed {
                return Err(format!(
                    "cargo deny 는 통과하고 verify-arch 가 막아야 한다\n{}",
                    tail()
                ));
            }
            let needle = format!("허용되지 않은 직접 의존성 `{dep}`");
            let violations = arch::check(dir);
            if violations.iter().any(|v| v.contains(&needle)) {
                Ok(())
            } else {
                Err(format!(
                    "verify-arch 가 `{dep}` 를 막지 않았다: {violations:?}"
                ))
            }
        }
    }
}

/// `[dependencies]` 바로 아래에 한 줄을 넣는다.
fn add_dependency(manifest: &Path, declaration: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(manifest)
        .map_err(|err| format!("{}: {err}", manifest.display()))?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let section = format!("[dependencies]{newline}");
    if !text.contains(&section) {
        return Err(format!("{} 에 [dependencies] 가 없다", manifest.display()));
    }
    let patched = text.replacen(&section, &format!("{section}{declaration}{newline}"), 1);
    std::fs::write(manifest, patched).map_err(|err| format!("{}: {err}", manifest.display()))
}

fn git_worktree(root: &Path, args: &[&str]) -> Result<(), String> {
    let _guard = WORKTREE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("worktree")
        .args(args)
        .output()
        .map_err(|err| format!("git 실행 실패: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "git worktree {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn path_str(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn cargo() -> PathBuf {
    std::env::var_os("CARGO").map_or_else(|| PathBuf::from("cargo"), PathBuf::from)
}

fn deny_available() -> bool {
    Command::new(cargo())
        .args(["deny", "--version"])
        .output()
        .is_ok_and(|output| output.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_under_dependencies_keeping_line_endings() {
        let dir = std::env::temp_dir().join(format!("wz-deny-add-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("Cargo.toml");
        std::fs::write(
            &manifest,
            "[package]\r\nname = \"x\"\r\n[dependencies]\r\nserde = \"1\"\r\n",
        )
        .unwrap();
        add_dependency(&manifest, "regex = \"1\"").unwrap();
        let text = std::fs::read_to_string(&manifest).unwrap();
        assert!(text.contains("[dependencies]\r\nregex = \"1\"\r\nserde"));
        std::fs::write(&manifest, "[package]\n").unwrap();
        assert!(add_dependency(&manifest, "a = 1").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_case_names_an_existing_crate() {
        let root = arch::repo_root();
        for case in CASES {
            if let Some(krate) = case.krate {
                let manifest = root.join("crates").join(krate).join("Cargo.toml");
                assert!(manifest.exists(), "{}: {}", case.label, manifest.display());
            }
        }
    }
}
