//! `WzComparerR2.Updater` 파일 로직을 C# 참조 구현과 대조한다.
//!
//! 합성 zip(`updater_fixture.zip`)과 초기 설치 트리를 같은 fixture 에서
//! 만들고, C# `UpdaterReference`(원본 `Program.cs` 에서 프로세스 종료/
//! WinForms 만 뺀 것)가 실제로 적용한 결과 트리와 Rust 계획의 예측 트리를
//! `상대 경로 → SHA-256` 으로 비교한다.
//!
//! `../evil.txt` zip 은 양쪽 모두 거부해야 한다. .NET 은
//! `IOException: Extracting Zip entry would have resulted in a file outside...`
//! 를 던지고, Rust 는 [`UpdaterError::UnsafeEntry`] 를 돌려준다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};
use wz_db::updater::{build_plan, target_sub_folder, UpdaterError};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture(name: &str) -> Value {
    let path = fixture_dir().join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("fixture 를 읽을 수 없습니다: {}", path.display()));
    serde_json::from_str(&text).expect("fixture JSON 파싱 실패")
}

fn seed(fixture: &Value, root: &Path) {
    for item in fixture["initial_files"].as_array().expect("initial_files") {
        let rel = item["path"].as_str().expect("path");
        let content = item["content"].as_str().expect("content");
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("부모 디렉터리")).unwrap();
        std::fs::write(path, content.as_bytes()).unwrap();
    }
}

fn digest_tree(root: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, rel: &str, out: &mut BTreeMap<String, String>) {
        let dir = if rel.is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel)
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let child = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            let path = entry.path();
            if path.is_dir() {
                walk(root, &child, out);
            } else if path.is_file() {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(child, format!("{:x}", Sha256::digest(&bytes)));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, "", &mut out);
    out
}

#[test]
fn target_folder_matches_reference_switch() {
    assert_eq!(target_sub_folder("4"), Some("net462"));
    assert_eq!(target_sub_folder("6"), Some("net6.0-windows"));
    assert_eq!(target_sub_folder("8"), Some("net8.0-windows"));
    assert_eq!(target_sub_folder("7"), None);
}

#[test]
fn plan_predicts_csharp_result_tree() {
    let fixture = fixture("updater_fixture.json");
    let zip = fixture_dir().join(fixture["zip"].as_str().unwrap());
    let version = fixture["version"].as_str().unwrap();

    let temp = tempfile::tempdir().unwrap();
    seed(&fixture, temp.path());
    let existing = digest_tree(temp.path());

    let plan = build_plan(&zip, temp.path(), version).expect("계획 생성");
    assert_eq!(plan.target_sub_folder, "net8.0-windows");
    assert_eq!(plan.installs.len(), 6, "설치 대상 파일 수");
    assert_eq!(
        plan.ignored,
        vec!["net6.0-windows/ignored.txt", "readme-root.txt"]
    );
    assert_eq!(plan.deletions.len(), 7, "삭제 대상 파일 수");
    assert_eq!(plan.backups.len(), 9, "삭제 7 + 덮어쓰기 2");

    // 단계 순서: validate → extract → backup* → delete* → install* → cleanup.
    assert!(matches!(
        plan.steps.first(),
        Some(wz_db::updater::PlanStep::Validate { .. })
    ));
    assert!(matches!(
        plan.steps.get(1),
        Some(wz_db::updater::PlanStep::Extract { .. })
    ));
    assert!(matches!(
        plan.steps.last(),
        Some(wz_db::updater::PlanStep::Cleanup { .. })
    ));
    let first_install = plan
        .steps
        .iter()
        .position(|step| matches!(step, wz_db::updater::PlanStep::Install { .. }))
        .expect("install 단계");
    let last_delete = plan
        .steps
        .iter()
        .rposition(|step| matches!(step, wz_db::updater::PlanStep::Delete { .. }))
        .expect("delete 단계");
    assert!(last_delete < first_install, "삭제가 설치보다 먼저");

    // 실패 시 설치 파일을 먼저 지우고, 백업을 역순으로 복원한다.
    assert!(matches!(
        plan.rollback_steps.first(),
        Some(wz_db::updater::RollbackStep::Remove { .. })
    ));
    assert!(matches!(
        plan.rollback_steps.last(),
        Some(wz_db::updater::RollbackStep::Restore { .. })
    ));

    let predicted = plan.predicted_files(&existing);
    let expected: BTreeMap<String, String> = fixture["expected"]
        .as_object()
        .expect("expected")
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
        .collect();
    assert_eq!(predicted, expected);

    // 계획은 실제 파일을 변경하지 않는다.
    assert_eq!(digest_tree(temp.path()), existing);
}

#[test]
fn rejects_zip_slip_like_dotnet() {
    let fixture = fixture("updater_unsafe_fixture.json");
    let zip = fixture_dir().join(fixture["zip"].as_str().unwrap());
    let temp = tempfile::tempdir().unwrap();
    seed(&fixture, temp.path());

    let error = build_plan(&zip, temp.path(), "8").expect_err("탈출 엔트리는 거부");
    assert!(
        matches!(error, UpdaterError::UnsafeEntry(ref name) if name == "../evil.txt"),
        "{error}"
    );
    // 거부된 계획은 아무 파일도 만들지 않는다.
    assert_eq!(digest_tree(temp.path()).len(), 1);
}
