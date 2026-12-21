//! `cargo xtask` — 저장소 고정 검증 CLI (WzComparerR2-rs 에서 이식, 이슈 #56).
//!
//! 셸 스크립트 대신 Rust 로 두는 이유:
//!
//! * Windows/macOS/Linux 에서 같은 명령이 돈다.
//! * 검증 규칙이 코드라서 리뷰·테스트가 된다.
//! * `cargo xtask gate` 하나로 "머지 가능" 판정을 재현할 수 있다.
//!
//! 명령:
//!
//! * `gate` — verify-arch → fmt → clippy(-D warnings) → lint-ratchet → test → doc → cargo deny bans
//!   (설치돼 있을 때) → wz-gui fmt·clippy(·Windows 에서 test)
//! * `verify-arch` — 크레이트 경계·추적 금지 파일 검사
//! * `verify-deny-cases` — 경계 위반 사례를 worktree 에서 재현해 규칙이 막는지 검사
//! * `lint-ratchet` — 패닉·출력 린트 수가 기준선보다 늘지 않았는지 검사(`--update` 는 낮추기만)

#![allow(clippy::print_stdout, clippy::print_stderr)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod arch;
mod deny_cases;
mod gate;
mod json;
mod lexer;
mod ratchet;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        Some("gate") => gate::run(),
        Some("verify-arch") => arch::run(),
        Some("lint-ratchet") => ratchet::run(&args[1..]),
        Some("verify-deny-cases") => deny_cases::run(),
        Some("help" | "--help" | "-h") | None => {
            print_help();
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("알 수 없는 명령: {other}\n");
            print_help();
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "wz xtask

사용법:
  cargo xtask gate            # 머지 전 전체 검증
  cargo xtask verify-arch     # 크레이트 경계·추적 금지 파일 검사
  cargo xtask lint-ratchet [--update]
                              # unwrap·expect·panic·print 수가 기준선보다 늘지 않았는지
  cargo xtask verify-deny-cases
                              # 경계 위반 사례를 worktree 에서 재현해 cargo deny·verify-arch 가 막는지
  cargo xtask help            # 이 도움말"
    );
}
