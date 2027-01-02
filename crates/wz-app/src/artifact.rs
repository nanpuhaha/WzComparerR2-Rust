//! 큰 결과물(이미지·소리·HTML). 출력 구조체에 바이트를 직접 넣지 않고 [`Artifact`] 를 넣는다.

use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::AppError;

/// 산출물 정책: 얼마나 작으면 응답에 바로 넣고, 아니면 어디에 쓸지.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactPolicy {
    /// 산출물 디렉터리. 파일 이름은 내용 해시라서 같은 요청을 반복해도 늘지 않는다.
    pub dir: PathBuf,
    /// 이 크기 이하면 응답에 Base64 로 넣는다.
    pub inline_limit: usize,
}

impl ArtifactPolicy {
    /// 응답에 바로 넣는 기본 상한(256 KiB).
    pub const DEFAULT_INLINE_LIMIT: usize = 256 * 1024;

    /// 디렉터리와 기본 상한으로 만든다.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            inline_limit: Self::DEFAULT_INLINE_LIMIT,
        }
    }

    /// 바이트를 산출물로 만든다. 상한을 넘으면 `<dir>/<sha256>.<ext>` 절대 경로로 쓴다.
    ///
    /// `extension` 은 ASCII 영숫자 1~16자만 받는다. 경로 구분자나 `..` 가 들어가 산출물 디렉터리
    /// 밖으로 나가는 일을 막는다.
    ///
    /// # Errors
    ///
    /// 확장자가 규칙에 맞지 않거나 디렉터리를 만들거나 파일을 쓰지 못하면
    /// [`crate::ErrorCode::Internal`].
    pub fn store(&self, bytes: &[u8], mime: &str, extension: &str) -> Result<Artifact, AppError> {
        if extension.is_empty()
            || extension.len() > 16
            || !extension.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(AppError::internal(format!(
                "산출물 확장자는 ASCII 영숫자 1~16자여야 한다: {extension:?}"
            )));
        }
        let sha256 = hex(&Sha256::digest(bytes));
        let location = if bytes.len() <= self.inline_limit {
            ArtifactLocation::Inline {
                base64: crate::base64::encode(bytes),
            }
        } else {
            let dir = std::path::absolute(&self.dir).map_err(|err| {
                AppError::artifact_io(format!(
                    "산출물 디렉터리를 절대 경로로 만들 수 없다: {}: {err}",
                    self.dir.display()
                ))
            })?;
            let path = dir.join(format!("{sha256}.{extension}"));
            write_once(&dir, &path, bytes)?;
            ArtifactLocation::File { path }
        };
        Ok(Artifact {
            mime: mime.to_owned(),
            bytes_len: bytes.len() as u64,
            sha256,
            location,
        })
    }
}

/// 결과물 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Artifact {
    /// MIME 타입(`image/png` …).
    pub mime: String,
    /// 바이트 수.
    pub bytes_len: u64,
    /// 내용 SHA-256(소문자 16진수).
    pub sha256: String,
    /// 내용이 있는 곳.
    pub location: ArtifactLocation,
}

/// 결과물의 위치.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArtifactLocation {
    /// 응답 안에 Base64 로.
    Inline {
        /// 표준 Base64(패딩 포함).
        base64: String,
    },
    /// 산출물 디렉터리의 파일.
    File {
        /// 절대 경로.
        path: PathBuf,
    },
}

/// JSON 으로 받은 산출물(연산 출력의 [`Artifact`])의 바이트를 읽는다. 응답 안의 Base64 를 풀거나
/// 산출물 파일을 읽고, 길이와 SHA-256 이 맞는지 확인한다. 데몬에 맡긴 연산의 결과를 GUI 가 읽을 때
/// 쓴다(#183).
///
/// # Errors
/// 형식이 맞지 않거나, 파일을 읽지 못하거나, 길이·해시가 다르면 [`AppError::artifact_io`].
pub fn read_artifact(value: &serde_json::Value) -> Result<Vec<u8>, AppError> {
    let field = |name: &str| value.get(name);
    let location =
        field("location").ok_or_else(|| AppError::artifact_io("산출물에 location 이 없다"))?;
    let bytes = match location.get("kind").and_then(serde_json::Value::as_str) {
        Some("inline") => location
            .get("base64")
            .and_then(serde_json::Value::as_str)
            .and_then(crate::base64::decode)
            .ok_or_else(|| AppError::artifact_io("산출물 Base64 를 풀 수 없다"))?,
        Some("file") => {
            let path = location
                .get("path")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| AppError::artifact_io("산출물 파일 경로가 없다"))?;
            std::fs::read(path)
                .map_err(|err| AppError::artifact_io(format!("산출물 {path}: {err}")))?
        }
        other => {
            return Err(AppError::artifact_io(format!(
                "모르는 산출물 위치: {other:?}"
            )))
        }
    };
    let len = field("bytes_len").and_then(serde_json::Value::as_u64);
    let sha = field("sha256").and_then(serde_json::Value::as_str);
    if len != Some(bytes.len() as u64) || sha != Some(hex(&Sha256::digest(&bytes)).as_str()) {
        return Err(AppError::artifact_io(
            "산출물 길이나 SHA-256 이 맞지 않는다",
        ));
    }
    Ok(bytes)
}

fn write_once(dir: &Path, path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    // 이름은 내용 해시다. 이미 있는 파일이 같은 바이트일 때만 그대로 쓰고, 다르면(손상·덮어씀)
    // 새로 써서 바꾼다.
    if path.is_file() && existing_matches(path, bytes) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)
        .map_err(|err| AppError::artifact_io(format!("산출물 디렉터리 생성 실패: {err}")))?;
    // 반쯤 쓴 파일이 보이지 않게 호출마다 따로 만든 임시 파일에 쓰고 옮긴다. 임시 파일은
    // `create_new` 로 만들고 그 핸들로만 쓴다 — 미리 놓인 링크를 따라가지 않는다.
    let (temp, mut file) = unique_temp(path)?;
    let written = std::io::Write::write_all(&mut file, bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(err) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(AppError::artifact_io(format!("산출물 쓰기 실패: {err}")));
    }
    match std::fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        // 같은 내용을 다른 호출이 먼저 옮겼다(Windows 는 대상이 있으면 rename 이 실패한다).
        Err(_) if path.is_file() && existing_matches(path, bytes) => {
            let _ = std::fs::remove_file(&temp);
            Ok(())
        }
        Err(err) => {
            let _ = std::fs::remove_file(&temp);
            Err(AppError::artifact_io(format!("산출물 이동 실패: {err}")))
        }
    }
}

fn existing_matches(path: &Path, bytes: &[u8]) -> bool {
    std::fs::read(path).is_ok_and(|existing| existing == bytes)
}

fn unique_temp(path: &Path) -> Result<(PathBuf, std::fs::File), AppError> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..16 {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let candidate = path.with_extension(format!("tmp-{}-{n}", std::process::id()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => {
                return Err(AppError::artifact_io(format!(
                    "산출물 임시 파일 생성 실패: {err}"
                )));
            }
        }
    }
    Err(AppError::artifact_io(
        "산출물 임시 파일 이름을 고르지 못했다",
    ))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_artifact_reads_inline_and_file_and_checks_the_hash() {
        let dir = tempfile::tempdir().unwrap();
        let policy = ArtifactPolicy {
            dir: dir.path().to_path_buf(),
            inline_limit: 4,
        };
        for bytes in [&b"abc"[..], b"0123456789"] {
            let artifact = policy
                .store(bytes, "application/octet-stream", "bin")
                .unwrap();
            let json = serde_json::to_value(&artifact).unwrap();
            assert_eq!(read_artifact(&json).unwrap(), bytes);
        }
        let mut bad = serde_json::to_value(policy.store(b"abc", "x/y", "bin").unwrap()).unwrap();
        bad["sha256"] = "00".into();
        assert!(read_artifact(&bad).is_err());
    }

    /// 산출물 파일을 쓰지 못한 오류는 `artifact_io` 로 표시되고, JSON 을 거쳐도 가를 수 있다(#198).
    #[test]
    fn write_failures_are_marked_as_artifact_io() {
        let dir = tempfile::tempdir().unwrap();
        // 산출물 폴더 자리에 파일이 있어 폴더를 만들 수 없다.
        let blocker = dir.path().join("not-a-dir");
        std::fs::write(&blocker, b"x").unwrap();
        let policy = ArtifactPolicy {
            dir: blocker,
            inline_limit: 0,
        };
        let err = policy.store(b"abc", "x/y", "bin").unwrap_err();
        assert!(err.is_artifact_io(), "{err:?}");
        let through_json: AppError =
            serde_json::from_value(serde_json::to_value(&err).unwrap()).unwrap();
        assert!(through_json.is_artifact_io());
        assert!(!AppError::internal("원본을 열지 못했다").is_artifact_io());
    }

    #[test]
    fn small_bytes_are_inline() {
        let dir = tempfile::tempdir().unwrap();
        let policy = ArtifactPolicy::new(dir.path());
        let artifact = policy.store(b"foo", "text/plain", "txt").unwrap();
        assert_eq!(
            artifact.location,
            ArtifactLocation::Inline {
                base64: "Zm9v".into()
            }
        );
        assert_eq!(
            artifact.sha256,
            "2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn large_bytes_go_to_a_content_named_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut policy = ArtifactPolicy::new(dir.path().join("out"));
        policy.inline_limit = 2;
        let first = policy.store(b"hello", "text/plain", "txt").unwrap();
        let second = policy.store(b"hello", "text/plain", "txt").unwrap();
        assert_eq!(first, second);
        let ArtifactLocation::File { path } = &first.location else {
            panic!("파일이어야 한다: {first:?}");
        };
        assert_eq!(std::fs::read(path).unwrap(), b"hello");
        assert_eq!(
            std::fs::read_dir(dir.path().join("out")).unwrap().count(),
            1
        );
    }

    #[test]
    fn rejects_path_like_extensions() {
        let dir = tempfile::tempdir().unwrap();
        let mut policy = ArtifactPolicy::new(dir.path());
        policy.inline_limit = 0;
        for bad in ["", "../x", "a/b", "png\\..", "p.ng", "aaaaaaaaaaaaaaaaa"] {
            let err = policy.store(b"x", "text/plain", bad).unwrap_err();
            assert_eq!(err.code, crate::ErrorCode::Internal, "{bad:?}");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn corrupted_existing_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let mut policy = ArtifactPolicy::new(dir.path());
        policy.inline_limit = 0;
        let first = policy.store(b"hello", "text/plain", "txt").unwrap();
        let ArtifactLocation::File { path } = &first.location else {
            panic!("파일이어야 한다");
        };
        assert!(path.is_absolute());
        std::fs::write(path, b"HELLO").unwrap();
        policy.store(b"hello", "text/plain", "txt").unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"hello");
    }

    #[test]
    fn concurrent_stores_of_the_same_bytes_all_succeed() {
        let dir = tempfile::tempdir().unwrap();
        let mut policy = ArtifactPolicy::new(dir.path().join("out"));
        policy.inline_limit = 0;
        let bytes = vec![7_u8; 1 << 20];
        let results: Vec<_> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..16)
                .map(|_| scope.spawn(|| policy.store(&bytes, "application/octet-stream", "bin")))
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for result in &results {
            assert_eq!(result.as_ref().unwrap(), results[0].as_ref().unwrap());
        }
        let entries: Vec<_> = std::fs::read_dir(dir.path().join("out"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1, "임시 파일이 남으면 안 된다: {entries:?}");
        let ArtifactLocation::File { path } = &results[0].as_ref().unwrap().location else {
            panic!("파일이어야 한다");
        };
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
