//! 크레이트 경계 검사 (`cargo xtask verify-arch`).
//!
//! WzComparerR2-rs 의 `xtask/src/arch.rs` 를 옮겨 왔다(ADR-0007, 이슈 #56).
//!
//! # `cargo deny` 와 나누는 일
//!
//! * `deny.toml` 의 `[bans]` wrappers 는 **전이 의존성 그래프**를 본다.
//! * 이 검사는 (a) 매니페스트의 **직접 의존성 허용 목록**과 (b) 소스의 `use`/`::` 경로를 본다.
//!   재수출 경로(`wz_render::wgpu::…`)로 경계를 넘는 코드는 `cargo deny` 가 못 잡는다.
//!
//! # 우회 지점을 남기지 않는다
//!
//! `parse_dependencies` 는 `[dependencies]`·`[dev-dependencies]`·`[build-dependencies]`,
//! `[target.'cfg(...)'.dependencies]`, `[dependencies.<name>]` 표 형식, 인라인 표와 점 표기의
//! 리네임(`package = "..."`), 표 머리 뒤 인라인 주석을 모두 읽는다.
//! 소스는 `src/`·`tests/`·`examples/`·`benches/`와 크레이트 루트의 `build.rs`를 본다.
//! 규칙을 바꾸려면 이 파일의 [`RULES`]를 고쳐야 하고, 그 변경은 리뷰에서 보인다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// 크레이트 하나에 대한 허용 규칙.
struct Rule {
    /// 패키지 이름.
    krate: &'static str,
    /// 저장소 루트 기준 디렉터리.
    dir: &'static str,
    /// 매니페스트에서 허용하는 직접 의존성 이름(일반·개발·빌드 의존성 모두).
    allowed_deps: &'static [&'static str],
    /// 소스에서 등장하면 안 되는 크레이트 경로(재수출 경유 포함).
    forbidden_source: &'static [&'static str],
}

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
];

const RULES: &[Rule] = &[
    Rule {
        krate: "wz-error",
        dir: "crates/wz-error",
        allowed_deps: &["thiserror"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-pool",
        dir: "crates/wz-pool",
        allowed_deps: &["wz-error", "memmap2", "dashmap", "lru", "tempfile"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-core",
        dir: "crates/wz-core",
        allowed_deps: &[
            "wz-error",
            "wz-pool",
            "aes",
            "chacha20",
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
        dir: "crates/wz-image",
        allowed_deps: &["wz-error", "wz-core", "wz-pool", "flate2", "crc32fast"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // ADR-4: wgpu 타입은 wz-render 밖으로 나가지 않는다.
        krate: "wz-render",
        dir: "crates/wz-render",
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
        dir: "crates/wz-db",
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
        dir: "crates/wz-diff",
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
        ],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // 렌더러를 쓰는 유일한 도메인 크레이트. wgpu 는 wz-render 를 거쳐서도 직접 쓰지 않는다.
        krate: "wz-avatar",
        dir: "crates/wz-avatar",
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
        krate: "wz-openapi",
        dir: "crates/wz-openapi",
        allowed_deps: &["aes", "serde", "serde_json", "sha2"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-config",
        dir: "crates/wz-config",
        allowed_deps: &["quick-xml", "thiserror", "serde", "serde_json"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        krate: "wz-network",
        dir: "crates/wz-network",
        allowed_deps: &["serde", "serde_json"],
        forbidden_source: NOT_IN_DOMAIN,
    },
    Rule {
        // 순수 Rust 원칙의 유일한 FFI 예외(mlua)를 가두는 크레이트.
        krate: "wz-lua",
        dir: "crates/wz-lua",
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
        // 헤드리스 CLI: 렌더러·Lua 는 각 크레이트의 API 로만 쓰고 wgpu·mlua 를 직접 만지지 않는다.
        krate: "wz-cli",
        dir: "crates/wz-cli",
        allowed_deps: &[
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
        ],
        forbidden_source: &["wgpu", "mlua", "eframe", "egui"],
    },
    Rule {
        krate: "corpus-builder",
        dir: "tools/corpus-builder",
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
        // 워크스페이스 밖의 렌더 스파이크(docs/render-spike.md). 렌더러 실험용이라 wgpu 를 쓴다.
        krate: "render-spike",
        dir: "tools/render-spike",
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
        dir: "tools/oracle-diff",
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
        dir: "crates/wz-gui",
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
            "eframe",
            "egui",
            "glam",
            "rfd",
            "wgpu",
            "pollster",
            "sha2",
            "bytemuck",
            "crossbeam-channel",
        ],
        forbidden_source: &["mlua", "wz_cli", "tokio"],
    },
    Rule {
        // 검증 CLI: 검증 대상 라이브러리를 쓰지 않는다(서로를 가려 주지 않게).
        krate: "xtask",
        dir: "xtask",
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

fn check(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();

    for rule in RULES {
        let manifest = crate_dir(root, rule).join("Cargo.toml");
        match std::fs::read_to_string(&manifest) {
            Ok(text) => {
                for dep in parse_dependencies(&text) {
                    if !rule.allowed_deps.contains(&dep.as_str()) {
                        violations.push(format!(
                            "{}: 허용되지 않은 의존성 `{dep}` ({})",
                            rule.krate,
                            manifest.display()
                        ));
                    }
                }
            }
            Err(err) => violations.push(format!(
                "{}: 매니페스트를 읽을 수 없다: {err}",
                manifest.display()
            )),
        }

        for (path, text) in crate_sources(root, rule) {
            for forbidden in rule.forbidden_source {
                for (line_no, line) in text.lines().enumerate() {
                    if references_crate(line, forbidden) {
                        violations.push(format!(
                            "{}: `{}` 참조 — {}:{}",
                            rule.krate,
                            forbidden,
                            path.display(),
                            line_no + 1
                        ));
                    }
                }
            }
        }
    }

    violations.extend(unruled_members(root));
    violations.extend(check_tracked_assets(root));
    violations
}

/// 규칙이 없는 크레이트가 새로 생기면 검사에서 조용히 빠진다. `crates/`·`tools/` 아래
/// `Cargo.toml` 이 있는 디렉터리는 모두 규칙이 있어야 한다.
fn unruled_members(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for parent in ["crates", "tools"] {
        let Ok(entries) = std::fs::read_dir(root.join(parent)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.join("Cargo.toml").is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let dir = format!("{parent}/{name}");
            if !RULES.iter().any(|rule| rule.dir == dir) {
                violations.push(format!(
                    "{dir}: 경계 규칙이 없다 (xtask/src/arch.rs 의 RULES 에 추가한다)"
                ));
            }
        }
    }
    violations
}

/// `line`이 `name` 크레이트를 실제로 참조하는가.
///
/// 문자열("egui"가 설명문에 나오는 경우)과 코드(`egui::`, `use egui`)를 구분한다.
fn references_crate(line: &str, name: &str) -> bool {
    let trimmed = line.trim_start();

    // 주석은 규칙 설명에 크레이트 이름이 나오므로 건너뛴다.
    if trimmed.starts_with("//") {
        return false;
    }

    let patterns = [
        format!("{name}::"),
        format!("use {name};"),
        format!("use {name} as"),
        format!("extern crate {name}"),
    ];

    patterns
        .iter()
        .any(|pattern| line.contains(pattern.as_str()))
}

/// 매니페스트에서 의존성 이름을 뽑는다.
///
/// `[dependencies]`·`[dev-dependencies]`·`[build-dependencies]`·`[target.*.dependencies]`와
/// 그 표 형식(`[dependencies.<name>]`)을 모두 읽고, `package = "..."` 리네임은 **실제**
/// 패키지 이름으로 센다(별칭으로 경계를 넘지 못하게).
fn parse_dependencies(manifest: &str) -> Vec<String> {
    let mut deps = Vec::new();
    // 지금 읽는 표가 의존성 표인가, 그리고 그 표가 특정 크레이트 하나를 가리키는가.
    let mut section: Option<Option<String>> = None;

    for raw in manifest.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }

        if line.starts_with('[') {
            let section_text = line.trim_start_matches('[').trim_end_matches(']').trim();
            section = dependency_section(section_text);
            if let Some(Some(alias)) = &section {
                // `[dependencies.<alias>]`: 안에 `package = "..."`가 있으면 그 이름으로 바꾼다.
                deps.push(alias.clone());
            }
            continue;
        }

        match &section {
            // `[dependencies]` 같은 표: `key = value`마다 의존성 하나.
            Some(None) => {
                if let Some((key, value)) = line.split_once('=') {
                    let key = key.trim();
                    if key.is_empty() || key.starts_with('#') || key == "package" {
                        continue;
                    }
                    // 점 표기(`ui.package = "egui"`): 값이 별칭이 아니라 실제 패키지명이다.
                    if key.ends_with(".package")
                        && let Some(real) = first_quoted(value)
                    {
                        deps.push(real);
                        continue;
                    }
                    let name = key.split_once('.').map_or(key, |(head, _rest)| head);
                    match inline_package(value) {
                        Some(real) => deps.push(real),
                        None => deps.push(name.to_owned()),
                    }
                }
            }
            // `[dependencies.<alias>]` 표: `package = "real"`이면 별칭을 실제 이름으로 교체한다.
            Some(Some(alias)) => {
                if let Some((key, value)) = line.split_once('=')
                    && key.trim() == "package"
                    && let Some(real) = first_quoted(value)
                    && let Some(last) = deps.last_mut()
                    && last == alias
                {
                    *last = real;
                }
            }
            None => {}
        }
    }

    deps
}

/// 표 이름이 의존성 표인가. 특정 크레이트 표면 그 별칭을 돌려준다.
///
/// `"dependencies"` → `Some(None)`, `"dependencies.serde"` → `Some(Some("serde"))`,
/// `"target.'cfg(unix)'.dependencies.foo"` → `Some(Some("foo"))`, 그 밖은 `None`.
fn dependency_section(section: &str) -> Option<Option<String>> {
    const DEP_TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

    let tokens = split_table_path(section);
    let index = tokens
        .iter()
        .position(|token| DEP_TABLES.contains(&token.as_str()))?;

    // 앞에는 `target`(과 그 조건)만 올 수 있다. `workspace.dependencies` 등은 검사 대상이 아니다.
    let prefix = &tokens[..index];
    if !prefix.is_empty() && prefix.first().is_none_or(|first| first != "target") {
        return None;
    }

    let rest = &tokens[index + 1..];
    if rest.is_empty() {
        Some(None)
    } else {
        Some(Some(rest.join(".")))
    }
}

/// 표 이름을 `.`로 나누되 따옴표·괄호 안의 `.`은 나누지 않는다.
fn split_table_path(section: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut depth = 0usize;

    for ch in section.chars() {
        match ch {
            '"' | '\'' if depth == 0 => {
                if quote == Some(ch) {
                    quote = None;
                } else if quote.is_none() {
                    quote = Some(ch);
                }
                current.push(ch);
            }
            '(' | '[' if quote.is_none() => {
                depth += 1;
                current.push(ch);
            }
            ')' | ']' if quote.is_none() => {
                depth = depth.saturating_sub(1);
                current.push(ch);
            }
            '.' if quote.is_none() && depth == 0 => {
                tokens.push(current.trim().trim_matches(['"', '\'']).to_owned());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    tokens.push(current.trim().trim_matches(['"', '\'']).to_owned());
    tokens
}

/// 인라인 표의 `package = "..."` 값을 뽑는다(`{ package = "egui", version = "0.37" }`).
///
/// 첫 `package` 등장을 찾으면 안 된다: `path = "../my-package"`처럼 **값**에 들어 있는
/// `package`를 키로 오인해 실제 리네임을 놓친다. 따옴표 밖의 키 토큰만 본다.
fn inline_package(value: &str) -> Option<String> {
    for (start, end) in unquoted_tokens(value) {
        if &value[start..end] != "package" {
            continue;
        }
        let rest = value[end..].trim_start();
        if let Some(rest) = rest.strip_prefix('=')
            && let Some(real) = first_quoted(rest)
        {
            return Some(real);
        }
    }
    None
}

/// 따옴표 **밖**의 식별자 토큰(`package`, `version` …)의 바이트 범위를 순서대로 돌려준다.
fn unquoted_tokens(value: &str) -> Vec<(usize, usize)> {
    let mut tokens = Vec::new();
    let mut quote: Option<char> = None;
    let mut previous = '\0';
    let mut start: Option<usize> = None;

    for (index, ch) in value.char_indices() {
        if let Some(open) = quote {
            if ch == open && previous != '\\' {
                quote = None;
            }
            previous = ch;
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            start.get_or_insert(index);
        } else {
            if let Some(token_start) = start.take() {
                tokens.push((token_start, index));
            }
            if ch == '"' || ch == '\'' {
                quote = Some(ch);
            }
        }
        previous = ch;
    }
    if let Some(token_start) = start {
        tokens.push((token_start, value.len()));
    }
    tokens
}

/// 값에서 첫 번째 따옴표 문자열을 뽑는다(`"wgpu"` → `wgpu`).
fn first_quoted(value: &str) -> Option<String> {
    let start = value.find(['"', '\''])?;
    let quote = value[start..].chars().next()?;
    let rest = &value[start + quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_owned())
}

/// TOML 줄에서 따옴표 밖의 `#`부터 끝을 지운다(`[dependencies] # 외부`).
fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut previous = '\0';
    for (index, ch) in line.char_indices() {
        match ch {
            '"' | '\'' if previous != '\\' => {
                if quote == Some(ch) {
                    quote = None;
                } else if quote.is_none() {
                    quote = Some(ch);
                }
            }
            '#' if quote.is_none() => return &line[..index],
            _ => {}
        }
        previous = ch;
    }
    line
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

fn crate_dir(root: &Path, rule: &Rule) -> PathBuf {
    root.join(rule.dir)
}

/// 경계 검사 대상 소스: `src/`·`tests/`·`examples/`·`benches/`와 루트 `build.rs`.
///
/// 테스트·벤치·빌드 스크립트도 경계를 넘을 수 있으므로 함께 본다.
fn crate_sources(root: &Path, rule: &Rule) -> Vec<(PathBuf, String)> {
    let base = crate_dir(root, rule);
    let mut out = Vec::new();

    for name in ["src", "tests", "examples", "benches"] {
        let dir = base.join(name);
        if dir.is_dir() {
            collect(&dir, &mut out);
        }
    }

    let build_rs = base.join("build.rs");
    if let Ok(text) = std::fs::read_to_string(&build_rs) {
        out.push((build_rs, text));
    }

    out
}

fn collect(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push((path, text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RULES, dependency_section, inline_package, parse_dependencies, references_crate};

    /// 도메인 크레이트는 재수출 경로로도 wgpu 를 쓰지 못한다(ADR-4).
    #[test]
    fn domain_rules_forbid_gpu_paths() {
        for name in ["wz-core", "wz-db", "wz-image", "wz-diff", "wz-avatar"] {
            let Some(rule) = RULES.iter().find(|rule| rule.krate == name) else {
                panic!("{name} 규칙이 없다");
            };
            assert!(
                rule.forbidden_source.contains(&"wgpu"),
                "{name} 은 wgpu 경로를 막아야 한다"
            );
        }
        // 이 파일 자신이 검사 대상이라 식별자를 문자열로 조립해 둔다.
        let crate_name = "wgpu";
        let render = "wz_render";
        let use_line = format!("let device: {render}::{crate_name}::Device;");
        assert!(references_crate(&use_line, crate_name));
        assert!(!references_crate(
            &format!("// {crate_name} 는 렌더러만"),
            crate_name
        ));
    }

    #[test]
    fn every_rule_dir_is_unique() {
        for (index, rule) in RULES.iter().enumerate() {
            assert!(
                RULES
                    .iter()
                    .skip(index + 1)
                    .all(|other| other.dir != rule.dir),
                "{} 규칙이 두 번 있다",
                rule.dir
            );
        }
    }

    #[test]
    fn current_tree_passes() {
        let violations = super::check(&super::repo_root());
        assert!(violations.is_empty(), "{violations:#?}");
    }

    #[test]
    fn flags_game_assets_and_upstream_paths() {
        assert!(super::forbidden_tracked_path("Map.wz"));
        assert!(super::forbidden_tracked_path("sub/Mob.ms"));
        assert!(super::forbidden_tracked_path("upstream/Wz_File.cs"));
        assert!(!super::forbidden_tracked_path(
            "tools/corpus-builder/src/main.rs"
        ));
        assert!(!super::forbidden_tracked_path("crates/wz-core/src/lib.rs"));
    }

    #[test]
    fn parses_plain_sections() {
        let manifest = r#"
            [dependencies]
            wz-core.workspace = true
            egui = "0.37"

            [dev-dependencies]
            tempfile.workspace = true
        "#;
        let deps = parse_dependencies(manifest);
        assert_eq!(deps, vec!["wz-core", "egui", "tempfile"]);
    }

    #[test]
    fn parses_table_form_and_ignores_other_sections() {
        let manifest = r#"
            [package]
            name = "x"

            [dependencies.wz-db]
            path = "../wz-db"

            [features]
            default = ["gpu"]
        "#;
        let deps = parse_dependencies(manifest);
        assert_eq!(deps, vec!["wz-db"]);
    }

    #[test]
    fn parses_dev_build_and_target_sections() {
        let manifest = r#"
            [build-dependencies]
            cc = "1"

            [dev-dependencies]
            serde = "1"

            [target.'cfg(unix)'.dependencies]
            libc = "0.2"

            [target.x86_64-pc-windows-msvc.dependencies.windows]
            version = "0.1"
        "#;
        let deps = parse_dependencies(manifest);
        assert_eq!(deps, vec!["cc", "serde", "libc", "windows"]);
    }

    #[test]
    fn sees_through_renames() {
        let manifest = r#"
            [dependencies]
            ui = { package = "egui", version = "0.37" }

            [dependencies.gfx]
            package = "wgpu"
            version = "30"
        "#;
        let deps = parse_dependencies(manifest);
        assert_eq!(deps, vec!["egui", "wgpu"]);
    }

    #[test]
    fn ignores_inline_comments_on_headers_and_lines() {
        let manifest = r#"
            [dependencies] # 외부 크레이트
            egui = "0.37" # UI
        "#;
        let deps = parse_dependencies(manifest);
        assert_eq!(deps, vec!["egui"]);
    }

    #[test]
    fn does_not_mistake_workspace_dependencies_for_a_crate_table() {
        assert!(dependency_section("workspace.dependencies").is_none());
        assert_eq!(dependency_section("dependencies"), Some(None));
        assert_eq!(
            dependency_section("target.'cfg(unix)'.dev-dependencies.foo"),
            Some(Some("foo".to_owned()))
        );
    }

    #[test]
    fn reads_inline_package_field() {
        assert_eq!(
            inline_package(" { package = \"egui\", version = \"0.37\" }").as_deref(),
            Some("egui")
        );
        assert_eq!(inline_package(" \"0.37\""), None);
    }

    #[test]
    fn ignores_package_inside_an_earlier_string_value() {
        // `../my-package`의 "package"를 키로 오인하면 첫 `=`에서 None이 되고 별칭이 남는다.
        let manifest = r#"
            [dependencies]
            ui = { path = "../my-package", package = "egui" }
        "#;
        assert_eq!(parse_dependencies(manifest), vec!["egui"]);
        assert_eq!(
            inline_package(" { path = \"../my-package\", package = \"egui\" }").as_deref(),
            Some("egui")
        );
        // 값에만 있고 키가 없으면 리네임이 아니다.
        assert_eq!(inline_package(" { path = \"../my-package\" }"), None);
    }

    #[test]
    fn sees_through_dotted_package_keys() {
        let manifest = r#"
            [dependencies]
            ui.package = 'egui'
            gfx.package = "wgpu"
            plain.version = "1"
        "#;
        assert_eq!(parse_dependencies(manifest), vec!["egui", "wgpu", "plain"]);
    }

    #[test]
    fn detects_code_references_only() {
        // 리터럴을 그대로 쓰면 이 테스트 파일 자체가 경계 검사에 걸리므로 조립한다.
        let krate = "egui";
        assert!(references_crate(&format!("use {krate}::Context;"), krate));
        assert!(references_crate(
            &format!("let ctx: {krate}::Context = ui.ctx();"),
            krate
        ));
        assert!(!references_crate(
            &format!("// {krate}를 쓰지 않는다"),
            krate
        ));
        assert!(!references_crate(
            &format!("let text = \"{krate}\";"),
            krate
        ));
    }
}
