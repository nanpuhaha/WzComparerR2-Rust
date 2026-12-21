//! `cargo xtask lint-ratchet` — 패닉·출력 린트 수를 크레이트별로 세어 기준선과 비교한다(이슈 #63).
//!
//! 새 크레이트(`lints.workspace = true`)는 이 린트를 아예 금지한다. 기존 크레이트는 아직 쓰는 곳이
//! 있어서 한 번에 막을 수 없으므로, 지금 수를 `xtask/lint-baseline.toml` 에 적고 **늘지 않게** 한다.
//! 줄이면 `--update` 로 기준선을 낮춘다. `--update` 는 늘어난 기준선을 쓰지 않는다.
//!
//! 세는 대상은 라이브러리·바이너리 코드다(`cargo clippy` 기본 대상). 테스트 코드는
//! `cfg_attr(test, allow(…))` 로 빠지고, 애초에 이 실행에서 컴파일되지 않는다.
//! `print_stdout`·`print_stderr` 는 라이브러리에서만 센다. 바이너리(`wz` 등)는 출력이 일이다.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::json::Json;

/// 세는 린트.
pub(crate) const LINTS: &[&str] = &[
    "unwrap_used",
    "expect_used",
    "panic",
    "print_stdout",
    "print_stderr",
];

const BASELINE: &str = "xtask/lint-baseline.toml";

/// 크레이트 → 린트 → 수.
pub(crate) type Counts = BTreeMap<String, BTreeMap<String, u64>>;

pub(crate) fn run(args: &[String]) -> ExitCode {
    let update = args.iter().any(|a| a == "--update");
    let root = workspace_root();
    let current = match collect(&root) {
        Ok(counts) => counts,
        Err(err) => {
            eprintln!("lint-ratchet: clippy 실행 실패: {err}");
            return ExitCode::FAILURE;
        }
    };
    let path = root.join(BASELINE);
    let baseline = match std::fs::read_to_string(&path) {
        Ok(text) => match parse(&text) {
            Ok(b) => Some(b),
            Err(err) => {
                eprintln!("lint-ratchet: {BASELINE} 를 읽지 못했다: {err}");
                return ExitCode::FAILURE;
            }
        },
        Err(_) => None,
    };
    let report = compare(baseline.as_ref().unwrap_or(&Counts::new()), &current);
    if baseline.is_some() {
        for line in &report.increases {
            eprintln!("  늘어남: {line}");
        }
    }
    if update {
        if baseline.is_some() && !report.increases.is_empty() {
            eprintln!("lint-ratchet: 기준선은 낮추기만 한다. 늘어난 곳을 먼저 고친다");
            return ExitCode::FAILURE;
        }
        if let Err(err) = std::fs::write(&path, render(&current)) {
            eprintln!("lint-ratchet: {BASELINE} 를 쓰지 못했다: {err}");
            return ExitCode::FAILURE;
        }
        println!(
            "lint-ratchet: {BASELINE} 갱신 ({}개 크레이트)",
            current.len()
        );
        return ExitCode::SUCCESS;
    }
    if baseline.is_none() {
        eprintln!(
            "lint-ratchet: {BASELINE} 가 없다. `cargo xtask lint-ratchet --update` 로 만든다"
        );
        return ExitCode::FAILURE;
    }
    if !report.increases.is_empty() {
        eprintln!(
            "lint-ratchet: FAIL — 위 린트가 기준선보다 늘었다. 테스트 밖 코드에서 unwrap·expect·panic·print 를 \
             더하지 말고 오류를 돌려준다"
        );
        return ExitCode::FAILURE;
    }
    for line in &report.decreases {
        println!("  줄어듦: {line}");
    }
    if !report.decreases.is_empty() {
        println!("lint-ratchet: 줄었다. `cargo xtask lint-ratchet --update` 로 기준선을 낮춘다");
    }
    println!("lint-ratchet: PASS");
    ExitCode::SUCCESS
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn collect(root: &Path) -> Result<Counts, String> {
    let mut args = vec![
        "clippy".to_owned(),
        "--workspace".to_owned(),
        "--message-format=json".to_owned(),
        "--quiet".to_owned(),
        "--".to_owned(),
        "-A".to_owned(),
        "clippy::all".to_owned(),
    ];
    for lint in LINTS {
        args.push("-W".to_owned());
        args.push(format!("clippy::{lint}"));
    }
    let output = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(&args)
        .current_dir(root)
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    count_messages(&String::from_utf8_lossy(&output.stdout), root)
}

/// clippy JSON 메시지를 센다. 같은 위치(라이브러리·바이너리가 같은 파일을 컴파일할 때)는 한 번만.
pub(crate) fn count_messages(stdout: &str, root: &Path) -> Result<Counts, String> {
    let mut seen = BTreeSet::new();
    let mut counts = Counts::new();
    for line in stdout.lines().filter(|l| l.starts_with('{')) {
        let message = Json::parse(line)?;
        if message.get("reason").and_then(Json::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(code) = message
            .get("message")
            .and_then(|m| m.get("code"))
            .and_then(|c| c.get("code"))
            .and_then(Json::as_str)
        else {
            continue;
        };
        let Some(lint) = code.strip_prefix("clippy::").filter(|l| LINTS.contains(l)) else {
            continue;
        };
        if lint.starts_with("print_") && !is_library(&message) {
            continue;
        }
        let krate = message
            .get("manifest_path")
            .and_then(Json::as_str)
            .map(Path::new)
            .and_then(Path::parent)
            .and_then(|dir| dir.strip_prefix(root).ok().or(Some(dir)))
            .and_then(Path::file_name)
            .map_or_else(|| "?".to_owned(), |n| n.to_string_lossy().into_owned());
        let span = message
            .get("message")
            .and_then(|m| m.get("spans"))
            .and_then(Json::as_array)
            .and_then(|spans| spans.first())
            .map(|s| {
                format!(
                    "{}:{}:{}",
                    s.get("file_name").and_then(Json::as_str).unwrap_or(""),
                    number(s.get("line_start")),
                    number(s.get("column_start"))
                )
            })
            .unwrap_or_default();
        if seen.insert((krate.clone(), lint.to_owned(), span)) {
            *counts
                .entry(krate)
                .or_default()
                .entry(lint.to_owned())
                .or_default() += 1;
        }
    }
    Ok(counts)
}

/// 메시지가 라이브러리 대상(`lib`·`rlib`·`proc-macro` …)에서 나왔는가.
fn is_library(message: &Json) -> bool {
    message
        .get("target")
        .and_then(|t| t.get("kind"))
        .and_then(Json::as_array)
        .is_some_and(|kinds| {
            kinds
                .iter()
                .filter_map(Json::as_str)
                .any(|k| k != "bin" && k != "example" && k != "test" && k != "bench")
        })
}

fn number(value: Option<&Json>) -> String {
    match value {
        Some(Json::Number(n)) => n.clone(),
        _ => String::new(),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) increases: Vec<String>,
    pub(crate) decreases: Vec<String>,
}

pub(crate) fn compare(baseline: &Counts, current: &Counts) -> Report {
    let mut report = Report::default();
    let crates: BTreeSet<&String> = baseline.keys().chain(current.keys()).collect();
    for krate in crates {
        for lint in LINTS {
            let get = |c: &Counts| {
                c.get(krate)
                    .and_then(|m| m.get(*lint))
                    .copied()
                    .unwrap_or(0)
            };
            let (before, now) = (get(baseline), get(current));
            let line = format!("{krate} {lint}: {before} → {now}");
            if now > before {
                report.increases.push(line);
            } else if now < before {
                report.decreases.push(line);
            }
        }
    }
    report
}

/// 기준선 파일: `[크레이트]` 아래 `린트 = 수`. 0 은 적지 않는다.
pub(crate) fn render(counts: &Counts) -> String {
    let mut out = String::from(
        "# cargo xtask lint-ratchet 기준선 (이슈 #63). 손으로 늘리지 않는다.\n\
         # 줄였으면 `cargo xtask lint-ratchet --update` 로 낮춘다.\n",
    );
    for (krate, lints) in counts {
        let nonzero: Vec<_> = lints.iter().filter(|(_, n)| **n > 0).collect();
        if nonzero.is_empty() {
            continue;
        }
        out.push_str(&format!("\n[{krate}]\n"));
        for (lint, n) in nonzero {
            out.push_str(&format!("{lint} = {n}\n"));
        }
    }
    out
}

pub(crate) fn parse(text: &str) -> Result<Counts, String> {
    let mut counts = Counts::new();
    let mut section: Option<String> = None;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = Some(name.trim().to_owned());
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("{}행: `키 = 수` 가 아니다", index + 1));
        };
        let Some(krate) = &section else {
            return Err(format!("{}행: [크레이트] 아래에 있어야 한다", index + 1));
        };
        let n: u64 = value
            .trim()
            .parse()
            .map_err(|_| format!("{}행: 수가 아니다", index + 1))?;
        counts
            .entry(krate.clone())
            .or_default()
            .insert(key.trim().to_owned(), n);
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(items: &[(&str, &str, u64)]) -> Counts {
        let mut c = Counts::new();
        for (k, l, n) in items {
            c.entry((*k).into()).or_default().insert((*l).into(), *n);
        }
        c
    }

    #[test]
    fn increase_is_caught_and_decrease_reported() {
        let base = counts(&[("wz-core", "unwrap_used", 3), ("wz-db", "panic", 1)]);
        let now = counts(&[("wz-core", "unwrap_used", 4), ("wz-new", "expect_used", 1)]);
        let report = compare(&base, &now);
        assert_eq!(
            report.increases,
            ["wz-core unwrap_used: 3 → 4", "wz-new expect_used: 0 → 1"]
        );
        assert_eq!(report.decreases, ["wz-db panic: 1 → 0"]);
    }

    #[test]
    fn baseline_round_trips_and_skips_zeros() {
        let c = counts(&[("wz-cli", "print_stdout", 120), ("wz-core", "panic", 0)]);
        let text = render(&c);
        assert!(!text.contains("wz-core"));
        let back = parse(&text).unwrap();
        assert_eq!(back, counts(&[("wz-cli", "print_stdout", 120)]));
        assert!(parse("unwrap_used = 1").is_err());
        assert!(parse("[a]\nunwrap_used = x").is_err());
    }

    #[test]
    fn counts_clippy_json_once_per_span() {
        let root = Path::new("/r");
        let msg_kind = |file: &str, line: u32, code: &str, kind: &str| {
            format!(
                r#"{{"reason":"compiler-message","manifest_path":"/r/crates/wz-core/Cargo.toml","target":{{"kind":["{kind}"]}},"message":{{"code":{{"code":"{code}"}},"spans":[{{"file_name":"{file}","line_start":{line},"column_start":5}}]}}}}"#
            )
        };
        let msg = |file: &str, line: u32, code: &str| msg_kind(file, line, code, "lib");
        let stdout = [
            msg("a.rs", 1, "clippy::unwrap_used"),
            msg("a.rs", 1, "clippy::unwrap_used"), // 바이너리가 같은 파일을 다시 컴파일
            msg("a.rs", 2, "clippy::unwrap_used"),
            msg("a.rs", 3, "clippy::needless_return"),
            msg("a.rs", 4, "clippy::print_stdout"),
            msg_kind("main.rs", 5, "clippy::print_stdout", "bin"), // 바이너리 출력은 세지 않는다
            msg_kind("main.rs", 6, "clippy::unwrap_used", "bin"),
            r#"{"reason":"build-finished","success":true}"#.to_owned(),
        ]
        .join("\n");
        let c = count_messages(&stdout, root).unwrap();
        assert_eq!(
            c,
            counts(&[
                ("wz-core", "unwrap_used", 3),
                ("wz-core", "print_stdout", 1),
            ])
        );
    }
}
