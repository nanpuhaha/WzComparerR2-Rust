//! Unified deep archive module for MapleStory WZ files.
//!
//! Encapsulates format detection, hashVersion recovery, offset calculators,
//! directory tree parsing, and image parsing behind a single robust interface.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

use wz_error::{Result as WzResult, WzError, WzFormatError};
use wz_pool::{open_file_arc, ByteSource, ReadCtx};

use crate::detect::{Capabilities, Detected};
use crate::detect_version::{detect_version, Detection, Options};
use crate::dirtree::{
    node_type, DirBlock, DirTree, DirTreeContext, DirTreeParser, EntryNamePosition,
    Pkg2NameKeyMaterial, RawEntry,
};
use crate::image::{ImageParser, Node};
use crate::ms::{self, MsFile, MsV2File};
use crate::offset::OffsetCalc;
use crate::profile::{candidates_for, WzFileFormat};

/// A fully resolved and navigable WZ/MS Archive.
pub struct WzArchive {
    src: Arc<dyn ByteSource>,
    detection: Detection,
    inner: ArchiveInner,
}

enum ArchiveInner {
    Wz {
        calc: Arc<dyn OffsetCalc>,
        pkg2: bool,
        dir_start: u64,
    },
    Ms {
        tree: DirTree,
    },
}

impl std::fmt::Debug for WzArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("WzArchive");
        s.field("source", &self.src.describe())
            .field("wz_version", &self.detection.profile.wz_version)
            .field("reason", &self.detection.reason)
            .field(
                "hash_version",
                &format_args!("{:#018x}", self.detection.hash_version),
            );
        match &self.inner {
            ArchiveInner::Wz { dir_start, .. } => s.field("dir_start", dir_start),
            ArchiveInner::Ms { tree } => s.field("ms_root_entries", &tree.root.entries.len()),
        }
        .finish()
    }
}

impl WzArchive {
    /// Opens a WZ or MS file from disk, using mmap where possible.
    ///
    /// A file whose extension is `.img` is opened as a standalone image ([`Self::open_img`]).
    pub fn open(path: impl AsRef<Path>) -> WzResult<Self> {
        Self::open_with_hash_version(path, 0)
    }

    /// Opens a WZ/MS file with an optional forced hashVersion (0 = auto-detect).
    ///
    /// A file whose extension is `.img` is opened as a standalone image ([`Self::open_img`]); the
    /// hashVersion does not apply to it.
    pub fn open_with_hash_version(path: impl AsRef<Path>, hash_version: u64) -> WzResult<Self> {
        let path = path.as_ref();
        if is_img_path(path) {
            return Self::open_img(path);
        }
        let src = open_file_arc(path)?;
        Self::open_source(src, hash_version)
    }

    /// 단독 `.img` 파일(이미지 본문만 있는 파일)을 연다. 원본 `Wz_Structure.LoadImg` 처럼
    /// 루트 블록에 파일 이름의 이미지 하나(오프셋 0, 크기 = 파일 길이, 체크섬 0)가 있는 아카이브가
    /// 된다. 암호화 키는 이미지를 풀 때처럼 첫 문자열로 추정한다.
    ///
    /// # Errors
    ///
    /// 파일을 읽지 못하거나, 비어 있거나, 첫 속성을 어떤 키로도 읽지 못하면 오류.
    pub fn open_img(path: impl AsRef<Path>) -> WzResult<Self> {
        let path = path.as_ref();
        let src = open_file_arc(path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image.img".to_owned());
        Self::open_img_source(src, &name)
    }

    /// [`Self::open_img`] 와 같지만 바이트 소스와 이미지 이름을 직접 받는다.
    ///
    /// # Errors
    ///
    /// 소스가 비어 있거나 첫 속성을 어떤 키로도 읽지 못하면 오류.
    pub fn open_img_source(src: Arc<dyn ByteSource>, name: &str) -> WzResult<Self> {
        let len = src.len()?;
        if len == 0 {
            return Err(WzError::Format(WzFormatError::Malformed {
                what: "Empty image file",
                offset: 0,
            }));
        }
        // 이미지인지 먼저 본다: 첫 속성 문자열을 어떤 키로도 읽지 못하면 이미지가 아니다.
        let mut c = ReadCtx::new(src.clone());
        ImageParser::new(None)
            .detect_key(&mut c, 0, None)
            .map_err(|_| {
                WzError::Format(WzFormatError::Malformed {
                    what: "Image key detection failed",
                    offset: 0,
                })
            })?;
        // 이름의 구분자는 폴더로 읽히지 않게 바꾼다(파일 이름에는 보통 없다).
        let name = name.replace(['/', '\\'], "_");
        let size = i32::try_from(len).unwrap_or(i32::MAX);
        let tree = build_ms_dir_tree(&[(name.as_str(), size, 0, 0)]);
        let detection = Detection {
            profile: candidates_for(WzFileFormat::Pkg1)
                .next()
                .ok_or(WzError::Format(WzFormatError::Malformed {
                    what: "No PKG1 profile",
                    offset: 0,
                }))?,
            hash_version: 0,
            detected: Detected {
                profile: "IMG".into(),
                hash1: None,
                hash2: None,
                header_len: 0,
                capabilities: Capabilities::default(),
                encver: None,
            },
            root_entry_count: 1,
            validated_images: 1,
            reason: "Img".into(),
        };
        Ok(Self {
            src,
            detection,
            inner: ArchiveInner::Ms { tree },
        })
    }

    /// 단독 이미지로 열린 아카이브인가([`Self::open_img`]).
    #[must_use]
    pub fn is_standalone_img(&self) -> bool {
        self.detection.detected.profile == "IMG"
    }

    /// Opens a WZ or MS archive from an arbitrary byte source.
    pub fn open_source(src: Arc<dyn ByteSource>, hash_version: u64) -> WzResult<Self> {
        let opts = Options {
            max_depth: 1,
            hash_version,
        };
        let detection = match detect_version(&src, opts) {
            Ok(d) => d,
            Err(_) => {
                if hash_version == 0 {
                    if let Some(ms_archive) = Self::try_open_ms(src.clone()) {
                        return Ok(ms_archive);
                    }
                }
                return Err(WzError::Format(WzFormatError::Malformed {
                    what: "Version auto-detection failed",
                    offset: 0,
                }));
            }
        };

        let calc = detection.profile.offset_calc(
            detection.detected.header_len,
            detection.hash_version,
            detection.detected.hash1.unwrap_or(0),
        );
        let is_pkg1 = detection.profile.format == WzFileFormat::Pkg1;
        let dir_start = if is_pkg1 {
            detection.detected.header_len as u64
                + if detection.detected.capabilities.encver_missing {
                    0
                } else {
                    2
                }
        } else if detection.detected.capabilities.pkg2_random_header
            || detection.detected.capabilities.pkg2_random_header64
        {
            detection.detected.header_len as u64
        } else {
            detection.detected.header_len as u64 + 8
        };

        Ok(Self {
            src,
            detection,
            inner: ArchiveInner::Wz {
                calc: calc.into(),
                pkg2: !is_pkg1,
                dir_start,
            },
        })
    }

    fn try_open_ms(src: Arc<dyn ByteSource>) -> Option<Self> {
        let path = src.describe();
        if let Ok(ms_v2) = ms::read_v2(&src, &path) {
            let entry_count = ms_v2.entries.len();
            let header_len = ms_v2.data_start as u32;
            let raw_entries: Vec<(&str, i32, i32, u64)> = ms_v2
                .entries
                .iter()
                .map(|e| {
                    (
                        e.name.as_str(),
                        e.size,
                        e.check_sum,
                        e.resolved_offset(ms_v2.data_start),
                    )
                })
                .collect();
            let tree = build_ms_dir_tree(&raw_entries);
            let root_count = tree.root.entries.len() as i32;
            let ms_src: Arc<dyn ByteSource> = Arc::new(MsByteSource::from_v2(src, ms_v2));
            let detection = Detection {
                profile: candidates_for(WzFileFormat::Pkg1).next()?,
                hash_version: 0,
                detected: Detected {
                    profile: "MS_V2".into(),
                    hash1: None,
                    hash2: None,
                    header_len,
                    capabilities: Capabilities::default(),
                    encver: None,
                },
                root_entry_count: root_count,
                validated_images: entry_count,
                reason: "MsFileV2".into(),
            };
            return Some(Self {
                src: ms_src,
                detection,
                inner: ArchiveInner::Ms { tree },
            });
        }
        if let Ok(ms_v1) = ms::read(&src, &path) {
            let entry_count = ms_v1.entries.len();
            let header_len = ms_v1.data_start as u32;
            let raw_entries: Vec<(&str, i32, i32, u64)> = ms_v1
                .entries
                .iter()
                .map(|e| {
                    (
                        e.name.as_str(),
                        e.size,
                        e.check_sum,
                        e.resolved_offset(ms_v1.data_start),
                    )
                })
                .collect();
            let tree = build_ms_dir_tree(&raw_entries);
            let root_count = tree.root.entries.len() as i32;
            let ms_src: Arc<dyn ByteSource> = Arc::new(MsByteSource::from_v1(src, ms_v1));
            let detection = Detection {
                profile: candidates_for(WzFileFormat::Pkg1).next()?,
                hash_version: 0,
                detected: Detected {
                    profile: "MS_V1".into(),
                    hash1: None,
                    hash2: None,
                    header_len,
                    capabilities: Capabilities::default(),
                    encver: None,
                },
                root_entry_count: root_count,
                validated_images: entry_count,
                reason: "MsFile".into(),
            };
            return Some(Self {
                src: ms_src,
                detection,
                inner: ArchiveInner::Ms { tree },
            });
        }
        None
    }

    /// The underlying byte source.
    pub fn source(&self) -> &Arc<dyn ByteSource> {
        &self.src
    }

    /// Version detection metadata.
    pub fn detection(&self) -> &Detection {
        &self.detection
    }

    /// Reads the entire directory tree from the archive.
    pub fn read_tree(&self) -> WzResult<DirTree> {
        self.read_tree_with_mode(false)
    }

    /// Reads the root block or full directory tree.
    pub fn read_tree_with_mode(&self, shallow: bool) -> WzResult<DirTree> {
        let (calc, pkg2, dir_start) = match &self.inner {
            ArchiveInner::Ms { tree } => {
                if shallow {
                    return Ok(DirTree {
                        root: tree.root.clone(),
                        blocks: Vec::new(),
                    });
                }
                return Ok(tree.clone());
            }
            ArchiveInner::Wz {
                calc,
                pkg2,
                dir_start,
            } => (calc, *pkg2, *dir_start),
        };

        let pkg2_name_key_material = {
            let v = self.detection.profile.wz_version;
            if v == 1205 || v == 1206 || v == 1208 {
                Some(Pkg2NameKeyMaterial {
                    hash1: self.detection.detected.hash1.unwrap_or(0),
                    hash_version: self.detection.hash_version,
                    is_v7: v == 1208,
                })
            } else {
                None
            }
        };

        let ctx = DirTreeContext {
            detected: &self.detection.detected,
            offset_calc: Some(calc.as_ref()),
            dir_start,
            pkg2,
            read_offset_table: pkg2,
            name_position: match self.detection.profile.name_position {
                crate::profile::EntryNamePosition::AfterData => EntryNamePosition::AfterData,
                crate::profile::EntryNamePosition::BeforeData => EntryNamePosition::BeforeData,
                crate::profile::EntryNamePosition::ChecksumNameSize => {
                    EntryNamePosition::ChecksumNameSize
                }
            },
            pkg2_name_key_material,
        };

        let mut c = ReadCtx::new(self.src.clone());
        let parser = DirTreeParser::new(ctx);
        if shallow {
            let root = parser.read_root_only(&mut c).map_err(|_| {
                WzError::Format(WzFormatError::Malformed {
                    what: "Root block parse failed",
                    offset: dir_start,
                })
            })?;
            Ok(DirTree {
                root,
                blocks: Vec::new(),
            })
        } else {
            parser.parse(&mut c).map_err(|_| {
                WzError::Format(WzFormatError::Malformed {
                    what: "DirTree parse failed",
                    offset: dir_start,
                })
            })
        }
    }

    /// 경로("Map0/000010000" 또는 "Map0/000010000.img")로 디렉터리 엔트리를 찾아
    /// 그 오프셋을 반환한다.
    ///
    /// `DirTree` + `blocks` 커서 규칙을 **이 한 곳에서만** 다룬다.
    /// CLI/GUI 가 커서 규칙을 재구현하지 않도록 한다 (아키텍처 감사 §3.5).
    pub fn find_entry_offset(&self, path: &str) -> Option<u64> {
        let tree = self.read_tree().ok()?;
        let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() {
            return None;
        }
        let mut cursor = 0usize;
        let mut block = &tree.root;
        for (i, seg) in segs.iter().enumerate() {
            let idx = block.entries.iter().position(|e| {
                e.name.as_deref() == Some(seg) || e.name.as_deref() == Some(&format!("{}.img", seg))
            })?;
            for e in &block.entries[..idx] {
                if e.node_type == crate::dirtree::node_type::DIRECTORY {
                    cursor += 1;
                }
            }
            let entry = &block.entries[idx];
            if i == segs.len() - 1 {
                return entry.offset;
            }
            if entry.node_type == crate::dirtree::node_type::DIRECTORY {
                let sub = tree.blocks.get(cursor)?;
                cursor += 1;
                block = sub;
            } else {
                return None;
            }
        }
        None
    }

    /// Parses an image node hierarchy at the specified file offset.
    pub fn parse_image_at(&self, offset: u64) -> WzResult<Node> {
        let len = self.src.len()?;
        if offset >= len {
            return Err(WzError::Format(WzFormatError::Malformed {
                what: "Offset exceeds source length",
                offset,
            }));
        }

        let mut c = ReadCtx::new(self.src.clone());
        c.seek(offset)?;
        let mut parser = ImageParser::new(None)
            .detect_key(&mut c, offset, None)
            .map_err(|_| {
                WzError::Format(WzFormatError::Malformed {
                    what: "Image key detection failed",
                    offset,
                })
            })?
            .with_string_ref_offset(offset);
        parser.parse_image_root(&mut c)
    }
}

/// 확장자가 `.img`(대소문자 무시)인가.
fn is_img_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("img"))
}

#[derive(Debug)]
enum MsContainer {
    V1(MsFile),
    V2(MsV2File),
}

#[derive(Debug, Clone, Copy)]
struct MsSpan {
    start: u64,
    end: u64,
    entry_idx: usize,
}

#[derive(Debug)]
struct MsByteSource {
    inner: Arc<dyn ByteSource>,
    container: MsContainer,
    spans: Vec<MsSpan>,
    cache: Mutex<HashMap<usize, Arc<[u8]>>>,
}

impl MsByteSource {
    fn from_v1(inner: Arc<dyn ByteSource>, file: MsFile) -> Self {
        let mut spans: Vec<MsSpan> = file
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.size > 0)
            .map(|(idx, e)| {
                let start = e.resolved_offset(file.data_start);
                MsSpan {
                    start,
                    end: start + e.size as u64,
                    entry_idx: idx,
                }
            })
            .collect();
        spans.sort_by_key(|s| s.start);
        Self {
            inner,
            container: MsContainer::V1(file),
            spans,
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn from_v2(inner: Arc<dyn ByteSource>, file: MsV2File) -> Self {
        let mut spans: Vec<MsSpan> = file
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.size > 0)
            .map(|(idx, e)| {
                let start = e.resolved_offset(file.data_start);
                MsSpan {
                    start,
                    end: start + e.size as u64,
                    entry_idx: idx,
                }
            })
            .collect();
        spans.sort_by_key(|s| s.start);
        Self {
            inner,
            container: MsContainer::V2(file),
            spans,
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn find_span(&self, offset: u64) -> Option<MsSpan> {
        let idx = self.spans.partition_point(|s| s.start <= offset);
        if idx == 0 {
            return None;
        }
        let span = self.spans[idx - 1];
        if offset < span.end {
            Some(span)
        } else {
            None
        }
    }

    fn decrypt_cached(&self, entry_idx: usize, span_start: u64) -> WzResult<Arc<[u8]>> {
        {
            let guard = self.cache.lock().unwrap();
            if let Some(buf) = guard.get(&entry_idx) {
                return Ok(buf.clone());
            }
        }
        let plain: Arc<[u8]> = match &self.container {
            MsContainer::V1(file) => {
                let entry = &file.entries[entry_idx];
                let bytes = ms::decrypt_entry(self.inner.as_ref(), file, entry).map_err(|_| {
                    WzError::Format(WzFormatError::Malformed {
                        what: "MS v1 entry decrypt failed",
                        offset: span_start,
                    })
                })?;
                Arc::from(bytes)
            }
            MsContainer::V2(file) => {
                let entry = &file.entries[entry_idx];
                // For MS v2 only the first min(size, 1024) bytes are encrypted.
                let mut head_entry = entry.clone();
                head_entry.size = entry.size.min(1024);
                let bytes =
                    ms::decrypt_v2_entry(self.inner.as_ref(), file, &head_entry).map_err(|_| {
                        WzError::Format(WzFormatError::Malformed {
                            what: "MS v2 entry decrypt failed",
                            offset: span_start,
                        })
                    })?;
                Arc::from(bytes)
            }
        };
        let mut guard = self.cache.lock().unwrap();
        let entry = guard.entry(entry_idx).or_insert_with(|| plain.clone());
        Ok(entry.clone())
    }
}

impl ByteSource for MsByteSource {
    fn len(&self) -> WzResult<u64> {
        self.inner.len()
    }

    fn read_at(&self, offset: u64, out: &mut [u8]) -> WzResult<()> {
        if out.is_empty() {
            return Ok(());
        }
        let Some(span) = self.find_span(offset) else {
            return self.inner.read_at(offset, out);
        };
        let end = offset.saturating_add(out.len() as u64);
        if end > span.end {
            return Err(WzError::Io(wz_error::WzIoError::OutOfBounds {
                offset,
                len: out.len(),
                file_len: self.inner.len().unwrap_or(0),
            }));
        }
        match &self.container {
            MsContainer::V1(_) => {
                let plain = self.decrypt_cached(span.entry_idx, span.start)?;
                let rel = (offset - span.start) as usize;
                out.copy_from_slice(&plain[rel..rel + out.len()]);
                Ok(())
            }
            MsContainer::V2(_) => {
                let head_end = (span.start + 1024).min(span.end);
                if offset >= head_end {
                    return self.inner.read_at(offset, out);
                }
                let head = self.decrypt_cached(span.entry_idx, span.start)?;
                let rel = (offset - span.start) as usize;
                let head_take = ((head_end - offset) as usize).min(out.len());
                out[..head_take].copy_from_slice(&head[rel..rel + head_take]);
                if head_take < out.len() {
                    self.inner
                        .read_at(offset + head_take as u64, &mut out[head_take..])?;
                }
                Ok(())
            }
        }
    }

    fn describe(&self) -> String {
        self.inner.describe()
    }
}

#[derive(Default)]
struct MsTrieNode {
    dirs: BTreeMap<String, MsTrieNode>,
    imgs: BTreeMap<String, (i32, i32, u64)>,
}

fn build_ms_dir_tree(entries: &[(&str, i32, i32, u64)]) -> DirTree {
    let mut root_trie = MsTrieNode::default();
    for &(raw_name, size, cs32, offset) in entries {
        let normalized = raw_name.replace('\\', "/");
        let segs: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() {
            continue;
        }
        let mut cur = &mut root_trie;
        for dir in &segs[..segs.len() - 1] {
            cur = cur.dirs.entry((*dir).to_string()).or_default();
        }
        let leaf = segs[segs.len() - 1].to_string();
        cur.imgs.insert(leaf, (size, cs32, offset));
    }

    fn flatten(node: &MsTrieNode, blocks: &mut Vec<DirBlock>) -> DirBlock {
        let mut entries = Vec::with_capacity(node.dirs.len() + node.imgs.len());
        for (name, sub) in &node.dirs {
            entries.push(RawEntry {
                node_type: node_type::DIRECTORY,
                name: Some(Arc::from(name.as_str())),
                name_ref: None,
                data_len: 0,
                cs32: 0,
                file_pos: 0,
                offset: None,
            });
            let block_idx = blocks.len();
            blocks.push(DirBlock {
                entries: Vec::new(),
            });
            let sub_block = flatten(sub, blocks);
            blocks[block_idx] = sub_block;
        }
        for (name, &(data_len, cs32, offset)) in &node.imgs {
            entries.push(RawEntry {
                node_type: node_type::IMAGE,
                name: Some(Arc::from(name.as_str())),
                name_ref: None,
                data_len,
                cs32,
                file_pos: offset,
                offset: Some(offset),
            });
        }
        DirBlock { entries }
    }

    let mut blocks = Vec::new();
    let root = flatten(&root_trie, &mut blocks);
    DirTree { root, blocks }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wz_archive_synthetic() {
        let empty_source = Arc::new(wz_pool::MemorySource::new(vec![0u8; 16]));
        let res = WzArchive::open_source(empty_source, 0);
        assert!(res.is_err());
    }

    #[test]
    fn test_kmst1208_synthetic_archive_roundtrip() {
        use crate::offset::{
            compute_dir_entry_name_key_1208, compute_directory_count_key_1208,
            compute_entry_field_key_1208, compute_hash2_1208, compute_shared_hash_1208, OffsetCalc,
            Pkg2OffsetCalc64V3,
        };
        use crate::verify::{compute_pkg2_hash_version_1208, KMST1205_1206_VERSION_STRING};

        let hash1: u64 = 0x1122_3344_5566_7788;
        let hv = compute_pkg2_hash_version_1208(KMST1205_1206_VERSION_STRING);
        let hash2 = compute_hash2_1208(hash1, hv);
        let header_len: u32 = 383;
        let shared_hash = compute_shared_hash_1208(hash1, hv);
        let calc = Pkg2OffsetCalc64V3::new(header_len, hash1, hv);

        let mut dir_bytes: Vec<u8> = Vec::new();
        let write_compressed_i64 = |out: &mut Vec<u8>, v: i64| {
            if (-127..=127).contains(&v) {
                out.push(v as i8 as u8);
            } else {
                out.push(0x80);
                out.extend_from_slice(&v.to_le_bytes());
            }
        };
        let write_compressed_i32 = |out: &mut Vec<u8>, v: i32| {
            if (-127..=127).contains(&v) {
                out.push(v as i8 as u8);
            } else {
                out.push(0x80);
                out.extend_from_slice(&v.to_le_bytes());
            }
        };

        // 1) Encrypted entry count = 2
        let count_key = compute_directory_count_key_1208(hv, hash1);
        let enc_count = ((2u64 << 20) ^ count_key) as i64;
        write_compressed_i64(&mut dir_bytes, enc_count);

        let encode_v7_name = |rel_pos: u32, name: &str| -> Vec<u8> {
            let units: Vec<u16> = name.encode_utf16().collect();
            let name_key = compute_dir_entry_name_key_1208(shared_hash, rel_pos);
            let mut out = Vec::new();
            out.extend_from_slice(&(-(units.len() as i16)).to_le_bytes());
            for (i, &u) in units.iter().enumerate() {
                let k = name_key.rotate_right(((31 + 11 * i) & 0x3F) as u32) as u16;
                out.extend_from_slice(&(u ^ k).to_le_bytes());
            }
            out
        };

        let entries_spec = [
            ("0000.img", 16i32, 0x1111i32),
            ("0001.img", 20i32, 0x2222i32),
        ];
        for &(name, size, cs32) in &entries_spec {
            let type_rel = dir_bytes.len() as i32;
            let k_type = compute_entry_field_key_1208(hv, hash1, shared_hash, type_rel);
            dir_bytes.push(0x04u8 ^ (((k_type >> 11) & 0xFF) as u8));

            let cs_rel = dir_bytes.len() as i32;
            let k_cs = compute_entry_field_key_1208(hv, hash1, shared_hash, cs_rel);
            write_compressed_i32(&mut dir_bytes, cs32 ^ (k_cs as i32));

            let name_rel = dir_bytes.len() as u32;
            dir_bytes.extend_from_slice(&encode_v7_name(name_rel, name));

            let size_rel = dir_bytes.len() as i32;
            let k_size = compute_entry_field_key_1208(hv, hash1, shared_hash, size_rel);
            write_compressed_i32(&mut dir_bytes, size ^ (k_size as i32));
        }

        // Offset table (2 * 4 bytes, in REVERSE order for KMST1208!)
        let off_table_start = header_len as usize + dir_bytes.len();
        let img0_off = (off_table_start + 8) as u32;
        let img1_off = img0_off + 16;
        let total_len = img1_off as usize + 20;

        let pos_slot0 = off_table_start as u32;
        let pos_slot1 = (off_table_start + 4) as u32;
        // Entry 1 uses slot 0 (reverse!), Entry 0 uses slot 1!
        let enc_off1 = calc.encode_offset(pos_slot0, img1_off);
        let enc_off0 = calc.encode_offset(pos_slot1, img0_off);
        dir_bytes.extend_from_slice(&enc_off1.to_le_bytes());
        dir_bytes.extend_from_slice(&enc_off0.to_le_bytes());

        let mut file = vec![0u8; total_len];
        file[header_len as usize..header_len as usize + dir_bytes.len()]
            .copy_from_slice(&dir_bytes);

        // Scatter masked header fields at 1208 offsets
        let data_size = (total_len - header_len as usize) as u32;
        let mask_byte = |o: usize| -> u8 {
            (0x61u8.wrapping_mul((o >> 2) as u8))
                ^ (0xF0u8.wrapping_sub(0x0Bu8.wrapping_mul(o as u8)))
        };
        let hash1_offsets = [0xA1, 0xBF, 0x6C, 0x150, 0x82, 0x62, 0x135, 0x10];
        let hash2_offsets = [0x10D, 0xBE, 0xE3, 0x78, 0x85, 0x35, 0x158, 0x81];
        let data_size_offsets = [0xC3, 0x104, 0x121, 0xFD];
        for (i, &o) in hash1_offsets.iter().enumerate() {
            file[o] = ((hash1 >> (i * 8)) as u8) ^ mask_byte(o);
        }
        for (i, &o) in hash2_offsets.iter().enumerate() {
            file[o] = ((hash2 >> (i * 8)) as u8) ^ mask_byte(o);
        }
        for (i, &o) in data_size_offsets.iter().enumerate() {
            file[o] = ((data_size >> (i * 8)) as u8) ^ mask_byte(o);
        }

        let src = Arc::new(wz_pool::MemorySource::new(file));
        let archive = WzArchive::open_source(src, 0).expect("KMST1208 open_source");
        assert_eq!(archive.detection().profile.wz_version, 1208);
        let tree = archive.read_tree().expect("KMST1208 read_tree");
        assert_eq!(tree.root.entries.len(), 2);
        assert_eq!(tree.root.entries[0].name.as_deref(), Some("0000.img"));
        assert_eq!(tree.root.entries[0].data_len, 16);
        assert_eq!(tree.root.entries[0].cs32, 0x1111);
        assert_eq!(tree.root.entries[0].offset, Some(u64::from(img0_off)));
        assert_eq!(tree.root.entries[1].name.as_deref(), Some("0001.img"));
        assert_eq!(tree.root.entries[1].data_len, 20);
        assert_eq!(tree.root.entries[1].cs32, 0x2222);
        assert_eq!(tree.root.entries[1].offset, Some(u64::from(img1_off)));
    }
}
