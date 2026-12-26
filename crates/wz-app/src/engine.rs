//! 연산들이 공유하는 상태. 데몬에서는 오래 살아 캐시를 공유하고, CLI 에서는 호출 하나만 산다.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use std::io::Read as _;

use serde::Serialize;
use sha2::{Digest, Sha256};
use wz_core::WzArchive;
use wz_db::linker::StringLinker;

use crate::workspace::PackSet;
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

/// 같은 경로라도 크기·수정 시각·파일 정체성·앞부분 해시 중 하나가 바뀌면(게임 패치) 다른 키가
/// 되어 새로 연다. 앞 64 KiB 뒤만 바뀌고 나머지가 모두 같은 제자리 덮어쓰기는 구별할 수 없으므로
/// 그때는 [`Engine::close_all`](데몬의 `reload`)을 불러야 한다(docs/service-architecture.md).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ArchiveKey {
    path: PathBuf,
    /// 부른 쪽이 준 파일 이름. [`logical_name`] 을 보라.
    name: Option<OsString>,
    len: u64,
    modified: Option<SystemTime>,
    identity: Option<(u64, u64)>,
    header_sha256: [u8; 32],
    hash_version: u64,
}

/// 키에 넣는 앞부분 해시 범위.
const HEADER_HASH_LEN: u64 = 64 * 1024;

/// 연 `Packs` 의 팩 하나. 트리만 [`PackSet`] 이 들고, 핸들은 이것으로 [`Engine::pack_archive`] 에서 얻는다.
#[derive(Debug)]
pub(crate) struct PackFile {
    path: PathBuf,
    key: ArchiveKey,
}

#[derive(Debug)]
struct Slot {
    archive: Arc<WzArchive>,
    last_used: u64,
}

/// 만들어 둔 문자열 테이블. 만든 재료(아카이브 핸들)를 함께 들고 있어, 같은 핸들일 때만 재사용한다.
#[derive(Debug)]
struct StringSlot {
    key: String,
    archives: Vec<Arc<WzArchive>>,
    table: Arc<StringLinker>,
    last_used: u64,
}

/// 문자열 테이블을 몇 벌까지 들고 있을지.
const MAX_STRING_TABLES: usize = 4;

/// 공유 상태.
#[derive(Debug, Default)]
pub struct Engine {
    config: EngineConfig,
    archives: Mutex<HashMap<ArchiveKey, Slot>>,
    strings: Mutex<Vec<StringSlot>>,
    clock: AtomicU64,
    /// [`Engine::close_all`] 마다 늘어난다. 여는 도중 닫기가 일어났으면 새 아카이브를 캐시에
    /// 넣지 않는다.
    generation: AtomicU64,
    hits: AtomicU64,
    misses: AtomicU64,
    /// 연 Unity Classic World 폴더(#151). 번들 색인을 만드는 데 오래 걸려 몇 개만 들고 있는다.
    unity: Mutex<Vec<UnitySlot>>,
    /// 데이터 루트마다 읽은 `Packs` 의 트리. 팩이 많으면 엔트리 테이블을 푸는 데 오래 걸려 묶음으로
    /// 들고 있는다. 열린 핸들은 `archives` 에만 있어 `max_open_archives` 를 함께 따른다.
    packs: Mutex<Vec<PackSlot>>,
}

#[derive(Debug)]
struct PackSlot {
    files: Vec<FileStamp>,
    /// 아카이브 캐시와 같은 열쇠(파일 정체성·앞부분 해시 포함). 읽지 못한 팩은 `None`.
    keys: Vec<Option<ArchiveKey>>,
    /// `keys` 를 마지막으로 확인한 때.
    checked: Instant,
    set: Arc<PackSet>,
    last_used: u64,
}

/// 팩 파일 하나의 경로·크기·수정 시각. 경로를 풀 때마다 본다.
type FileStamp = (PathBuf, Option<(u64, Option<SystemTime>)>);

/// `Packs` 를 데이터 루트 몇 개까지 들고 있을지(비교할 때 이전·새 루트).
const MAX_PACK_SETS: usize = 2;

/// 팩의 앞부분까지 다시 읽어 확인하는 간격. 경로를 풀 때마다 모든 팩을 읽으면 연산 하나가 수백 번 읽는다.
const PACK_RECHECK: Duration = Duration::from_secs(1);

#[derive(Debug)]
struct UnitySlot {
    dir: PathBuf,
    fingerprint: Vec<BundleStamp>,
    source: Arc<wz_unity::classic::ClassicSource>,
    last_used: u64,
}

/// 번들 파일 하나의 이름·크기·수정 시각. 제자리 덮어쓰기(패치)를 알아챈다.
type BundleStamp = (std::ffi::OsString, u64, Option<SystemTime>);

/// 폴더의 `.bundle` 파일 도장(이름 순).
fn bundle_fingerprint(dir: &Path) -> Vec<BundleStamp> {
    let mut out: Vec<BundleStamp> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("bundle"))
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((e.file_name(), meta.len(), meta.modified().ok()))
        })
        .collect();
    out.sort();
    out
}

/// Unity 폴더를 몇 개까지 들고 있을지.
const MAX_UNITY_SOURCES: usize = 2;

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
    /// 링크로 열면 단독 `.img` 의 이미지 이름은 실제 파일이 아니라 준 경로의 이름이다.
    ///
    /// `hash_version` 이 0 이면 자동 검출한다(`WzArchive::open_with_hash_version` 과 같다).
    ///
    /// # Errors
    ///
    /// 파일이 없거나 포맷을 읽지 못하면 [`AppError`].
    pub fn archive(&self, path: &Path, hash_version: u64) -> Result<Arc<WzArchive>, AppError> {
        let key = archive_key(path, hash_version)?;
        let tick = self.clock.fetch_add(1, Ordering::Relaxed);

        if let Some(archive) = self.cached(&key, tick) {
            return Ok(archive);
        }
        self.open_and_cache(path, key, tick)
    }

    /// `Packs` 의 팩을 연다. 열린 것이 있으면 [`Self::packs`] 가 조금 전에 확인했으므로 그대로 쓴다.
    ///
    /// # Errors
    ///
    /// 트리를 읽은 뒤 파일이 바뀌었거나 읽지 못하면 [`AppError`].
    pub(crate) fn pack_archive(&self, file: &PackFile) -> Result<Arc<WzArchive>, AppError> {
        let tick = self.clock.fetch_add(1, Ordering::Relaxed);
        if let Some(archive) = self.cached(&file.key, tick) {
            return Ok(archive);
        }
        // 트리의 오프셋은 읽을 때의 파일에만 맞다. 바뀌었으면 묶음을 버려 다음 호출이 새로 읽게 한다.
        if archive_key(&file.path, 0).ok().as_ref() != Some(&file.key) {
            self.lock_packs()
                .retain(|s| !s.keys.iter().flatten().any(|key| *key == file.key));
            return Err(AppError::internal(format!(
                "{}: 읽는 동안 팩이 바뀌었다. 다시 실행하라",
                file.path.display()
            )));
        }
        self.open_and_cache(&file.path, file.key.clone(), tick)
    }

    fn cached(&self, key: &ArchiveKey, tick: u64) -> Option<Arc<WzArchive>> {
        let mut archives = self.lock();
        let slot = archives.get_mut(key)?;
        slot.last_used = tick;
        self.hits.fetch_add(1, Ordering::Relaxed);
        Some(Arc::clone(&slot.archive))
    }

    fn open_and_cache(
        &self,
        path: &Path,
        key: ArchiveKey,
        tick: u64,
    ) -> Result<Arc<WzArchive>, AppError> {
        // 여는 동안 락을 쥐지 않는다. 같은 파일을 동시에 처음 열면 둘 다 열고 하나만 남는다.
        let generation = self.generation.load(Ordering::Acquire);
        let archive = Arc::new(open_keyed(path, &key)?);
        self.misses.fetch_add(1, Ordering::Relaxed);

        let mut archives = self.lock();
        if self.generation.load(Ordering::Acquire) != generation {
            // 여는 동안 close_all 이 지나갔다. 이 호출에는 돌려주되 캐시에는 남기지 않는다.
            return Ok(archive);
        }
        let slot = archives.entry(key).or_insert(Slot {
            archive,
            last_used: tick,
        });
        let archive = Arc::clone(&slot.archive);
        evict(&mut archives, self.config.max_open_archives);
        Ok(archive)
    }

    /// 열린 아카이브를 모두 닫는다(게임 패치 직전 `reload`).
    ///
    /// 이미 돌려준 핸들은 그 호출이 끝날 때까지 살아 있다. 데몬의 `reload` 는 진행 중인 호출이
    /// 끝난 뒤 패치하라고 안내한다.
    pub fn close_all(&self) {
        let mut archives = self.lock();
        self.generation.fetch_add(1, Ordering::AcqRel);
        archives.clear();
        self.lock_strings().clear();
        self.lock_unity().clear();
        self.lock_packs().clear();
    }

    /// 데이터 루트의 `Packs` 트리를 읽는다. 팩 파일들의 이름·크기·수정 시각이 그대로면 읽은 것을 재사용하되,
    /// [`PACK_RECHECK`] 가 지났으면 [`Self::archive`] 와 같은 열쇠로 다시 확인한다.
    ///
    /// # Errors
    ///
    /// 폴더를 읽지 못하거나 취소되면 [`AppError`]. 팩 하나를 읽지 못한 것은 [`PackSet`] 에 적는다.
    pub(crate) fn packs(
        &self,
        data_root: &Path,
        cx: &crate::OpContext,
    ) -> Result<Arc<PackSet>, AppError> {
        let paths = wz_core::packs::files(data_root).map_err(|err| {
            AppError::internal(format!("{}: {err}", data_root.join("Packs").display()))
        })?;
        if paths.is_empty() {
            return Ok(Arc::default());
        }
        // 팩 하나를 읽지 못해도 여기서 멈추지 않는다. 그 까닭은 여는 쪽이 `PackSet` 에 적는다.
        let files: Vec<FileStamp> = paths
            .iter()
            .map(|path| {
                let meta = std::fs::metadata(path).ok();
                (path.clone(), meta.map(|m| (m.len(), m.modified().ok())))
            })
            .collect();
        let tick = self.clock.fetch_add(1, Ordering::Relaxed);
        if let Some(slot) = self
            .lock_packs()
            .iter_mut()
            .find(|s| s.files == files && s.checked.elapsed() < PACK_RECHECK)
        {
            slot.last_used = tick;
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Ok(Arc::clone(&slot.set));
        }
        let generation = self.generation.load(Ordering::Acquire);
        let checked = Instant::now();
        let keys: Vec<_> = paths.iter().map(|path| archive_key(path, 0).ok()).collect();
        // 읽지 못한 팩의 열쇠는 모두 같으므로(`None`) 경로도 함께 본다. 다른 데이터 루트의 묶음을 쓰지 않는다.
        if let Some(slot) = self
            .lock_packs()
            .iter_mut()
            .find(|s| s.keys == keys && s.files.iter().map(|(path, _)| path).eq(&paths))
        {
            slot.files = files;
            slot.checked = checked;
            slot.last_used = tick;
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Ok(Arc::clone(&slot.set));
        }
        cx.check_cancelled()?;
        let pack_files = paths.iter().zip(&keys).map(|(path, key)| {
            key.clone().map(|key| PackFile {
                path: path.clone(),
                key,
            })
        });
        let set = Arc::new(PackSet::open(&paths, pack_files));
        cx.check_cancelled()?;
        self.misses.fetch_add(set.len() as u64, Ordering::Relaxed);
        let mut slots = self.lock_packs();
        if self.generation.load(Ordering::Acquire) == generation {
            // 같은 폴더의 예전 묶음(패치 전)이나 동시에 연 묶음은 버린다.
            let folder = paths[0].parent();
            slots.retain(|s| s.files[0].0.parent() != folder);
            if slots.len() >= MAX_PACK_SETS {
                if let Some(oldest) = slots
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, s)| s.last_used)
                    .map(|(i, _)| i)
                {
                    slots.remove(oldest);
                }
            }
            slots.push(PackSlot {
                files,
                keys,
                checked,
                set: Arc::clone(&set),
                last_used: tick,
            });
        }
        Ok(set)
    }

    fn lock_packs(&self) -> MutexGuard<'_, Vec<PackSlot>> {
        self.packs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Unity Classic World 폴더를 연다(#151). 클라이언트 폴더·`_Data`·번들 폴더 어느 것이든
    /// 받는다. 같은 번들 폴더이고 `.bundle` 파일들의 이름·크기·수정 시각이 그대로면 연 것을 재사용한다.
    ///
    /// # Errors
    ///
    /// 번들 폴더를 찾지 못하거나 번들을 읽지 못하면 [`AppError`].
    pub fn unity_source(
        &self,
        root: &Path,
    ) -> Result<Arc<wz_unity::classic::ClassicSource>, AppError> {
        self.unity_source_inner(root, &|| false)
    }

    /// [`Self::unity_source`] 를 하되 처음 색인하는 동안에도 `cx` 의 취소를 본다. 취소되면
    /// [`crate::ErrorCode::Cancelled`] 이고 캐시에 넣지 않는다.
    ///
    /// # Errors
    ///
    /// 취소되거나, 번들 폴더를 찾지 못하거나 번들을 읽지 못하면 [`AppError`].
    pub fn unity_source_with(
        &self,
        root: &Path,
        cx: &crate::OpContext,
    ) -> Result<Arc<wz_unity::classic::ClassicSource>, AppError> {
        cx.check_cancelled()?;
        self.unity_source_inner(root, &|| cx.is_cancelled())
            .map_err(|err| {
                if cx.is_cancelled() {
                    AppError::cancelled()
                } else {
                    err
                }
            })
    }

    fn unity_source_inner(
        &self,
        root: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Arc<wz_unity::classic::ClassicSource>, AppError> {
        use wz_unity::classic::{Catalog, ClassicSource};
        let dir = Catalog::resolve_bundle_directory(root)
            .map_err(|err| AppError::not_found(err.to_string()))?;
        let fingerprint = bundle_fingerprint(&dir);
        let tick = self.clock.fetch_add(1, Ordering::Relaxed);
        if let Some(slot) = self
            .lock_unity()
            .iter_mut()
            .find(|s| s.dir == dir && s.fingerprint == fingerprint)
        {
            slot.last_used = tick;
            return Ok(Arc::clone(&slot.source));
        }
        let generation = self.generation.load(Ordering::Acquire);
        let source = Arc::new(
            ClassicSource::open_with(&dir, cancelled)
                .map_err(|err| AppError::invalid_input(err.to_string()))?,
        );
        let mut slots = self.lock_unity();
        if self.generation.load(Ordering::Acquire) == generation {
            slots.retain(|s| s.dir != dir);
            slots.push(UnitySlot {
                dir,
                fingerprint,
                source: Arc::clone(&source),
                last_used: tick,
            });
            while slots.len() > MAX_UNITY_SOURCES {
                if let Some(oldest) = slots
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, s)| s.last_used)
                    .map(|(i, _)| i)
                {
                    slots.remove(oldest);
                }
            }
        }
        Ok(source)
    }

    fn lock_unity(&self) -> MutexGuard<'_, Vec<UnitySlot>> {
        self.unity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `key`(데이터 루트와 가상 경로)와 `archives` 로 만든 문자열 테이블을 돌려준다. 같은 키·같은
    /// 아카이브 핸들(같은 열린 파일)로 만든 것이 있으면 재사용하고, 없으면 `build` 로 만들어 넣는다.
    ///
    /// # Errors
    ///
    /// `build` 의 오류.
    pub(crate) fn string_table(
        &self,
        key: &str,
        archives: &[Arc<WzArchive>],
        build: impl FnOnce() -> Result<StringLinker, AppError>,
    ) -> Result<Arc<StringLinker>, AppError> {
        let tick = self.clock.fetch_add(1, Ordering::Relaxed);
        let same = |slot: &StringSlot| {
            slot.key == key
                && slot.archives.len() == archives.len()
                && slot
                    .archives
                    .iter()
                    .zip(archives)
                    .all(|(a, b)| Arc::ptr_eq(a, b))
        };
        if let Some(slot) = self.lock_strings().iter_mut().find(|s| same(s)) {
            slot.last_used = tick;
            return Ok(Arc::clone(&slot.table));
        }
        let generation = self.generation.load(Ordering::Acquire);
        let table = Arc::new(build()?);
        let mut strings = self.lock_strings();
        if self.generation.load(Ordering::Acquire) == generation && !strings.iter().any(same) {
            strings.push(StringSlot {
                key: key.to_owned(),
                archives: archives.to_vec(),
                table: Arc::clone(&table),
                last_used: tick,
            });
            while strings.len() > MAX_STRING_TABLES {
                if let Some(oldest) = strings
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, s)| s.last_used)
                    .map(|(i, _)| i)
                {
                    strings.swap_remove(oldest);
                }
            }
        }
        Ok(table)
    }

    fn lock_strings(&self) -> MutexGuard<'_, Vec<StringSlot>> {
        self.strings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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

/// 단독 `.img` 는 파일 이름이 이미지 이름이자 포맷을 정하고, `.ms` 는 파일 이름으로 암호를 푼다. 그래서
/// 링크 이름이 실제 파일 이름과 다르면 부른 쪽의 이름을 따로 기억한다. 둘 다 `.wz` 면 이름이 결과에
/// 영향을 주지 않으므로 `None` 이고 한 벌만 연다.
fn logical_name(given: &Path, real: &Path) -> Option<OsString> {
    let is_wz = |path: &Path| {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wz"))
    };
    let name = given.file_name()?;
    (Some(name) != real.file_name() && !(is_wz(given) && is_wz(real))).then(|| name.to_owned())
}

/// 이름이 결과를 바꾸는 링크면 준 경로로 연다. 그 이름으로 열리지 않으면 실제 이름으로 본다.
fn open_keyed(given: &Path, key: &ArchiveKey) -> Result<WzArchive, AppError> {
    let real = || WzArchive::open_with_hash_version(&key.path, key.hash_version);
    if key.name.is_none() {
        return Ok(real()?);
    }
    WzArchive::open_with_hash_version(given, key.hash_version)
        .or_else(|err| real().map_err(|_| err))
        .map_err(AppError::from)
}

fn archive_key(given: &Path, hash_version: u64) -> Result<ArchiveKey, AppError> {
    let path = std::fs::canonicalize(given).map_err(|err| match err.kind() {
        // 부모 경로에 파일이 끼어 있어도(NotADirectory) 호출자에게는 "없다"와 같다.
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => {
            AppError::not_found(format!("파일이 없다: {}", given.display()))
        }
        _ => AppError::internal(format!("경로를 확인할 수 없다: {}: {err}", given.display())),
    })?;
    let mut file = std::fs::File::open(&path)
        .map_err(|err| AppError::internal(format!("{}: {err}", path.display())))?;
    let metadata = file
        .metadata()
        .map_err(|err| AppError::internal(format!("{}: {err}", path.display())))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut (&mut file).take(HEADER_HASH_LEN), &mut hasher)
        .map_err(|err| AppError::internal(format!("{}: {err}", path.display())))?;
    Ok(ArchiveKey {
        len: metadata.len(),
        modified: metadata.modified().ok(),
        identity: file_identity(&metadata),
        header_sha256: hasher.finalize().into(),
        name: logical_name(given, &path),
        path,
        hash_version,
    })
}

/// 같은 경로에 새 파일이 생기면(교체) 바뀌는 값. Unix 는 (장치, inode).
#[cfg(unix)]
fn file_identity(metadata: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((metadata.dev(), metadata.ino()))
}

/// Windows 의 볼륨 일련번호·파일 인덱스는 안정 API 가 없어 앞부분 해시와 메타데이터로 대신한다.
#[cfg(not(unix))]
fn file_identity(_: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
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
    fn string_tables_are_reused_per_key_and_dropped_on_close() {
        let engine = Engine::default();
        let builds = std::cell::Cell::new(0);
        let build = || {
            builds.set(builds.get() + 1);
            Ok(StringLinker::new())
        };
        let a = engine.string_table("a", &[], build).unwrap();
        let again = engine.string_table("a", &[], build).unwrap();
        assert!(Arc::ptr_eq(&a, &again));
        engine.string_table("b", &[], build).unwrap();
        assert_eq!(builds.get(), 2);
        engine.close_all();
        engine.string_table("a", &[], build).unwrap();
        assert_eq!(builds.get(), 3);
        for key in ["c", "d", "e", "f", "g"] {
            engine.string_table(key, &[], build).unwrap();
        }
        assert!(engine.lock_strings().len() <= MAX_STRING_TABLES);
    }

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
    fn non_directory_parent_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plain");
        std::fs::write(&file, b"x").unwrap();
        let err = Engine::default()
            .archive(&file.join("Base.wz"), 0)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn key_changes_when_header_bytes_change() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.wz");
        std::fs::write(&file, b"AAAA").unwrap();
        let before = archive_key(&file, 0).unwrap();
        let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
        std::fs::write(&file, b"BBBB").unwrap();
        // 크기·수정 시각을 그대로 되돌려도 앞부분 해시가 다르면 다른 키다.
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let after = archive_key(&file, 0).unwrap();
        assert_eq!(before.len, after.len);
        assert_eq!(before.modified, after.modified);
        assert_ne!(before, after);
    }

    #[cfg(unix)]
    #[test]
    fn links_keep_the_given_img_name_and_share_wz_files() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("blob"), corpus_builder::canvas_img_body()).unwrap();
        std::fs::write(at("Real.wz"), corpus_builder::props_pkg1()).unwrap();
        for (target, link) in [
            ("blob", "One.img"),
            ("blob", "Two.img"),
            ("One.img", "NoExtension"),
            ("Real.wz", "Link.wz"),
        ] {
            std::os::unix::fs::symlink(at(target), at(link)).unwrap();
        }
        let engine = Engine::default();
        let open = |name: &str| engine.archive(&at(name), 0).unwrap();
        for name in ["One.img", "Two.img", "One.img"] {
            let tree = open(name).read_tree().unwrap();
            assert_eq!(tree.root.entries[0].name.as_deref(), Some(name));
        }
        assert_eq!(engine.stats().open_archives, 2);
        // 이름이 결과에 영향을 주지 않는 WZ 는 링크와 실제 파일이 한 벌을 나눈다.
        assert!(Arc::ptr_eq(&open("Link.wz"), &open("Real.wz")));
        // 준 이름으로도 실제 이름으로도 이미지가 아니다.
        assert!(engine.archive(&at("NoExtension"), 0).is_err());
    }

    #[test]
    fn engine_is_shareable_across_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Engine>();
    }
}
