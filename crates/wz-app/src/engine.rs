//! 연산들이 공유하는 상태. 데몬에서는 오래 살아 캐시를 공유하고, CLI 에서는 호출 하나만 산다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use serde::Serialize;
use wz_core::WzArchive;

use crate::AppError;

/// Engine 설정.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineConfig {
    /// 열린 아카이브를 몇 개까지 들고 있을지. 넘으면 가장 오래 안 쓴 것부터 닫는다.
    pub max_open_archives: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            max_open_archives: 64,
        }
    }
}

/// 같은 파일이라도 크기나 수정 시각이 바뀌면(게임 패치) 다른 키가 되어 새로 연다.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ArchiveKey {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
    hash_version: u64,
}

#[derive(Debug)]
struct Slot {
    archive: Arc<WzArchive>,
    last_used: u64,
}

/// 공유 상태.
#[derive(Debug, Default)]
pub struct Engine {
    config: EngineConfig,
    archives: Mutex<HashMap<ArchiveKey, Slot>>,
    clock: AtomicU64,
    hits: AtomicU64,
    misses: AtomicU64,
}

/// [`Engine::stats`] 결과.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct EngineStats {
    /// 열려 있는 아카이브 수.
    pub open_archives: usize,
    /// 캐시 적중.
    pub archive_hits: u64,
    /// 캐시 실패(새로 연 횟수).
    pub archive_misses: u64,
}

impl Engine {
    /// 설정으로 만든다.
    #[must_use]
    pub fn new(config: EngineConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// 아카이브를 연다. 같은 파일(경로·크기·수정 시각·hashVersion)이면 열린 것을 재사용한다.
    ///
    /// `hash_version` 이 0 이면 자동 검출한다(`WzArchive::open_with_hash_version` 과 같다).
    ///
    /// # Errors
    ///
    /// 파일이 없거나 포맷을 읽지 못하면 [`AppError`].
    pub fn archive(&self, path: &Path, hash_version: u64) -> Result<Arc<WzArchive>, AppError> {
        let key = archive_key(path, hash_version)?;
        let tick = self.clock.fetch_add(1, Ordering::Relaxed);

        if let Some(slot) = self.lock().get_mut(&key) {
            slot.last_used = tick;
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Ok(Arc::clone(&slot.archive));
        }

        // 여는 동안 락을 쥐지 않는다. 같은 파일을 동시에 처음 열면 둘 다 열고 하나만 남는다.
        let archive = Arc::new(WzArchive::open_with_hash_version(&key.path, hash_version)?);
        self.misses.fetch_add(1, Ordering::Relaxed);

        let mut archives = self.lock();
        let slot = archives.entry(key).or_insert(Slot {
            archive,
            last_used: tick,
        });
        let archive = Arc::clone(&slot.archive);
        evict(&mut archives, self.config.max_open_archives);
        Ok(archive)
    }

    /// 열린 아카이브를 모두 닫는다(게임 패치 직전 `reload`).
    pub fn close_all(&self) {
        self.lock().clear();
    }

    /// 캐시 통계.
    #[must_use]
    pub fn stats(&self) -> EngineStats {
        EngineStats {
            open_archives: self.lock().len(),
            archive_hits: self.hits.load(Ordering::Relaxed),
            archive_misses: self.misses.load(Ordering::Relaxed),
        }
    }

    /// 연산이 패닉해 락이 오염돼도 캐시 자체는 일관적이다(삽입·삭제만 한다). 데몬이 계속 돌도록
    /// 오염을 무시하고 계속 쓴다.
    fn lock(&self) -> MutexGuard<'_, HashMap<ArchiveKey, Slot>> {
        self.archives
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn archive_key(path: &Path, hash_version: u64) -> Result<ArchiveKey, AppError> {
    let path = std::fs::canonicalize(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            AppError::not_found(format!("파일이 없다: {}", path.display()))
        } else {
            AppError::internal(format!("경로를 확인할 수 없다: {}: {err}", path.display()))
        }
    })?;
    let metadata = std::fs::metadata(&path)
        .map_err(|err| AppError::internal(format!("{}: {err}", path.display())))?;
    Ok(ArchiveKey {
        len: metadata.len(),
        modified: metadata.modified().ok(),
        path,
        hash_version,
    })
}

fn evict(archives: &mut HashMap<ArchiveKey, Slot>, max: usize) {
    while archives.len() > max.max(1) {
        let Some(oldest) = archives
            .iter()
            .min_by_key(|(_, slot)| slot.last_used)
            .map(|(key, _)| key.clone())
        else {
            break;
        };
        archives.remove(&oldest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    #[test]
    fn missing_file_is_not_found() {
        let engine = Engine::default();
        let err = engine
            .archive(Path::new("does/not/exist.wz"), 0)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert_eq!(engine.stats().archive_misses, 0);
    }

    #[test]
    fn engine_is_shareable_across_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Engine>();
    }
}
