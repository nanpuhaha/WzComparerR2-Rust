//! 크레이트 경계 검사 (`cargo xtask verify-arch`).
//!
//! WzComparerR2-rs 의 `xtask/src/arch.rs` 를 옮겨 와 이 저장소에 맞게 고쳤다(ADR-0007, 이슈 #56).
//!
//! # `cargo deny` 와 나누는 일
//!
//! * `deny.toml` 의 `[bans]` wrappers 는 **전이 의존성 그래프**를 본다.
//! * 이 검사는 (a) 패키지마다 **직접 의존성 허용 목록**과 (b) 소스의 크레이트 경로를 본다.
//!   재수출 경로(`wz_render::wgpu::…`)로 경계를 넘는 코드는 `cargo deny` 가 못 잡는다.
//!
//! # 우회 지점을 남기지 않는다
//!
//! * 의존성은 TOML 을 직접 읽지 않고 `cargo metadata --no-deps` 로 받는다. 워크스페이스 상속,
//!   리네임(`package = …`), 여러 줄 인라인 표, 따옴표 키, 타깃별 표를 Cargo 가 해석한 그대로 본다.
//! * 워크스페이스 밖 패키지([`EXTRA_MANIFESTS`])도 같은 방법으로 읽고, `crates/`·`tools/` 아래
//!   어느 깊이의 `Cargo.toml` 이든 규칙 없이 존재하면 실패한다.
//! * 소스는 패키지 디렉터리 아래 모든 `.rs`(중첩 패키지·`target/` 제외)를 본다. 주석과 문자열을
//!   지운 토큰열에서 `경로 :: 이름`, `이름 ::`, `use` 트리 안의 이름, `extern crate 이름` 을 찾는다.
//!
//! 규칙을 바꾸려면 이 파일의 [`RULES`]를 고쳐야 하고, 그 변경은 리뷰에서 보인다.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::json::Json;
use crate::lexer::references_crate;

/// 크레이트 하나에 대한 허용 규칙.
struct Rule {
    /// 패키지 이름.
    krate: &'static str,
    /// 직접 의존성(일반·개발·빌드, 실제 패키지 이름) 허용 목록.
    allowed_deps: &'static [&'static str],
    /// 소스에서 등장하면 안 되는 크레이트 경로(재수출 경유 포함).
    forbidden_source: &'static [&'static str],
}

/// 워크스페이스 밖 패키지(ADR-0003 의 GUI, 렌더 스파이크). 자체 `cargo metadata` 로 읽는다.
const EXTRA_MANIFESTS: &[&str] = &[
    "crates/wz-gui/Cargo.toml",
    "tools/render-spike/Cargo.toml",
    "fuzz/Cargo.toml",
];

/// GPU·GUI·스크립트·비동기 런타임을 모르는 계층이 공통으로 금지하는 경로.
const NOT_IN_DOMAIN: &[&str] = &[
    "wgpu",
    "wz_render",
    "wz_avatar",
    "mlua",
    "wz_lua",
    "wz_cli",
    "eframe",
    "egui",
    "tokio",
    "wz_app",
];

/// 서비스 계층(wz-app)은 표면(CLI·MCP·IPC)과 렌더러를 모른다(ADR-0007).
const NOT_IN_APP: &[&str] = &[
    "wgpu",
    "wz_render",
    "mlua",
    "wz_lua",
    "wz_cli",
    "eframe",
    "egui",
    "tokio",
    "clap",
    "rmcp",
    "interprocess",
    "wz_ipc",
    "wz_client",
];

const RULES: &[Rule] = &[
    Rule {
        krate: "wz-error",
        allowed_deps: &["thiserror"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-pool",
        allowed_deps: &["wz-error", "memmap2", "dashmap", "lru", "tempfile"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-core",
        allowed_deps: &[
            "wz-error",
            "wz-pool",
            "aes",
            "flate2",
            "rayon",
            "hmac",
            "sha2",
            "serde",
            "serde_json",
        ],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-image",
        allowed_deps: &["wz-error", "wz-core", "wz-pool", "flate2", "crc32fast"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // ADR-4: wgpu 타입은 wz-render 밖으로 나가지 않는다.
        krate: "wz-render",
        allowed_deps: &[
            "wz-error", "wz-pool", "wgpu", "glam", "bytemuck", "pollster", "naga",
        ],
        forbidden_source: &[
            "wz_avatar",
            "mlua",
            "wz_lua",
            "wz_cli",
            "eframe",
            "egui",
            "tokio",
        ],
    },
    Rule {
        krate: "wz-db",
        allowed_deps: &[
            "wz-error",
            "wz-core",
            "wz-pool",
            "serde",
            "serde_json",
            "rust_decimal",
            "sha2",
            "zip",
            "tempfile",
        ],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-diff",
        allowed_deps: &[
            "wz-error",
            "wz-core",
            "wz-db",
            "wz-image",
            "wz-pool",
            "serde",
            "serde_json",
            "thiserror",
            "md-5",
            "flate2",
            // 원본 툴팁 ID 정규식(EasyComparer.TooltipRegex.cs)을 그대로 쓴다(#174).
            "regex",
            // 그림·소리 파일 이름 예약 열쇠의 유니코드 정규화(#208).
            "unicode-normalization",
        ],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // 렌더러를 쓰는 유일한 도메인 크레이트. wgpu 는 wz-render 를 거쳐서도 직접 쓰지 않는다.
        krate: "wz-avatar",
        allowed_deps: &[
            "wz-error",
            "wz-core",
            "wz-db",
            "wz-image",
            "wz-pool",
            "wz-render",
            "serde",
            "serde_json",
            "sha2",
            "fontdue",
        ],
        forbidden_source: &[
            "wgpu", "mlua", "wz_lua", "wz_cli", "eframe", "egui", "tokio",
        ],
    },
    Rule {
        // Spine 감지·CPU 래스터. 공식 런타임(rusty_spine, Spine Runtimes License)은 `runtime`
        // 기능으로만 이 크레이트 안에 들어온다(#111, docs/spine.md).
        krate: "wz-spine",
        allowed_deps: &["rusty_spine", "serde_json"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // Unity 데이터(#105, 원본 `WzComparerR2.UnityLib`). Unity 형식 의존(LZ4)은 여기에만 둔다.
        krate: "wz-unity",
        allowed_deps: &["aes", "lz4_flex", "md-5", "sha2"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-openapi",
        allowed_deps: &["aes", "serde", "serde_json", "sha2"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-config",
        allowed_deps: &["quick-xml", "thiserror", "serde", "serde_json"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-network",
        allowed_deps: &["serde", "serde_json"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // 순수 Rust 원칙의 유일한 FFI 예외(mlua)를 가두는 크레이트.
        krate: "wz-lua",
        allowed_deps: &["mlua", "serde", "serde_json", "sha2"],
        forbidden_source: &[
            "wgpu",
            "wz_render",
            "wz_avatar",
            "wz_cli",
            "eframe",
            "egui",
            "tokio",
        ],
    },
    Rule {
        // 서비스 계층: 연산 레지스트리와 Engine. 표면별 의존(clap·rmcp·interprocess)은 위 크레이트 몫.
        krate: "wz-app",
        allowed_deps: &[
            "wz-error",
            "wz-pool",
            "wz-core",
            // 도메인 크레이트(docs/service-architecture.md §6). 렌더러·Lua·네트워크는 아직 아니다.
            "wz-db",
            "wz-image",
            "wz-diff",
            // 도메인 모델(#64). `render` 기능을 꺼서 wz-render·wgpu 는 들어오지 않는다(deny 케이스).
            "wz-avatar",
            // Spine 감지·렌더(#111). 공식 런타임은 `spine` 기능일 때만 들어온다.
            "wz-spine",
            // Unity Classic World 읽기(#151).
            "wz-unity",
            "serde",
            "serde_json",
            "schemars",
            "sha2",
            "tempfile",
            "corpus-builder",
        ],
        forbidden_source: NOT_IN_APP,
    },
    Rule {
        // MCP 표면(ADR-0007): wz-app 연산을 rmcp 도구로 내보낸다. 도메인·렌더러를 직접 쓰지 않는다.
        // `http` 기능(#185)은 Streamable HTTP 를 hyper 로 연다(데몬 안, 루프백만).
        krate: "wz-mcp",
        allowed_deps: &[
            "wz-app",
            "rmcp",
            "tokio",
            "serde_json",
            "hyper",
            "hyper-util",
            "http-body-util",
            "tokio-util",
            "tower-service",
            "uuid",
        ],
        forbidden_source: &[
            "wz_core",
            "wz_db",
            "wz_image",
            "wz_diff",
            "wz_render",
            "wz_avatar",
            "wz_lua",
            "mlua",
            "wgpu",
            "wz_cli",
            "clap",
            "interprocess",
            "eframe",
            "egui",
        ],
    },
    Rule {
        // 데몬 IPC(ADR-0007): 프로토콜·소켓만 안다. 연산은 JSON 으로 나르고 wz-* 를 쓰지 않는다.
        krate: "wz-ipc",
        allowed_deps: &[
            "serde",
            "serde_json",
            "interprocess",
            "tokio",
            "rustix",
            "widestring",
            "wz-ipc",
        ],
        forbidden_source: &[
            "wz_app",
            "wz_core",
            "wz_db",
            "wz_image",
            "wz_diff",
            "wz_pool",
            "wz_render",
            "wz_avatar",
            "wz_lua",
            "wz_mcp",
            "wz_cli",
            "rmcp",
            "clap",
            "eframe",
            "egui",
        ],
    },
    Rule {
        // 데몬(ADR-0007): wz-app 연산을 wz-ipc 로 내보낸다. 도메인·렌더러·소켓 구현을 직접 쓰지 않는다.
        krate: "wz-daemon",
        allowed_deps: &[
            "wz-app",
            "wz-ipc",
            "tokio",
            "serde_json",
            "serde",
            "schemars",
            "tracing",
        ],
        forbidden_source: &[
            "wz_core",
            "wz_db",
            "wz_image",
            "wz_diff",
            "wz_render",
            "wz_avatar",
            "wz_lua",
            "mlua",
            "wgpu",
            "wz_cli",
            "wz_mcp",
            "rmcp",
            "clap",
            "interprocess",
            "eframe",
            "egui",
        ],
    },
    Rule {
        // 동기 데몬 클라이언트(#182): wz-ipc 로 연결하고 wz-app 레지스트리로 hello·경로 필드를
        // 안다. CLI·GUI 가 함께 쓰므로 비동기 런타임·MCP·도메인을 모른다.
        krate: "wz-client",
        allowed_deps: &["wz-app", "wz-ipc", "serde_json"],
        forbidden_source: &[
            "wz_core",
            "wz_db",
            "wz_image",
            "wz_diff",
            "wz_render",
            "wz_avatar",
            "wz_lua",
            "mlua",
            "wgpu",
            "wz_cli",
            "wz_mcp",
            "wz_daemon",
            "rmcp",
            "tokio",
            "clap",
            "interprocess",
            "eframe",
            "egui",
        ],
    },
    Rule {
        // 헤드리스 CLI: 렌더러·Lua 는 각 크레이트의 API 로만 쓰고 wgpu·mlua 를 직접 만지지 않는다.
        krate: "wz-cli",
        allowed_deps: &[
            "wz-app",
            "wz-mcp",
            "wz-ipc",
            "wz-client",
            "wz-daemon",
            "tempfile",
            "corpus-builder",
            // 합성 Classic World 폴더(#151, 시험 전용 `testing` 기능).
            "wz-unity",
            "wz-error",
            "wz-pool",
            "wz-core",
            "wz-image",
            "wz-db",
            "wz-diff",
            "wz-avatar",
            "wz-network",
            "wz-openapi",
            "wz-config",
            "wz-lua",
            "wz-render",
            "clap",
            "serde",
            "serde_json",
            "regex",
            "sha2",
            // `daemon.toml`·데몬 로그(#60).
            "toml",
            "tracing",
            "tracing-subscriber",
            // Windows 표준 핸들 상속 끄기(#89).
            "windows-sys",
        ],
        forbidden_source: &["wgpu", "mlua", "eframe", "egui"],
    },
    Rule {
        krate: "corpus-builder",
        allowed_deps: &[
            "wz-core",
            "wz-error",
            "wz-pool",
            "flate2",
            "serde",
            "serde_json",
        ],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // 퍼징 타깃 본문·시드·회귀 시험(#46). 신뢰할 수 없는 입력을 받는 파서 계층만 쓴다.
        krate: "fuzz-harness",
        allowed_deps: &["wz-core", "wz-image", "wz-pool", "corpus-builder", "flate2"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // 워크스페이스 밖 cargo-fuzz 패키지(nightly). 타깃은 fuzz-harness 함수를 부르기만 한다.
        krate: "wz-fuzz",
        allowed_deps: &["libfuzzer-sys", "fuzz-harness"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // 워크스페이스 밖 렌더 스파이크(docs/render-spike.md). 렌더러 실험용이라 wgpu 를 쓴다.
        krate: "render-spike",
        allowed_deps: &["wz-render", "wgpu", "bytemuck", "pollster", "naga"],
        forbidden_source: &[
            "wz_avatar",
            "mlua",
            "wz_lua",
            "wz_cli",
            "eframe",
            "egui",
            "tokio",
        ],
    },
    Rule {
        // 오라클 차분 도구는 검사 대상 라이브러리를 쓰지 않는다(출력만 비교).
        krate: "oracle-diff",
        allowed_deps: &["clap", "serde_json"],
        forbidden_source: &[
            "wz_core",
            "wz_db",
            "wz_image",
            "wz_diff",
            "wz_pool",
            "wz_render",
            "wz_avatar",
            "wz_cli",
        ],
    },
    Rule {
        // 워크스페이스 밖(ADR-0003). 화면 표시를 위해 wgpu·eframe 을 직접 쓴다.
        krate: "wz-gui",
        allowed_deps: &[
            "serde",
            "serde_json",
            "wz-core",
            "wz-image",
            "wz-pool",
            "wz-render",
            "wz-db",
            "wz-avatar",
            "wz-diff",
            "wz-lua",
            "wz-config",
            "wz-network",
            // 아바타 창의 OpenAPI 불러오기(#112). TLS 크레이트 없이 시스템 curl 을 쓴다.
            "wz-openapi",
            "eframe",
            "egui",
            "glam",
            "rfd",
            "wgpu",
            "pollster",
            "sha2",
            "bytemuck",
            "crossbeam-channel",
            // 검색 패널의 정규식(원본 `checkBoxItemRegex`, #109).
            "regex",
            // 데몬에 붙고(#183, wz-client), 데몬을 쓸 수 없으면 같은 연산을 프로세스 안에서 쓴다(#62).
            // 소켓(wz-ipc)·데몬·MCP 크레이트는 직접 쓰지 않는다.
            "wz-app",
            "wz-client",
            "tempfile",
            "corpus-builder",
            // 시험 전용(dev-dependency): 메인 트리의 Unity 줄을 합성 Classic World 폴더로 본다(#172).
            // 본 코드는 Unity 데이터를 `wz-app` 연산으로만 읽는다.
            "wz-unity",
        ],
        forbidden_source: &[
            "mlua",
            "wz_cli",
            "tokio",
            "wz_ipc",
            "wz_daemon",
            "wz_mcp",
            "rmcp",
        ],
    },
    Rule {
        // 검증 CLI: 검증 대상 라이브러리를 쓰지 않는다(서로를 가려 주지 않게).
        krate: "xtask",
        allowed_deps: &[],
        forbidden_source: &[
            "wz_core",
            "wz_db",
            "wz_image",
            "wz_diff",
            "wz_pool",
            "wz_render",
            "wz_avatar",
            "wz_cli",
            "wgpu",
            "egui",
            "eframe",
        ],
    },
];

/// `cargo metadata` 에서 읽은 패키지 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    /// 실제 패키지 이름(리네임은 풀려 있다).
    deps: Vec<String>,
}

/// 저장소에 절대 커밋하면 안 되는 파일(게임 자산·원본 C# 소스, ADR-0004).
fn forbidden_tracked_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".wz")
        || lower.ends_with(".ms")
        || lower.starts_with("upstream/")
        || lower.contains("/upstream/")
}

/// 검사 실행.
pub(crate) fn run() -> ExitCode {
    let root = repo_root();
    let violations = check(&root);

    if violations.is_empty() {
        println!(
            "PASS verify-arch: 크레이트 경계·자산 규칙 위반 없음 ({}개 규칙)",
            RULES.len()
        );
        ExitCode::SUCCESS
    } else {
        eprintln!("FAIL verify-arch: 경계 위반 {}건", violations.len());
        for violation in &violations {
            eprintln!("  - {violation}");
        }
        eprintln!("\n규칙을 바꾸려면 xtask/src/arch.rs 의 RULES 를 고치고 리뷰를 받는다.");
        ExitCode::FAILURE
    }
}

pub(crate) fn check(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();

    let mut packages = Vec::new();
    let mut manifests = vec![None];
    manifests.extend(EXTRA_MANIFESTS.iter().map(|path| Some(root.join(path))));
    for manifest in manifests {
        match load_packages(root, manifest.as_deref()) {
            Ok(found) => packages.extend(found),
            Err(err) => violations.push(err),
        }
    }

    violations.extend(check_packages(root, &packages, RULES));
    violations.extend(unknown_manifests(root, &packages));
    violations.extend(check_tracked_assets(root));
    violations.extend(check_runtime_free(root));
    violations
}

/// 비동기 런타임 없이 빌드돼야 하는 크레이트. 직접 의존성 이름만 보는 규칙으로는 `wz-ipc` 의
/// `server` 기능처럼 같은 이름의 의존성이 기능으로 tokio 를 끌어오는 경우를 잡지 못한다.
const RUNTIME_FREE: &[(&str, &str)] = &[("wz-client", "tokio")];

/// 그 크레이트만 골라 푼 일반 의존성 트리(`cargo tree -p <크레이트> -e normal`)에 금지한 크레이트가
/// 없는지 본다. 워크스페이스 전체를 풀면 데몬이 켠 기능이 합쳐지므로 따로 푼다(#182).
fn check_runtime_free(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for (krate, banned) in RUNTIME_FREE {
        let output =
            std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
                .current_dir(root)
                .args([
                    "tree", "-p", krate, "-e", "normal", "--prefix", "none", "--format", "{p}",
                ])
                .output();
        match output {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(line) = text
                    .lines()
                    .find(|line| line.split_whitespace().next() == Some(banned))
                {
                    violations.push(format!(
                        "{krate}: 단독 빌드의 일반 의존성에 {banned} 가 들어온다 ({line})"
                    ));
                }
            }
            Ok(out) => violations.push(format!(
                "{krate}: cargo tree 가 실패했다: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(err) => violations.push(format!("{krate}: cargo tree 를 실행하지 못했다: {err}")),
        }
    }
    violations
}

/// 패키지마다 규칙이 있는지, 직접 의존성과 소스가 규칙을 지키는지 본다.
fn check_packages(root: &Path, packages: &[Package], rules: &[Rule]) -> Vec<String> {
    let mut violations = Vec::new();
    for package in packages {
        let Some(rule) = rules.iter().find(|rule| rule.krate == package.name) else {
            violations.push(format!(
                "{}: 경계 규칙이 없다 (xtask/src/arch.rs 의 RULES 에 추가한다) — {}",
                package.name,
                package.manifest_path.display()
            ));
            continue;
        };
        violations.extend(check_deps(rule, &package.deps));
        let dir = package
            .manifest_path
            .parent()
            .map_or_else(|| root.to_path_buf(), Path::to_path_buf);
        for (path, text) in rust_sources(&dir) {
            violations.extend(check_source(rule, &path, &text));
        }
    }
    violations
}

fn check_deps(rule: &Rule, deps: &[String]) -> Vec<String> {
    let unique: BTreeSet<&str> = deps.iter().map(String::as_str).collect();
    unique
        .into_iter()
        .filter(|dep| !rule.allowed_deps.contains(dep))
        .map(|dep| format!("{}: 허용되지 않은 직접 의존성 `{dep}`", rule.krate))
        .collect()
}

fn check_source(rule: &Rule, path: &Path, text: &str) -> Vec<String> {
    rule.forbidden_source
        .iter()
        .filter_map(|forbidden| {
            references_crate(text, forbidden).map(|line| {
                format!(
                    "{}: `{forbidden}` 참조 — {}:{line}",
                    rule.krate,
                    path.display()
                )
            })
        })
        .collect()
}

/// `cargo metadata --no-deps` 로 패키지 목록을 읽는다. `manifest` 가 없으면 워크스페이스.
fn load_packages(root: &Path, manifest: Option<&Path>) -> Result<Vec<Package>, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let mut command = std::process::Command::new(cargo);
    command
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root);
    if let Some(manifest) = manifest {
        command.arg("--manifest-path").arg(manifest);
    }
    let output = command
        .output()
        .map_err(|err| format!("cargo metadata 실행 실패: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata 실패({}): {}",
            manifest.map_or_else(|| "workspace".to_owned(), |path| path.display().to_string()),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse_metadata(&text)
}

/// `cargo metadata` JSON 에서 패키지 이름·매니페스트·직접 의존성을 뽑는다.
fn parse_metadata(text: &str) -> Result<Vec<Package>, String> {
    let json = Json::parse(text).map_err(|err| format!("cargo metadata JSON 해석 실패: {err}"))?;
    let packages = json
        .get("packages")
        .and_then(Json::as_array)
        .ok_or("cargo metadata 에 packages 가 없다")?;

    packages
        .iter()
        .map(|package| {
            let name = package
                .get("name")
                .and_then(Json::as_str)
                .ok_or("패키지 name 이 없다")?;
            let manifest_path = package
                .get("manifest_path")
                .and_then(Json::as_str)
                .ok_or("패키지 manifest_path 가 없다")?;
            let deps = package
                .get("dependencies")
                .and_then(Json::as_array)
                .map(|deps| {
                    deps.iter()
                        .filter_map(|dep| dep.get("name").and_then(Json::as_str))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            Ok(Package {
                name: name.to_owned(),
                manifest_path: PathBuf::from(manifest_path),
                deps,
            })
        })
        .collect()
}

/// `crates/`·`tools/` 아래 어느 깊이든, 알려진 패키지가 아닌 `Cargo.toml` 은 규칙 밖에 있다.
fn unknown_manifests(root: &Path, packages: &[Package]) -> Vec<String> {
    let known: BTreeSet<PathBuf> = packages
        .iter()
        .filter_map(|package| std::fs::canonicalize(&package.manifest_path).ok())
        .collect();
    let mut found = Vec::new();
    for top in ["crates", "tools"] {
        find_manifests(&root.join(top), &mut found);
    }
    found
        .into_iter()
        .filter(|path| {
            std::fs::canonicalize(path).map_or(true, |canonical| !known.contains(&canonical))
        })
        .map(|path| {
            format!(
                "{}: 워크스페이스·EXTRA_MANIFESTS 어디에도 없는 패키지 (경계 검사에서 빠진다)",
                path.display()
            )
        })
        .collect()
}

fn find_manifests(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !skip_dir(&path) {
                find_manifests(&path, out);
            }
        } else if path.file_name().is_some_and(|name| name == "Cargo.toml") {
            out.push(path);
        }
    }
}

/// 빌드 산출물·숨김 디렉터리는 보지 않는다.
fn skip_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "target" || name.starts_with('.'))
}

/// 패키지 디렉터리 아래 모든 `.rs`. 다른 패키지(자기 `Cargo.toml` 이 있는 하위 디렉터리)는 뺀다.
///
/// 관례 밖 타깃 경로(`[[bin]] path = …`)와 `#[path]` 모듈도 패키지 안에만 있으면 함께 본다.
fn rust_sources(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    collect_sources(dir, true, &mut out);
    out
}

fn collect_sources(dir: &Path, is_root: bool, out: &mut Vec<(PathBuf, String)>) {
    if !is_root && (skip_dir(dir) || dir.join("Cargo.toml").is_file()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_sources(&path, false, out);
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push((path, text));
        }
    }
}

/// 게임 자산(WZ/MS)·원본 C# 소스가 git에 추적되고 있지 않은지 확인한다.
///
/// ADR-0004(게임 데이터 미포함)는 문서 규칙이므로, 실수로 커밋되는 순간을 기계가 잡도록 여기에 둔다.
/// git 저장소인데 `git ls-files`가 실패하면 검사를 건너뛴 것이므로 실패로 처리한다.
fn check_tracked_assets(root: &Path) -> Vec<String> {
    let gitignore = std::fs::read_to_string(root.join(".gitignore")).unwrap_or_default();
    let mut violations = Vec::new();
    if !gitignore.lines().any(|line| line.trim() == "/upstream/") {
        violations.push(
            ".gitignore: `/upstream/` 규칙이 없다(로컬 전용 C# 원본이 커밋될 수 있다)".to_owned(),
        );
    }

    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z"])
        .output();

    match output {
        Ok(output) if output.status.success() => {
            for path in output.stdout.split(|byte| *byte == 0) {
                if path.is_empty() {
                    continue;
                }
                let path = String::from_utf8_lossy(path);
                if forbidden_tracked_path(&path) {
                    violations.push(format!(
                        "추적 중인 금지 파일: `{path}` (게임 자산·원본 C#은 커밋하지 않는다)"
                    ));
                }
            }
        }
        // git이 아예 없는 환경(소스 tarball)만 건너뛴다. 저장소인데 실패하면 검사 구멍이다.
        Ok(_) | Err(_) if !root.join(".git").exists() => {
            eprintln!("WARN verify-arch: git 저장소가 아니어서 추적 파일 검사를 건너뛴다");
        }
        Ok(output) => violations.push(format!(
            "git ls-files 실패(exit {}) — 추적 파일 검사를 할 수 없다",
            output.status
        )),
        Err(err) => violations.push(format!(
            "git 실행 실패: {err} — 추적 파일 검사를 할 수 없다"
        )),
    }

    violations
}

/// 저장소 루트(`xtask`의 부모).
pub(crate) fn repo_root() -> PathBuf {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    Path::new(manifest_dir)
        .parent()
        .map_or_else(|| PathBuf::from(manifest_dir), Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, dir: &Path, deps: &[&str]) -> Package {
        Package {
            name: name.to_owned(),
            manifest_path: dir.join("Cargo.toml"),
            deps: deps.iter().map(|dep| (*dep).to_owned()).collect(),
        }
    }

    const TEST_RULES: &[Rule] = &[Rule {
        krate: "domain",
        allowed_deps: &["serde"],
        forbidden_source: &["wgpu", "wz_render"],
    }];

    #[test]
    fn current_tree_passes() {
        let violations = check(&repo_root());
        assert!(violations.is_empty(), "{violations:#?}");
    }

    /// 일부러 넣은 위반(허용 밖 의존성, 재수출 경유 경로, 규칙 없는 패키지)을 모두 잡는다.
    #[test]
    fn injected_violations_fail() {
        let dir = tempfile_dir("injected");
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        // 리터럴로 쓰면 이 파일 자신이 검사에 걸리므로 조립한다.
        let gpu = "wgpu";
        std::fs::write(
            src.join("lib.rs"),
            format!("use other::{{{gpu} as gfx, Foo}};\nfn f() {{}}\n"),
        )
        .unwrap();

        let packages = vec![
            package("domain", &dir, &["serde", "eframe"]),
            package("stray", &dir, &[]),
        ];
        let violations = check_packages(&dir, &packages, TEST_RULES);
        assert!(
            violations.iter().any(|v| v.contains("`eframe`")),
            "{violations:#?}"
        );
        assert!(
            violations
                .iter()
                .any(|v| v.contains(&format!("`{gpu}` 참조")) && v.ends_with(":1")),
            "{violations:#?}"
        );
        assert!(
            violations
                .iter()
                .any(|v| v.starts_with("stray: 경계 규칙이 없다")),
            "{violations:#?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nested_packages_are_found_and_not_scanned_twice() {
        let dir = tempfile_dir("nested");
        let nested = dir.join("tools").join("group").join("inner");
        std::fs::create_dir_all(nested.join("src")).unwrap();
        std::fs::write(nested.join("Cargo.toml"), "[package]\nname = \"inner\"\n").unwrap();
        let render = "wz_render";
        std::fs::write(nested.join("src/lib.rs"), format!("use {render}::X;\n")).unwrap();

        let unknown = unknown_manifests(&dir, &[]);
        assert_eq!(unknown.len(), 1, "{unknown:#?}");
        // 바깥 패키지의 소스 수집은 중첩 패키지 안으로 들어가지 않는다.
        assert!(rust_sources(&dir.join("tools")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn metadata_resolves_renames_and_workspace_inheritance() {
        // `ui = { package = "egui" }` 처럼 리네임된 의존성도 실제 이름(name)으로 나온다.
        let text = r#"{"packages":[{"name":"a","manifest_path":"/x/a/Cargo.toml",
            "dependencies":[{"name":"egui","rename":"ui","kind":null},
                            {"name":"package","rename":null,"kind":"dev"}]}],
            "workspace_root":"/x"}"#;
        let packages = parse_metadata(text).unwrap();
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].deps, vec!["egui", "package"]);
    }

    #[test]
    fn flags_game_assets_and_upstream_paths() {
        assert!(forbidden_tracked_path("Map.wz"));
        assert!(forbidden_tracked_path("sub/Mob.ms"));
        assert!(forbidden_tracked_path("upstream/Wz_File.cs"));
        assert!(!forbidden_tracked_path("tools/corpus-builder/src/main.rs"));
        assert!(!forbidden_tracked_path("crates/wz-core/src/lib.rs"));
    }

    #[test]
    fn domain_rules_forbid_gpu_paths() {
        for name in ["wz-core", "wz-db", "wz-image", "wz-diff", "wz-avatar"] {
            let Some(rule) = RULES.iter().find(|rule| rule.krate == name) else {
                panic!("{name} 규칙이 없다");
            };
            assert!(rule.forbidden_source.contains(&"wgpu"), "{name}");
        }
    }

    #[test]
    fn every_rule_is_unique() {
        for (index, rule) in RULES.iter().enumerate() {
            assert!(
                RULES
                    .iter()
                    .skip(index + 1)
                    .all(|other| other.krate != rule.krate),
                "{} 규칙이 두 번 있다",
                rule.krate
            );
        }
    }

    fn tempfile_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wz-xtask-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
