//! `wz updater-plan` — 업데이터 파일 로직을 **계획만** 출력한다.
//!
//! 원본 `WzComparerR2.Updater` 는 Windows 에서 프로세스를 죽이고 zip 을 풀어
//! 파일을 교체한다. 이 명령은 같은 규칙(`targetSubFolder`, 삭제 대상,
//! zip 경로 탈출 거부, 설치 순서)을 계산해 보여 주기만 하며, 설치 루트를
//! 포함해 **어떤 파일도 변경하지 않는다**.

use std::path::Path;

use wz_db::updater::{build_plan, PlanStep};

pub fn cmd_updater_plan(
    zip: &Path,
    dest: &Path,
    dotnet_version: &str,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let plan = build_plan(zip, dest, dotnet_version)?;

    if json {
        println!("{}", serde_json::to_string_pretty(&plan)?);
        return Ok(());
    }

    println!(
        "대상: {} (zip: {})",
        plan.target_sub_folder,
        plan.archive.display()
    );
    println!("설치 루트: {}", plan.install_root.display());
    println!(
        "zip 파일 엔트리: {} (설치 {}, 무시 {})",
        plan.installs.len() + plan.ignored.len(),
        plan.installs.len(),
        plan.ignored.len()
    );
    println!(
        "삭제: {}  백업: {}  (백업/롤백은 원본에 없는 이 도구의 계획 단계)",
        plan.deletions.len(),
        plan.backups.len()
    );

    if !plan.deletions.is_empty() {
        println!("\n삭제 예정:");
        for file in &plan.deletions {
            println!("  {} ({} bytes)", file.path, file.size);
        }
    }
    if !plan.installs.is_empty() {
        println!("\n설치 예정:");
        for file in &plan.installs {
            println!(
                "  {} -> {} ({} bytes)",
                file.path,
                file.dest.as_deref().unwrap_or(""),
                file.size
            );
        }
    }
    if !plan.ignored.is_empty() {
        println!("\n무시(대상 서브폴더 밖):");
        for path in &plan.ignored {
            println!("  {path}");
        }
    }

    println!("\n단계:");
    for (index, step) in plan.steps.iter().enumerate() {
        let detail = match step {
            PlanStep::Validate { entries } => format!("엔트리 {entries}개 경로/중복 검사"),
            PlanStep::Extract { staging, files } => {
                format!("{staging} 로 zip {files}개 파일 해제")
            }
            PlanStep::Backup { path, sha256 } => {
                format!("{path} 백업 ({})", short(sha256))
            }
            PlanStep::Delete { path, reason } => format!("{path} 삭제 ({reason})"),
            PlanStep::Install {
                source,
                dest,
                sha256,
                replaces,
            } => format!(
                "{source} -> {dest} ({}, {})",
                short(sha256),
                if *replaces { "교체" } else { "신규" }
            ),
            PlanStep::Cleanup { staging, backup } => {
                format!("{staging} 정리, {backup} 보관")
            }
        };
        println!("  {:>2}. {detail}", index + 1);
    }

    if !plan.rollback_steps.is_empty() {
        println!("\n실패 시 롤백(역순):");
        for step in &plan.rollback_steps {
            println!("  {step:?}");
        }
    }

    println!("\n이 명령은 계획만 계산했습니다. 어떤 파일도 변경되지 않았습니다.");
    Ok(())
}

fn short(sha256: &str) -> &str {
    sha256.get(..12).unwrap_or(sha256)
}
