//! `WzComparerR2.Updater` 의 **순수 파일 로직**을 macOS에서 검증 가능한
//! 계획(plan)으로 옮긴 것.
//!
//! 원본 `WzComparerR2.Updater/Program.cs` 는 WinForms `MessageBox`,
//! `Process.Kill`, `Process.Start` 를 섞어 놓아 그대로는 이식할 수 없다.
//! 여기서는 그중 **파일 시스템에만 닿는 부분**을 재현한다.
//!
//! 1. `GetTargetSubFolder(dotNetVersion)` — `4`/`6`/`8` → `net462`/
//!    `net6.0-windows`/`net8.0-windows`, 그 외는 미지원.
//! 2. zip 엔트리를 `UpdateTemp` 로 풀되 **경로 탈출을 먼저 거부**한다.
//! 3. `Lib`/`Plugin`/`runtimes` 아래 `.dll`/`.json` 과 설치 루트의
//!    `WzComparerR2.*` 파일을 지운 뒤, `<target>/` 아래 파일/디렉터리를
//!    설치 루트로 옮긴다.
//!
//! # 원본과 다른 점
//!
//! - 원본은 삭제 전 **백업이 없고**, 예외가 나면 zip/`UpdateTemp` 만 지운 뒤
//!   `Process.Start` 로 재시작한다. 즉 실패 시 설치가 반쯤 갱신된 채 남을 수
//!   있다. 이 모듈은 삭제/교체 대상의 SHA-256 을 `backups` 로 남기고
//!   `rollback_steps` 를 역순으로 제시한다 (계획일 뿐, 적용은 하지 않는다).
//! - 프로세스 종료(`WzComparerR2`, `WzComparerR2.anycpu`)와 `.exe` 실행은
//!   Windows 전용이므로 계획에서 제외한다 (`docs/updater.md`).
//!
//! CLI `wz updater-plan` 은 이 계획을 출력만 하고 **파일을 변경하지 않는다**.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

/// 삭제 대상 최상위 디렉터리. 원본 `directoriesToDelete`.
pub const PRUNE_DIRS: [&str; 3] = ["Lib", "Plugin", "runtimes"];

/// 설치 루트에서 지우는 파일 이름. 원본은 `OrdinalIgnoreCase` 로 비교한다.
pub const ROOT_DELETABLE_FILES: [&str; 6] = [
    "WzComparerR2.exe",
    "WzComparerR2.exe.config",
    "WzComparerR2.dll",
    "WzComparerR2.dll.config",
    "WzComparerR2.deps.json",
    "WzComparerR2.runtimeconfig.json",
];

/// `GetTargetSubFolder(dotNetVersion)`.
pub fn target_sub_folder(version_arg: &str) -> Option<&'static str> {
    match version_arg {
        "4" => Some("net462"),
        "6" => Some("net6.0-windows"),
        "8" => Some("net8.0-windows"),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileDigest {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArchiveEntry {
    /// zip 안의 원래 이름 (`/` 구분자).
    pub entry: String,
    /// 정규화된 상대 경로. 탈출/절대/드라이브/심볼릭 링크는 사전에 거부된다.
    pub path: String,
    /// 대상 서브폴더 아래라면 설치 루트 기준 상대 경로.
    pub dest: Option<String>,
    pub size: u64,
    pub sha256: String,
}

/// 실행 순서가 있는 계획 단계.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PlanStep {
    /// 모든 엔트리의 경로/중복/심볼릭 링크/암호화 검사를 먼저 한다.
    Validate {
        entries: usize,
    },
    /// zip 전체를 `UpdateTemp` 로 푼다 (원본과 동일).
    Extract {
        staging: String,
        files: usize,
    },
    /// 삭제/교체 대상의 SHA-256 을 보관한다 (원본에는 없는 안전장치).
    Backup {
        path: String,
        sha256: String,
    },
    Delete {
        path: String,
        reason: String,
    },
    Install {
        source: String,
        dest: String,
        sha256: String,
        replaces: bool,
    },
    Cleanup {
        staging: String,
        backup: String,
    },
}

/// 실패 시 역순으로 실행할 복구 단계.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum RollbackStep {
    Restore { path: String, sha256: String },
    Remove { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdatePlan {
    pub version_arg: String,
    pub target_sub_folder: String,
    pub archive: PathBuf,
    pub install_root: PathBuf,
    /// 설치 대상(`<target>/` 아래) 엔트리.
    pub installs: Vec<ArchiveEntry>,
    /// 대상 밖이라 무시되는 엔트리의 정규화 경로.
    pub ignored: Vec<String>,
    /// 원본 규칙으로 지울 기존 파일.
    pub deletions: Vec<FileDigest>,
    /// 삭제/교체할 기존 파일의 백업 목록.
    pub backups: Vec<FileDigest>,
    /// 정상 경로의 단계 순서.
    pub steps: Vec<PlanStep>,
    /// 실패 시 `steps` 를 되돌리는 역순 목록.
    pub rollback_steps: Vec<RollbackStep>,
}

impl UpdatePlan {
    /// 현재 설치 트리의 `상대 경로 → SHA-256` 을 받아 갱신 후 트리를 예측한다.
    ///
    /// 이 함수는 파일을 건드리지 않는다. C# 참조 구현과 결과 트리를
    /// 대조할 때 쓴다.
    pub fn predicted_files(&self, existing: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut out = existing.clone();
        for deletion in &self.deletions {
            out.remove(&deletion.path);
        }
        for install in &self.installs {
            let Some(dest) = &install.dest else {
                continue;
            };
            out.insert(dest.clone(), install.sha256.clone());
        }
        out
    }
}

#[derive(Debug)]
pub enum UpdaterError {
    UnsupportedVersion(String),
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    UnsafeEntry(String),
    SymlinkEntry(String),
    EncryptedEntry(String),
    DuplicateEntry(String),
    MissingTargetFolder(String),
}

impl std::fmt::Display for UpdaterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpdaterError::UnsupportedVersion(v) => {
                write!(f, "지원하지 않는 .NET 버전입니다: {v} (4|6|8)")
            }
            UpdaterError::Io(e) => write!(f, "io: {e}"),
            UpdaterError::Zip(e) => write!(f, "zip: {e}"),
            UpdaterError::UnsafeEntry(name) => {
                write!(f, "zip 엔트리가 설치 루트를 벗어납니다: {name}")
            }
            UpdaterError::SymlinkEntry(name) => {
                write!(f, "zip 엔트리가 심볼릭 링크입니다: {name}")
            }
            UpdaterError::EncryptedEntry(name) => {
                write!(f, "암호화된 zip 엔트리는 지원하지 않습니다: {name}")
            }
            UpdaterError::DuplicateEntry(name) => {
                write!(f, "zip 엔트리가 중복됩니다: {name}")
            }
            UpdaterError::MissingTargetFolder(name) => {
                write!(f, "zip 안에 대상 서브폴더가 없습니다: {name}")
            }
        }
    }
}

impl std::error::Error for UpdaterError {}

impl From<std::io::Error> for UpdaterError {
    fn from(value: std::io::Error) -> Self {
        UpdaterError::Io(value)
    }
}

impl From<zip::result::ZipError> for UpdaterError {
    fn from(value: zip::result::ZipError) -> Self {
        UpdaterError::Zip(value)
    }
}

/// 원본 업데이터의 파일 로직을 **적용하지 않고** 계획으로 만든다.
pub fn build_plan(
    archive_path: &Path,
    install_root: &Path,
    version_arg: &str,
) -> Result<UpdatePlan, UpdaterError> {
    let Some(target) = target_sub_folder(version_arg) else {
        return Err(UpdaterError::UnsupportedVersion(version_arg.to_string()));
    };

    let file = File::open(archive_path)?;
    let mut archive = zip::ZipArchive::new(file)?;

    let mut installs = Vec::new();
    let mut ignored = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut target_present = false;

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let raw_name = entry.name()?.to_string();
        let path = normalize_entry(&raw_name)?;

        if entry.encrypted() {
            return Err(UpdaterError::EncryptedEntry(raw_name));
        }
        if is_symlink(entry.unix_mode()) {
            return Err(UpdaterError::SymlinkEntry(raw_name));
        }
        if entry.is_dir() {
            if path == target || path.starts_with(&format!("{target}/")) {
                target_present = true;
            }
            continue;
        }

        // 대소문자 무시 파일 시스템(Windows/macOS 기본)에서 같은 경로가 두 번
        // 나오면 `ZipFile.ExtractToDirectory` 가 두 번째에서 실패한다.
        let key = path.to_lowercase();
        if !seen.insert(key) {
            return Err(UpdaterError::DuplicateEntry(path));
        }

        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        let digest = sha256(&bytes);
        let (dest, _target_dir_entry) = split_target(&path, target);
        if dest.is_some() {
            target_present = true;
        } else {
            ignored.push(path.clone());
        }
        installs.push(ArchiveEntry {
            entry: raw_name,
            path,
            dest,
            size: bytes.len() as u64,
            sha256: digest,
        });
    }

    if !target_present {
        return Err(UpdaterError::MissingTargetFolder(target.to_string()));
    }

    installs.sort_by(|a, b| a.path.cmp(&b.path));
    ignored.sort();
    let applied: Vec<ArchiveEntry> = installs
        .iter()
        .filter(|entry| entry.dest.is_some())
        .cloned()
        .collect();

    let existing = scan_files(install_root);
    let mut deletions = Vec::new();
    let mut backup_targets: BTreeMap<String, String> = BTreeMap::new();

    // 1) Lib/Plugin/runtimes 아래 .dll/.json — 원본 순서대로.
    for dir in PRUNE_DIRS {
        let prefix = format!("{dir}/");
        for (rel, abs) in &existing {
            if !rel.starts_with(&prefix) {
                continue;
            }
            if has_extension(rel, &[".dll", ".json"]) {
                let digest = digest_file(rel, abs)?;
                backup_targets.insert(rel.clone(), digest.sha256.clone());
                deletions.push(digest);
            }
        }
    }

    // 2) 설치 루트의 WzComparerR2.* 파일 — 대소문자 무시.
    for (rel, abs) in &existing {
        if rel.contains('/') {
            continue;
        }
        if ROOT_DELETABLE_FILES
            .iter()
            .any(|name| name.eq_ignore_ascii_case(rel))
        {
            let digest = digest_file(rel, abs)?;
            backup_targets.insert(rel.clone(), digest.sha256.clone());
            deletions.push(digest);
        }
    }
    deletions.sort_by(|a, b| a.path.cmp(&b.path));
    // 같은 파일이 두 규칙에 걸릴 수 있다 (예: runtimes 아래 WzComparerR2.dll).
    deletions.dedup_by(|a, b| a.path == b.path);

    // 3) 설치가 덮어쓰는 기존 파일도 백업한다 (원본은 Delete 후 Move).
    for install in &applied {
        let Some(dest) = &install.dest else {
            continue;
        };
        if backup_targets.contains_key(dest) {
            continue;
        }
        if let Some(abs) = existing.get(dest) {
            let digest = digest_file(dest, abs)?;
            backup_targets.insert(dest.clone(), digest.sha256.clone());
        }
    }

    let backups: Vec<FileDigest> = backup_targets
        .into_iter()
        .map(|(path, sha256)| {
            let size = existing
                .get(&path)
                .and_then(|abs| std::fs::metadata(abs).ok())
                .map(|m| m.len())
                .unwrap_or(0);
            FileDigest { path, size, sha256 }
        })
        .collect();

    let mut steps = Vec::new();
    steps.push(PlanStep::Validate {
        entries: installs.len(),
    });
    steps.push(PlanStep::Extract {
        staging: "UpdateTemp".to_string(),
        files: installs.len(),
    });
    for backup in &backups {
        steps.push(PlanStep::Backup {
            path: backup.path.clone(),
            sha256: backup.sha256.clone(),
        });
    }
    for deletion in &deletions {
        steps.push(PlanStep::Delete {
            path: deletion.path.clone(),
            reason: delete_reason(&deletion.path, target),
        });
    }
    for install in &applied {
        let Some(dest) = &install.dest else {
            continue;
        };
        steps.push(PlanStep::Install {
            source: install.path.clone(),
            dest: dest.clone(),
            sha256: install.sha256.clone(),
            replaces: existing.contains_key(dest),
        });
    }
    steps.push(PlanStep::Cleanup {
        staging: "UpdateTemp".to_string(),
        backup: "UpdateBackup".to_string(),
    });

    let mut rollback_steps = Vec::new();
    for install in &applied {
        let Some(dest) = &install.dest else {
            continue;
        };
        rollback_steps.push(RollbackStep::Remove { path: dest.clone() });
    }
    for backup in backups.iter().rev() {
        rollback_steps.push(RollbackStep::Restore {
            path: backup.path.clone(),
            sha256: backup.sha256.clone(),
        });
    }

    Ok(UpdatePlan {
        version_arg: version_arg.to_string(),
        target_sub_folder: target.to_string(),
        archive: archive_path.to_path_buf(),
        install_root: install_root.to_path_buf(),
        installs: applied,
        ignored,
        deletions,
        backups,
        steps,
        rollback_steps,
    })
}

fn split_target(path: &str, target: &str) -> (Option<String>, bool) {
    let (first, rest) = match path.split_once('/') {
        Some((first, rest)) => (first, Some(rest)),
        None => (path, None),
    };
    if first != target {
        return (None, false);
    }
    match rest {
        Some(rest) if !rest.is_empty() => (Some(rest.to_string()), false),
        // `net8.0-windows/` 디렉터리 엔트리 자체는 설치 파일이 아니다.
        _ => (None, true),
    }
}

fn delete_reason(path: &str, _target: &str) -> String {
    if !path.contains('/') {
        return "root_deletable_file".to_string();
    }
    "dll_json_under_prune_dir".to_string()
}

fn has_extension(path: &str, exts: &[&str]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    exts.iter().any(|ext| lower.ends_with(ext))
}

/// zip 엔트리 이름을 안전한 상대 경로로 정규화한다.
///
/// 거부: 빈 이름, NUL, 절대 경로, Windows 드라이브, `..` 컴포넌트.
/// `\\` 는 `/` 로 취급한다 (Windows zip 도구가 섞어 쓰는 경우 방어).
fn normalize_entry(name: &str) -> Result<String, UpdaterError> {
    if name.is_empty() || name.contains('\0') {
        return Err(UpdaterError::UnsafeEntry(name.to_string()));
    }
    let name = name.replace('\\', "/");
    if name.starts_with('/') {
        return Err(UpdaterError::UnsafeEntry(name));
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(UpdaterError::UnsafeEntry(name));
    }
    let mut parts = Vec::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(UpdaterError::UnsafeEntry(name)),
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err(UpdaterError::UnsafeEntry(name));
    }
    Ok(parts.join("/"))
}

fn is_symlink(mode: Option<u32>) -> bool {
    mode.is_some_and(|mode| mode & 0o170000 == 0o120000)
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn digest_file(rel: &str, path: &Path) -> Result<FileDigest, UpdaterError> {
    let bytes = std::fs::read(path)?;
    Ok(FileDigest {
        path: rel.to_string(),
        size: bytes.len() as u64,
        sha256: sha256(&bytes),
    })
}

/// 설치 루트 아래 일반 파일을 `상대 경로 → 절대 경로` 로 모은다.
fn scan_files(root: &Path) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    walk(root, "", &mut out);
    out
}

fn walk(root: &Path, rel: &str, out: &mut BTreeMap<String, PathBuf>) {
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
        let child_rel = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            // 심볼릭 링크 디렉터리는 따라가지 않는다 (순환/루트 탈출 방지).
            if entry.path().is_file() {
                out.insert(child_rel, entry.path());
            }
            continue;
        }
        if meta.is_dir() {
            walk(root, &child_rel, out);
        } else if meta.is_file() {
            out.insert(child_rel, entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_sub_folder_matches_original_switch() {
        assert_eq!(target_sub_folder("4"), Some("net462"));
        assert_eq!(target_sub_folder("6"), Some("net6.0-windows"));
        assert_eq!(target_sub_folder("8"), Some("net8.0-windows"));
        assert_eq!(target_sub_folder("5"), None);
        assert_eq!(target_sub_folder(""), None);
    }

    #[test]
    fn rejects_path_traversal() {
        for name in [
            "../evil.txt",
            "a/../../evil.txt",
            "..\\evil.txt",
            "/etc/passwd",
            "C:/windows/system32/x.dll",
            "C:evil.txt",
            "a\0b",
        ] {
            assert!(normalize_entry(name).is_err(), "{name}");
        }
        assert_eq!(normalize_entry("a//b/./c").unwrap(), "a/b/c");
        assert_eq!(
            normalize_entry("net8.0-windows/").unwrap(),
            "net8.0-windows"
        );
    }

    #[test]
    fn splits_only_entries_under_target() {
        assert_eq!(
            split_target("net8.0-windows/a/b.dll", "net8.0-windows"),
            (Some("a/b.dll".to_string()), false)
        );
        assert_eq!(
            split_target("net8.0-windows", "net8.0-windows"),
            (None, true)
        );
        assert_eq!(
            split_target("net6.0-windows/a.dll", "net8.0-windows"),
            (None, false)
        );
    }

    #[test]
    fn extension_is_case_insensitive() {
        assert!(has_extension("Lib/x.DLL", &[".dll", ".json"]));
        assert!(!has_extension("Lib/a/b/Json", &[".dll", ".json"]));
        assert!(has_extension("Lib/a/b/x.Json", &[".dll", ".json"]));
    }
}
