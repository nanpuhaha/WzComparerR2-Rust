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

    /// 바이트를 산출물로 만든다. 상한을 넘으면 `<sha256>.<ext>` 로 쓴다.
    ///
    /// # Errors
    ///
    /// 디렉터리를 만들거나 파일을 쓰지 못하면 [`crate::ErrorCode::Internal`].
    pub fn store(&self, bytes: &[u8], mime: &str, extension: &str) -> Result<Artifact, AppError> {
        let sha256 = hex(&Sha256::digest(bytes));
        let location = if bytes.len() <= self.inline_limit {
            ArtifactLocation::Inline {
                base64: crate::base64::encode(bytes),
            }
        } else {
            let path = self.dir.join(format!("{sha256}.{extension}"));
            write_once(&self.dir, &path, bytes)?;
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

fn write_once(dir: &Path, path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if path.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)
        .map_err(|err| AppError::internal(format!("산출물 디렉터리 생성 실패: {err}")))?;
    // 반쯤 쓴 파일이 보이지 않게 호출마다 따로 만든 임시 파일에 쓰고 옮긴다.
    // 이름은 프로세스 ID + 프로세스 안 일련번호이고 `create_new` 로 열어 겹치면 실패한다.
    let temp = unique_temp(path)?;
    let written = std::fs::write(&temp.path, bytes);
    if let Err(err) = written {
        let _ = std::fs::remove_file(&temp.path);
        return Err(AppError::internal(format!("산출물 쓰기 실패: {err}")));
    }
    match std::fs::rename(&temp.path, path) {
        Ok(()) => Ok(()),
        // 같은 내용을 다른 호출이 먼저 옮겼다(Windows 는 대상이 있으면 rename 이 실패한다).
        // 이름이 내용 해시이므로 그 파일을 그대로 쓴다.
        Err(_) if path.is_file() => {
            let _ = std::fs::remove_file(&temp.path);
            Ok(())
        }
        Err(err) => {
            let _ = std::fs::remove_file(&temp.path);
            Err(AppError::internal(format!("산출물 이동 실패: {err}")))
        }
    }
}

struct TempFile {
    path: PathBuf,
}

fn unique_temp(path: &Path) -> Result<TempFile, AppError> {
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
            Ok(_) => return Ok(TempFile { path: candidate }),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(AppError::internal(format!(
                    "산출물 임시 파일 생성 실패: {err}"
                )));
            }
        }
    }
    Err(AppError::internal("산출물 임시 파일 이름을 고르지 못했다"))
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
