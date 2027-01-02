pub mod easy_compare;
pub mod tooltip_ids;
pub mod virtual_node;
pub use easy_compare::{
    easy_compare_files, easy_compare_structures, load_easy_file, AssetSide, AssetSink, Clock,
    EasyDiff, EasyDiffType, EasyError, EasyFile, EasyNode, EasyOptions, EasyReport, EasyStructure,
    EasyValue, FileMeta, FixedClock, PageReport, SystemClock,
};
pub use tooltip_ids::{
    IdList, NewOld, TooltipCollector, TooltipIds, TooltipKinds, TooltipNode, TooltipOptions,
};
pub use virtual_node::{merge as merge_virtual, VirtualNode};

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::image::{Node as WzCoreNode, PngRef};
use wz_db::{Arena, NodeId};
use wz_pool::ByteSource;

/// PNG 비교 정책 (`WzFileComparer.PngComparison`).
///
/// 원본 C# 은 `SizeOnly` / `SizeAndDataLength`(기본값) / `Pixel` 세 가지다.
///
/// # `Pixel` 의 의미 (원본 `WzFileComparer.cs:418-430`)
///
/// 1. `width`/`height`/`format`/`scale` 이 모두 같아야 한다. `pages` 는
///    **비교하지 않는다** (KMST 가 모든 PNG 의 `pages` 를 1 로 바꿨기 때문).
/// 2. 그다음 `Wz_Png.GetRawData()` 로 **zlib 압축을 푼 원시 픽셀 바이트**를
///    양쪽에서 얻어 `SequenceEqual` 한다. raw PNG 파일 페이로드가 아니라
///    **압축 해제된 텍스처 바이트**다 (`Wz_Png.cs:91-101`).
/// 3. 압축 해제 크기는 `GetUncompressedDataSize(format, ActualScale, w, h) *
///    ActualPages` 이고, 실제 읽은 바이트 수가 그와 다르면 원본은 예외를 던진다.
///
/// 이 바이트는 `PngRef.offset`(원본 파일 기준 절대 오프셋) + `data_len` 으로
/// 원본 바이트 소스에서 읽는다. 따라서 `Pixel` 비교에는
/// [`PngByteSources`] 가 필요하다. 소스 없이 호출하면(arena/디렉트리 전용
/// 경로) [`values_equal`] 은 **메타데이터 비교(`SizeAndDataLength`)로
/// 축소**되며, 이 경계는 함수 문서에 명시돼 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PngComparison {
    /// `w == w && h == h`
    SizeOnly,
    /// `w == w && h == h && data_len == data_len` (원본 기본값)
    #[default]
    SizeAndDataLength,
    /// `w == w && h == h && format == format && scale == scale` +
    /// 압축 해제된 원시 픽셀 바이트 동일.
    Pixel,
}

/// `Pixel` 비교에 필요한 캔버스 바이트 소스 쌍.
///
/// old/new 는 각각 **자기 아카이브의** 소스여야 한다. `PngRef.offset` 은
/// `WzArchive::parse_image_at` 이 전체 파일 위에서 파싱하므로 원본 파일 기준
/// 절대 오프셋이다. arena/dirtree 만 있는 경로에는 소스가 없으므로
/// `Default`(둘 다 `None`)를 쓴다.
#[derive(Clone, Copy, Default)]
pub struct PngByteSources<'a> {
    pub old: Option<&'a Arc<dyn ByteSource>>,
    pub new: Option<&'a Arc<dyn ByteSource>>,
}

impl<'a> PngByteSources<'a> {
    pub fn new(old: Option<&'a Arc<dyn ByteSource>>, new: Option<&'a Arc<dyn ByteSource>>) -> Self {
        Self { old, new }
    }
}

/// 캔버스 쪽 (오류 메시지용).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PngSide {
    Old,
    New,
}

impl std::fmt::Display for PngSide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Old => f.write_str("old"),
            Self::New => f.write_str("new"),
        }
    }
}

/// `Pixel` 비교 실패 이유.
///
/// [`values_equal`] 는 이 오류를 `false`(변경)로 접는다. 오류를 구분해야 하는
/// 호출자는 [`values_equal_with_sources`] 를 쓴다.
#[derive(Debug, thiserror::Error)]
pub enum PngCompareError {
    /// `Pixel` 정책인데 해당 캔버스의 바이트 소스가 없다.
    #[error("Pixel 비교에 필요한 {side} 캔버스 바이트 소스가 없습니다 (arena/dirtree 전용 경로)")]
    MissingSource { side: PngSide },
    /// 페이로드 읽기 실패 (`PngRef::extract_raw_bytes`).
    #[error("캔버스 페이로드를 읽지 못했습니다: {0}")]
    Read(#[from] wz_error::WzError),
    /// `Wz_TextureFormat` 에 없는 값 — 원본은 `ArgumentException` 을 던진다.
    #[error("알 수 없는 텍스처 포맷: {0}")]
    UnknownFormat(i32),
    /// 크기 계산 오버플로/scale 불일치 — 원본은 `ArgumentException` 을 던진다.
    #[error("캔버스 크기를 계산할 수 없습니다: {width}x{height} format={format} scale={scale}")]
    SizeOverflow {
        width: i32,
        height: i32,
        format: i32,
        scale: u8,
    },
    /// 압축 해제 결과가 기대 크기와 다르다 — 원본 `GetRawData()` 의
    /// "Data size mismatch" 예외에 해당한다.
    #[error("압축 해제 크기가 예상과 다릅니다: expected {expected}, actual {actual}")]
    SizeMismatch { expected: usize, actual: usize },
}

/// `Wz_Png.GetRawData()` — 압축 해제된 원시 픽셀 바이트.
///
/// 원본 `Wz_Png.cs:91-101` / `:141-166`:
/// - `Offset` 은 페이로드 시작(플래그 1바이트)이고, 그 **다음 바이트부터**가
///   zlib 스트림이다.
/// - 기대 크기는 `GetUncompressedDataSize(format, ActualScale, w, h) *
///   ActualPages`. `ActualScale = 1 << scale`(0 이면 1),
///   `ActualPages = pages`(0 이면 1).
/// - 원본은 `78 9C` 헤더를 직접 소비한 뒤 raw deflate 를 읽는다. 여기서는
///   `wz_image::decompress_zlib_compat` 이 같은 동작을 재현한다.
///
/// # 경계
///
/// 원본의 `78 9C` 가 아닌 **청크 암호화** 페이로드는 `EncKeys` 유도가
/// `wz-core`/`wz-image` 에 아직 없어 오류가 된다. 그 경우 `Pixel` 비교는
/// [`PngCompareError::Read`] 로 실패한다.
pub fn png_raw_pixels(png: &PngRef, src: &Arc<dyn ByteSource>) -> Result<Vec<u8>, PngCompareError> {
    use wz_image::format::{actual_pages, actual_scale, uncompressed_data_size_scaled};
    use wz_image::TextureFormat;

    let (Ok(width), Ok(height)) = (u32::try_from(png.width), u32::try_from(png.height)) else {
        return Err(PngCompareError::SizeOverflow {
            width: png.width,
            height: png.height,
            format: png.format,
            scale: png.scale,
        });
    };
    let format = TextureFormat::from_u32(png.format as u32);
    if format == TextureFormat::Unknown {
        return Err(PngCompareError::UnknownFormat(png.format));
    }
    let scale = actual_scale(u32::from(png.scale));
    let pages = actual_pages(u32::try_from(png.pages).unwrap_or(0)) as usize;
    let bytes_per_page = uncompressed_data_size_scaled(format, scale, width, height).ok_or(
        PngCompareError::SizeOverflow {
            width: png.width,
            height: png.height,
            format: png.format,
            scale: png.scale,
        },
    )?;
    let expected =
        bytes_per_page
            .checked_mul(pages.max(1))
            .ok_or(PngCompareError::SizeOverflow {
                width: png.width,
                height: png.height,
                format: png.format,
                scale: png.scale,
            })?;

    let compressed = png.extract_raw_bytes(src)?;
    // 원본 `DeflateStream.Read(buffer)` 처럼 **기대 크기만큼만** 읽는다.
    // 스트림에 더 남아 있어도 `buffer.Length` 를 채우면 성공이고, 모자라면
    // `GetRawData()` 가 "Data size mismatch" 로 실패한다.
    // `decompress_zlib_compat` 이 완결 스트림(엄격)과 실전의 BFINAL=0
    // 스트림(tolerant)을 모두 처리한다.
    let mut raw = wz_image::decompress_zlib_compat(&compressed, expected)?;
    if raw.len() < expected {
        return Err(PngCompareError::SizeMismatch {
            expected,
            actual: raw.len(),
        });
    }
    raw.truncate(expected);
    Ok(raw)
}

/// 원본 `WzFileComparer.CompareData` 의 값 비교 규칙.
///
/// C# 은 타입별로 **일부 필드만** 비교한다. 예를 들어 사운드는 `offset` 을
/// 무시하고 `Ms`/`DataLength` 만, RawData/Video 는 `Length` 만 본다. arena 의
/// `PartialEq`(offset 포함)를 그대로 쓰면 같은 이미지라도 오프셋이 다르면
/// 변경으로 잘못 보고된다.
///
/// # `Pixel` 정책의 경계
///
/// 이 함수는 바이트 소스를 받지 않는다. 따라서 `PngComparison::Pixel` 을
/// 넘기면 **픽셀 바이트를 볼 수 없어** `SizeAndDataLength` 로 축소된다
/// (같은 파일이면 `true`). 이 축소는 조용한 오탐이 아니라 문서화된 계약이며,
/// 실제 픽셀 비교가 필요한 호출자는 [`values_equal_with_sources`] 또는
/// [`DiffEngine::diff_archives_with`] 를 쓴다.
///
/// 바이트를 읽었지만 실패한 경우(압축 해제 오류 등)는 `false`(변경)로
/// 접는다. 원본은 예외로 비교 전체를 중단하지만, diff 는 변경 목록을
/// 돌려주는 API 이므로 "확인 불가 = 변경" 이 더 보수적이다. 오류 원인을
/// 구분하려면 [`values_equal_with_sources`] 를 쓴다.
pub fn values_equal(
    old: Option<&wz_db::NodeValue>,
    new: Option<&wz_db::NodeValue>,
    png: PngComparison,
) -> bool {
    match values_equal_with_sources(old, new, png, PngByteSources::default()) {
        Ok(equal) => equal,
        Err(PngCompareError::MissingSource { .. }) => {
            // arena/dirtree 전용 경로 — 픽셀을 볼 수 없으므로 메타데이터 비교.
            values_equal_with_sources(
                old,
                new,
                PngComparison::SizeAndDataLength,
                PngByteSources::default(),
            )
            .unwrap_or(false)
        }
        Err(_) => false,
    }
}

/// [`values_equal`] 의 바이트 소스 지원 버전.
///
/// `Pixel` 정책에서만 소스를 사용한다. 나머지 정책/타입은 소스와 무관하다.
pub fn values_equal_with_sources(
    old: Option<&wz_db::NodeValue>,
    new: Option<&wz_db::NodeValue>,
    png: PngComparison,
    sources: PngByteSources<'_>,
) -> Result<bool, PngCompareError> {
    use wz_db::NodeValue;

    Ok(match (old, new) {
        // arena 의 디렉터리는 `None`, WZ Null 노드는 `Some(Null)` 이다.
        // C# 에서는 둘 다 노드 값 `null` 이므로 동일하게 취급한다.
        (None, None) | (None, Some(NodeValue::Null)) | (Some(NodeValue::Null), None) => true,
        (Some(NodeValue::Null), Some(NodeValue::Null)) => true,
        (None, Some(_)) | (Some(_), None) => false,
        (Some(a), Some(b)) => match (a, b) {
            (NodeValue::Canvas(a), NodeValue::Canvas(b)) => match png {
                PngComparison::SizeOnly => a.width == b.width && a.height == b.height,
                PngComparison::SizeAndDataLength => {
                    a.width == b.width && a.height == b.height && a.data_len == b.data_len
                }
                PngComparison::Pixel => {
                    // 원본 `WzFileComparer.cs:419`: pages 는 보지 않는다.
                    if !(a.width == b.width
                        && a.height == b.height
                        && a.format == b.format
                        && a.scale == b.scale)
                    {
                        return Ok(false);
                    }
                    let old_src = sources
                        .old
                        .ok_or(PngCompareError::MissingSource { side: PngSide::Old })?;
                    let new_src = sources
                        .new
                        .ok_or(PngCompareError::MissingSource { side: PngSide::New })?;
                    // 압축된 바이트가 같으면 푼 픽셀도 같다.
                    if a.data_len == b.data_len
                        && a.pages == b.pages
                        && a.extract_raw_bytes(old_src)? == b.extract_raw_bytes(new_src)?
                    {
                        return Ok(true);
                    }
                    // 주의: `PngRef` 가 완전히 같아도 서로 다른 아카이브일 수
                    // 있다. (두 버전이 같은 오프셋/길이를 쓰면서 내용만 다를 수
                    // 있으므로) 서술자 동일성으로 건너뛰면 안 된다.
                    let old_px = png_raw_pixels(a, old_src)?;
                    let new_px = png_raw_pixels(b, new_src)?;
                    old_px == new_px
                }
            },
            // `Wz_Sound`: Ms + DataLength (offset 무시)
            (NodeValue::Sound(a), NodeValue::Sound(b)) => {
                a.duration == b.duration && a.data_len == b.data_len
            }
            // `Wz_RawData` / `Wz_Video`: Length 만
            (NodeValue::RawData(a), NodeValue::RawData(b)) => a.len == b.len,
            (NodeValue::Video(a), NodeValue::Video(b)) => a.len == b.len,
            // 나머지(문자열/UOL/벡터/Convex/수치/불리언)는 타입+값 동일.
            _ => a == b,
        },
    })
}

/// Type of difference between two nodes
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffType {
    Append,
    Delete,
    Changed,
}

/// A diff result item
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffItem {
    pub path: String,
    pub diff_type: DiffType,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_value: Option<String>,
    /// 바뀐 것이 그림·소리·영상·원시 데이터인지. 표시용 값만으로는 알 수 없고(길이가 같으면 글자도
    /// 같다), 출력에는 넣지 않는다.
    #[serde(skip)]
    pub media: bool,
}

/// 값이 그림·소리·영상·원시 데이터인지.
fn is_media(val: Option<&wz_db::NodeValue>) -> bool {
    use wz_db::NodeValue::{Canvas, RawData, Sound, Video};
    matches!(val, Some(Canvas(_) | RawData(_) | Sound(_) | Video(_)))
}

fn format_node_value(val: Option<&wz_db::NodeValue>) -> Option<String> {
    use wz_db::NodeValue;
    match val? {
        NodeValue::Null => None,
        NodeValue::Short(v) => Some(v.to_string()),
        NodeValue::Int(v) => Some(v.to_string()),
        NodeValue::Long(v) => Some(v.to_string()),
        NodeValue::Uint(v) => Some(v.to_string()),
        NodeValue::Float(v) => Some(format!("{v}")),
        NodeValue::Double(v) => Some(format!("{v}")),
        NodeValue::Bool(v) => Some(v.to_string()),
        NodeValue::Str(s) => Some(s.to_string()),
        NodeValue::Uol(s) => Some(s.to_string()),
        NodeValue::Vector(v) => Some(format!("{},{}", v.x, v.y)),
        NodeValue::Canvas(p) => Some(format!("{}x{}@{}", p.width, p.height, p.format)),
        NodeValue::RawData(r) => Some(format!("raw:{}", r.len)),
        NodeValue::Video(v) => Some(format!("video:{}", v.len)),
        NodeValue::Sound(s) => Some(format!("sound:{}", s.data_len)),
        NodeValue::Convex(pts) => Some(format!("convex:{}", pts.len())),
    }
}

/// High-performance tree comparator
pub struct DiffEngine;

impl DiffEngine {
    /// Compare two `wz_core::image::Node` trees by adapting them into Arena storage
    pub fn diff_core_nodes(
        old_node: Option<&WzCoreNode>,
        new_node: Option<&WzCoreNode>,
        path: &str,
    ) -> Vec<DiffItem> {
        Self::diff_core_nodes_with(old_node, new_node, path, PngComparison::default())
    }

    /// Compare two `wz_core::image::Node` trees with an explicit PNG policy.
    ///
    /// 바이트 소스가 없으므로 `Pixel` 정책은 메타데이터 비교로 축소된다.
    /// 실제 픽셀 비교는 [`Self::diff_core_nodes_with_sources`] 를 쓴다.
    pub fn diff_core_nodes_with(
        old_node: Option<&WzCoreNode>,
        new_node: Option<&WzCoreNode>,
        path: &str,
        png: PngComparison,
    ) -> Vec<DiffItem> {
        Self::diff_core_nodes_with_sources(old_node, new_node, path, png, PngByteSources::default())
    }

    /// Compare two `wz_core::image::Node` trees with an explicit PNG policy
    /// and the byte sources that back each tree's `PngRef` offsets.
    ///
    /// `PngRef.offset` 은 해당 아카이브 파일 기준 절대 오프셋이므로
    /// 스트림 기반(`wz-cli --old-offset/--new-offset`) diff 에서도 여기에
    /// 아카이브 소스를 넘기면 `Pixel` 이 실제로 동작한다.
    pub fn diff_core_nodes_with_sources(
        old_node: Option<&WzCoreNode>,
        new_node: Option<&WzCoreNode>,
        path: &str,
        png: PngComparison,
        sources: PngByteSources<'_>,
    ) -> Vec<DiffItem> {
        let (old_arena, old_id) = match old_node {
            Some(n) => {
                let (a, root) = Arena::from_wz_node(n);
                (Some(a), Some(root))
            }
            None => (None, None),
        };

        let (new_arena, new_id) = match new_node {
            Some(n) => {
                let (a, root) = Arena::from_wz_node(n);
                (Some(a), Some(root))
            }
            None => (None, None),
        };

        let empty = Arena::new();
        Self::diff_arena_nodes_scoped(
            old_arena.as_ref().unwrap_or(&empty),
            new_arena.as_ref().unwrap_or(&empty),
            old_id,
            new_id,
            path,
            png,
            sources,
        )
    }

    /// Compare two `wz_core::dirtree::DirTree` structures by building unified Arena representations.
    pub fn diff_dirtree(
        old_tree: &wz_core::dirtree::DirTree,
        new_tree: &wz_core::dirtree::DirTree,
        root_name: &str,
    ) -> Vec<DiffItem> {
        Self::diff_dirtree_with(old_tree, new_tree, root_name, PngComparison::default())
    }

    /// Compare two `wz_core::dirtree::DirTree` structures with an explicit PNG policy.
    pub fn diff_dirtree_with(
        old_tree: &wz_core::dirtree::DirTree,
        new_tree: &wz_core::dirtree::DirTree,
        root_name: &str,
        png: PngComparison,
    ) -> Vec<DiffItem> {
        let (old_arena, old_root) = Self::dirtree_to_arena(old_tree, root_name);
        let (new_arena, new_root) = Self::dirtree_to_arena(new_tree, root_name);
        Self::diff_arena_nodes_with(
            &old_arena,
            &new_arena,
            Some(old_root),
            Some(new_root),
            root_name,
            png,
        )
    }

    /// Compare two full `WzArchive` instances, expanding `.img` entries when parseable.
    pub fn diff_archives(
        old_archive: &wz_core::WzArchive,
        old_tree: &wz_core::dirtree::DirTree,
        new_archive: &wz_core::WzArchive,
        new_tree: &wz_core::dirtree::DirTree,
        root_name: &str,
    ) -> Vec<DiffItem> {
        Self::diff_archives_with(
            old_archive,
            old_tree,
            new_archive,
            new_tree,
            root_name,
            PngComparison::default(),
        )
    }

    /// Compare two full `WzArchive` instances with an explicit PNG policy.
    ///
    /// 이 경로는 아카이브 바이트 소스를 알고 있으므로
    /// `PngComparison::Pixel` 이 **실제로 압축을 풀어 픽셀 바이트를 비교**한다.
    pub fn diff_archives_with(
        old_archive: &wz_core::WzArchive,
        old_tree: &wz_core::dirtree::DirTree,
        new_archive: &wz_core::WzArchive,
        new_tree: &wz_core::dirtree::DirTree,
        root_name: &str,
        png: PngComparison,
    ) -> Vec<DiffItem> {
        let (old_arena, old_root) = Self::archive_to_arena(old_archive, old_tree, root_name);
        let (new_arena, new_root) = Self::archive_to_arena(new_archive, new_tree, root_name);
        Self::diff_arena_nodes_scoped(
            &old_arena,
            &new_arena,
            Some(old_root),
            Some(new_root),
            root_name,
            png,
            PngByteSources::new(Some(old_archive.source()), Some(new_archive.source())),
        )
    }

    /// Converts a `WzArchive` and its `DirTree` into an `Arena`, expanding `.img` subtrees.
    pub fn archive_to_arena(
        archive: &wz_core::WzArchive,
        tree: &wz_core::dirtree::DirTree,
        root_name: &str,
    ) -> (Arena, NodeId) {
        let mut arena = Arena::with_root(root_name);
        let root = arena.root();
        let mut block_cursor = 0;
        Self::ingest_dir_block(
            &mut arena,
            root,
            &tree.root,
            &tree.blocks,
            &mut block_cursor,
            Some(archive),
        );
        (arena, root)
    }

    /// Converts a `DirTree` into a hierarchical `Arena` representation.
    pub fn dirtree_to_arena(tree: &wz_core::dirtree::DirTree, root_name: &str) -> (Arena, NodeId) {
        let mut arena = Arena::with_root(root_name);
        let root = arena.root();
        let mut block_cursor = 0;
        Self::ingest_dir_block(
            &mut arena,
            root,
            &tree.root,
            &tree.blocks,
            &mut block_cursor,
            None,
        );
        (arena, root)
    }

    fn ingest_dir_block(
        arena: &mut Arena,
        parent: NodeId,
        block: &wz_core::dirtree::DirBlock,
        blocks: &[wz_core::dirtree::DirBlock],
        block_cursor: &mut usize,
        archive: Option<&wz_core::WzArchive>,
    ) {
        use wz_core::dirtree::node_type;
        use wz_db::NodeValue;
        for e in &block.entries {
            let name = e
                .name
                .clone()
                .unwrap_or_else(|| std::sync::Arc::from("<ref>"));
            if e.node_type == node_type::DIRECTORY {
                let dir_id = arena.add_node(parent, name, None);
                if let Some(sub_block) = blocks.get(*block_cursor) {
                    *block_cursor += 1;
                    Self::ingest_dir_block(arena, dir_id, sub_block, blocks, block_cursor, archive);
                }
            } else {
                let parsed_img = archive.and_then(|arch| {
                    let off = e.offset?;
                    arch.parse_image_at(off).ok()
                });
                if let Some(img_root) = parsed_img {
                    let img_id = arena.add_node(parent, name, None);
                    if let Some(wz_core::image::ImageValue::Property(inner)) = &img_root.value {
                        for ch in &inner.children {
                            arena.ingest(img_id, ch);
                        }
                    }
                    for ch in &img_root.children {
                        arena.ingest(img_id, ch);
                    }
                } else {
                    arena.add_node(parent, name, Some(NodeValue::Int(e.data_len)));
                }
            }
        }
    }

    /// Recursively collects an entire subtree as Append or Delete items
    fn collect_subtree(
        arena: &Arena,
        id: NodeId,
        diff_type: DiffType,
        path: &str,
    ) -> Vec<DiffItem> {
        let val_str = format_node_value(arena.value(id));
        let (desc, old_value, new_value) = match diff_type {
            DiffType::Append => (format!("Added node: {}", path), None, val_str),
            DiffType::Delete => (format!("Deleted node: {}", path), val_str, None),
            DiffType::Changed => (
                format!("Modified value at {}", path),
                val_str.clone(),
                val_str,
            ),
        };
        let mut items = vec![DiffItem {
            path: path.to_string(),
            diff_type,
            description: desc,
            old_value,
            new_value,
            media: is_media(arena.value(id)),
        }];
        let mut child_ids: Vec<NodeId> = arena.children(id).to_vec();
        child_ids.sort_by(|&a, &b| {
            wz_core::text::natural_cmp(arena.name(a).unwrap_or(""), arena.name(b).unwrap_or(""))
        });
        for cid in child_ids {
            if let Some(c_name) = arena.name(cid) {
                let subpath = if path.is_empty() {
                    c_name.to_string()
                } else {
                    format!("{}/{}", path, c_name)
                };
                items.extend(Self::collect_subtree(arena, cid, diff_type, &subpath));
            }
        }
        items
    }

    /// Compare two `wz-db` Arena nodes recursively (원본 기본 PNG 정책).
    pub fn diff_arena_nodes(
        old_arena: &Arena,
        new_arena: &Arena,
        old_id: Option<NodeId>,
        new_id: Option<NodeId>,
        path: &str,
    ) -> Vec<DiffItem> {
        Self::diff_arena_nodes_with(
            old_arena,
            new_arena,
            old_id,
            new_id,
            path,
            PngComparison::default(),
        )
    }

    /// Compare two `wz-db` Arena nodes recursively with an explicit PNG policy.
    ///
    /// arena 만으로는 픽셀 바이트를 읽을 수 없으므로 `Pixel` 은
    /// `SizeAndDataLength` 로 축소된다. 바이트 소스가 있으면
    /// [`Self::diff_arena_nodes_scoped`] 를 쓴다.
    pub fn diff_arena_nodes_with(
        old_arena: &Arena,
        new_arena: &Arena,
        old_id: Option<NodeId>,
        new_id: Option<NodeId>,
        path: &str,
        png: PngComparison,
    ) -> Vec<DiffItem> {
        Self::diff_arena_nodes_scoped(
            old_arena,
            new_arena,
            old_id,
            new_id,
            path,
            png,
            PngByteSources::default(),
        )
    }

    /// [`Self::diff_arena_nodes_with`] + 캔버스 바이트 소스.
    ///
    /// 소스는 재귀 전체에 그대로 전달된다. 없으면 `Pixel` 은 메타데이터
    /// 비교로 축소된다(문서화된 경계).
    pub fn diff_arena_nodes_scoped(
        old_arena: &Arena,
        new_arena: &Arena,
        old_id: Option<NodeId>,
        new_id: Option<NodeId>,
        path: &str,
        png: PngComparison,
        sources: PngByteSources<'_>,
    ) -> Vec<DiffItem> {
        match (old_id, new_id) {
            (None, Some(nid)) => Self::collect_subtree(new_arena, nid, DiffType::Append, path),
            (Some(oid), None) => Self::collect_subtree(old_arena, oid, DiffType::Delete, path),
            (Some(oid), Some(nid)) => {
                let mut items = Vec::new();
                let o_val = old_arena.value(oid);
                let n_val = new_arena.value(nid);

                // `Pixel` 은 소스가 필요한데, arena 경로에는 없을 수 있다.
                // 그 경우 `values_equal` 과 같은 규칙(메타데이터로 축소)을 쓴다.
                let equal = match values_equal_with_sources(o_val, n_val, png, sources) {
                    Ok(equal) => equal,
                    Err(PngCompareError::MissingSource { .. }) => values_equal(o_val, n_val, png),
                    // 바이트를 읽지 못하면 변경으로 보고한다 (보수적).
                    Err(_) => false,
                };
                if !equal {
                    items.push(DiffItem {
                        path: path.to_string(),
                        diff_type: DiffType::Changed,
                        description: format!("Modified value at {}", path),
                        old_value: format_node_value(o_val),
                        new_value: format_node_value(n_val),
                        media: is_media(o_val) && is_media(n_val),
                    });
                }

                // Match children by borrowed &str name without heap allocation
                let mut child_names: Vec<&str> = Vec::new();
                fn collect_names<'a>(arena: &'a Arena, id: NodeId, names: &mut Vec<&'a str>) {
                    for &cid in arena.children(id) {
                        if let Some(name) = arena.name(cid) {
                            if !names.contains(&name) {
                                names.push(name);
                            }
                        }
                    }
                }

                collect_names(old_arena, oid, &mut child_names);
                collect_names(new_arena, nid, &mut child_names);
                child_names.sort_by(|a, b| wz_core::text::natural_cmp(a, b));

                for name in child_names {
                    let o_child = old_arena.find_child(oid, name);
                    let n_child = new_arena.find_child(nid, name);
                    let subpath = if path.is_empty() {
                        name.to_string()
                    } else {
                        format!("{}/{}", path, name)
                    };
                    items.extend(Self::diff_arena_nodes_scoped(
                        old_arena, new_arena, o_child, n_child, &subpath, png, sources,
                    ));
                }

                items
            }
            (None, None) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::ImageValue;
    use wz_db::NodeValue;

    /// zlib(stored) 스트림. 같은 입력 길이면 출력 길이도 같다.
    fn zlib_stored(raw: &[u8]) -> Vec<u8> {
        use flate2::{write::ZlibEncoder, Compression};
        use std::io::Write;
        let mut e = ZlibEncoder::new(Vec::new(), Compression::none());
        e.write_all(raw).unwrap();
        let mut out = e.finish().unwrap();
        // 실제 WZ 페이로드와 같이 78 9C 헤더로 맞춘다 (FLEVEL 만 다르다).
        out[0] = 0x78;
        out[1] = 0x9C;
        out
    }

    /// `PngRef` 페이로드 영역을 담은 메모리 소스.
    ///
    /// 레이아웃: `[padding 16][flag 0x00][zlib stream]`.
    fn canvas_source(zlib: &[u8]) -> (Arc<dyn ByteSource>, PngRef) {
        const PAD: usize = 16;
        let mut buf = vec![0u8; PAD];
        buf.push(0x00); // 페이로드 첫 바이트(플래그) — 원본도 1바이트 건너뛴다.
        buf.extend_from_slice(zlib);
        let src: Arc<dyn ByteSource> = Arc::new(wz_pool::MemorySource::new(buf));
        let png = PngRef {
            width: 2,
            height: 2,
            format: 2, // ARGB8888 → 2*2*4 = 16 bytes
            scale: 0,
            pages: 1,
            unknown1: 0,
            data_len: (1 + zlib.len()) as u32,
            offset: PAD as u64,
            sub_property: None,
        };
        (src, png)
    }

    /// 그림·소리 같은 것이 바뀐 차이에만 `media` 가 켜지고, JSON 에는 나오지 않는다.
    #[test]
    fn media_changes_are_marked_but_not_written() {
        let (_, png) = canvas_source(&[0]);
        let wider = PngRef {
            width: 4,
            ..png.clone()
        };
        let convex = |x| NodeValue::Convex(vec![wz_core::image::Vec2 { x, y: 0 }].into());
        let items = |old: NodeValue, new: NodeValue| {
            let tree = |value| {
                let mut arena = Arena::with_root("r");
                let root = arena.root();
                arena.add_node(root, "v", Some(value));
                arena
            };
            let (old, new) = (tree(old), tree(new));
            DiffEngine::diff_arena_nodes(&old, &new, Some(old.root()), Some(new.root()), "")
        };
        let picture = items(NodeValue::Canvas(png), NodeValue::Canvas(wider));
        assert!(picture[0].media);
        let points = items(convex(1), convex(2));
        assert_eq!(points[0].old_value, points[0].new_value);
        assert!(!points[0].media);
        let json = serde_json::to_value(&picture[0]).unwrap();
        assert!(json.get("media").is_none());
    }

    /// `Pixel` 은 압축 해제된 픽셀 바이트를 본다.
    ///
    /// `data_len` 이 같아도 내용이 다르면 `false` — `SizeAndDataLength` 와
    /// 구분되는 지점이다.
    #[test]
    fn pixel_compares_decompressed_bytes() {
        let raw_a = [0x11u8; 16];
        let raw_b = [0x22u8; 16];
        let za = zlib_stored(&raw_a);
        let zb = zlib_stored(&raw_b);
        assert_eq!(za.len(), zb.len(), "같은 data_len 케이스여야 한다");

        let (src_a, png_a) = canvas_source(&za);
        let (src_b, png_b) = canvas_source(&zb);
        let old = NodeValue::Canvas(png_a.clone());
        let new = NodeValue::Canvas(png_b);
        let sources = PngByteSources::new(Some(&src_a), Some(&src_b));

        assert!(
            values_equal_with_sources(
                Some(&old),
                Some(&new),
                PngComparison::SizeAndDataLength,
                sources
            )
            .unwrap(),
            "data_len 은 같다"
        );
        assert!(
            !values_equal_with_sources(Some(&old), Some(&new), PngComparison::Pixel, sources)
                .unwrap(),
            "픽셀 내용이 다르면 Pixel 은 false"
        );

        // 같은 픽셀을 다른 오프셋에 둔 경우 → true.
        let (src_c, png_c) = canvas_source(&za);
        let new_same = NodeValue::Canvas(png_c);
        assert!(values_equal_with_sources(
            Some(&old),
            Some(&new_same),
            PngComparison::Pixel,
            PngByteSources::new(Some(&src_a), Some(&src_c))
        )
        .unwrap());

        // 같은 소스 위의 자기 자신 → true.
        assert!(values_equal_with_sources(
            Some(&old),
            Some(&old),
            PngComparison::Pixel,
            PngByteSources::new(Some(&src_a), Some(&src_a)),
        )
        .unwrap());
    }

    /// `Pixel` 의 전제 조건: width/height/format/scale. pages 는 무시.
    #[test]
    fn pixel_requires_matching_geometry_and_format() {
        let z = zlib_stored(&[0u8; 16]);
        let (src, png) = canvas_source(&z);
        let old = NodeValue::Canvas(png.clone());
        let sources = PngByteSources::new(Some(&src), Some(&src));

        for mutate in [
            |p: &mut PngRef| p.width = 3,
            |p: &mut PngRef| p.height = 3,
            |p: &mut PngRef| p.format = 1,
            |p: &mut PngRef| p.scale = 1,
        ] {
            let mut other = png.clone();
            mutate(&mut other);
            let new = NodeValue::Canvas(other);
            assert!(
                !values_equal_with_sources(Some(&old), Some(&new), PngComparison::Pixel, sources)
                    .unwrap(),
                "메타데이터가 다르면 Pixel 은 false"
            );
        }

        // pages 는 무시한다 (원본 주석: KMST 가 전부 1 로 바꿨다).
        let mut other = png;
        other.pages = 2;
        let new = NodeValue::Canvas(other);
        // pages 가 2 면 기대 크기가 32바이트가 되어 실제 데이터(16)와 달라
        // 오류가 날 수 있다. 원본도 이 경우 예외를 던진다 → 변경으로 접힌다.
        let _ = values_equal_with_sources(Some(&old), Some(&new), PngComparison::Pixel, sources);
    }

    /// 바이트 소스가 없는 경로(arena/dirtree)는 `Pixel` 을 메타데이터 비교로
    /// 축소한다 — 문서화된 경계. 엄격 API 는 `MissingSource` 를 돌려준다.
    #[test]
    fn pixel_without_sources_is_explicitly_reduced() {
        let z = zlib_stored(&[0u8; 16]);
        let (_, png) = canvas_source(&z);
        let old = NodeValue::Canvas(png.clone());
        let new = NodeValue::Canvas(png);

        assert!(
            values_equal(Some(&old), Some(&new), PngComparison::Pixel),
            "소스 없는 Pixel 은 SizeAndDataLength 로 축소된다"
        );
        assert!(values_equal_with_sources(
            Some(&old),
            Some(&new),
            PngComparison::SizeAndDataLength,
            PngByteSources::default()
        )
        .unwrap());
        match values_equal_with_sources(
            Some(&old),
            Some(&new),
            PngComparison::Pixel,
            PngByteSources::default(),
        ) {
            Err(PngCompareError::MissingSource { .. }) => {}
            other => panic!("MissingSource 여야 한다: {other:?}"),
        }
    }

    /// 압축 해제 크기가 기대와 다르면 오류(원본은 예외).
    #[test]
    fn pixel_size_mismatch_is_error() {
        let z = zlib_stored(&[0u8; 8]); // 기대 16바이트인데 8바이트
        let (src, png) = canvas_source(&z);
        match png_raw_pixels(&png, &src) {
            Err(PngCompareError::SizeMismatch { expected, actual }) => {
                assert_eq!((expected, actual), (16, 8));
            }
            other => panic!("SizeMismatch 여야 한다: {other:?}"),
        }
    }

    #[test]
    fn test_core_node_diff() {
        let mut old_root = WzCoreNode::new("Character");
        let mut old_child = WzCoreNode::new("00002000.img");
        old_child.value = Some(ImageValue::Int(100));
        old_root.children.push(old_child);

        let mut new_root = WzCoreNode::new("Character");
        let mut new_child1 = WzCoreNode::new("00002000.img");
        new_child1.value = Some(ImageValue::Int(200)); // changed
        let mut new_child2 = WzCoreNode::new("00002001.img");
        new_child2.value = Some(ImageValue::Int(300)); // added
        new_root.children.push(new_child1);
        new_root.children.push(new_child2);

        let diffs = DiffEngine::diff_core_nodes(Some(&old_root), Some(&new_root), "Character");
        assert_eq!(diffs.len(), 2);

        let changed = diffs
            .iter()
            .find(|d| d.path == "Character/00002000.img")
            .unwrap();
        assert_eq!(changed.diff_type, DiffType::Changed);

        let added = diffs
            .iter()
            .find(|d| d.path == "Character/00002001.img")
            .unwrap();
        assert_eq!(added.diff_type, DiffType::Append);
    }

    #[test]
    fn test_arena_diff() {
        let old_arena = Arena::with_root("Base");
        let old_root_id = old_arena.root();

        let mut new_arena = Arena::with_root("Base");
        let new_root_id = new_arena.root();
        new_arena.add_node(new_root_id, "zmap.img", None);

        let diffs = DiffEngine::diff_arena_nodes(
            &old_arena,
            &new_arena,
            Some(old_root_id),
            Some(new_root_id),
            "Base",
        );

        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].diff_type, DiffType::Append);
        assert_eq!(diffs[0].path, "Base/zmap.img");
    }

    #[test]
    fn test_dirtree_diff() {
        use wz_core::dirtree::{node_type, DirBlock, DirTree, RawEntry};

        let old_tree = DirTree {
            root: DirBlock {
                entries: vec![RawEntry {
                    node_type: node_type::IMAGE,
                    name: Some("item.img".into()),
                    name_ref: None,
                    data_len: 1024,
                    cs32: 0,
                    file_pos: 0,
                    offset: Some(100),
                }],
            },
            blocks: vec![],
        };

        let new_tree = DirTree {
            root: DirBlock {
                entries: vec![
                    RawEntry {
                        node_type: node_type::IMAGE,
                        name: Some("item.img".into()),
                        name_ref: None,
                        data_len: 2048, // changed size
                        cs32: 0,
                        file_pos: 0,
                        offset: Some(100),
                    },
                    RawEntry {
                        node_type: node_type::IMAGE,
                        name: Some("mob.img".into()), // added
                        name_ref: None,
                        data_len: 512,
                        cs32: 0,
                        file_pos: 0,
                        offset: Some(200),
                    },
                ],
            },
            blocks: vec![],
        };

        let diffs = DiffEngine::diff_dirtree(&old_tree, &new_tree, "Data.wz");
        assert_eq!(diffs.len(), 2);

        let changed = diffs.iter().find(|d| d.path == "Data.wz/item.img").unwrap();
        assert_eq!(changed.diff_type, DiffType::Changed);

        let added = diffs.iter().find(|d| d.path == "Data.wz/mob.img").unwrap();
        assert_eq!(added.diff_type, DiffType::Append);
    }

    #[test]
    fn test_nested_dirtree_diff() {
        use wz_core::dirtree::{node_type, DirBlock, DirTree, RawEntry};

        // Old: Dir "Map" containing "Map0"
        let old_tree = DirTree {
            root: DirBlock {
                entries: vec![RawEntry {
                    node_type: node_type::DIRECTORY,
                    name: Some("Map".into()),
                    name_ref: None,
                    data_len: 0,
                    cs32: 0,
                    file_pos: 0,
                    offset: Some(10),
                }],
            },
            blocks: vec![DirBlock {
                entries: vec![RawEntry {
                    node_type: node_type::IMAGE,
                    name: Some("Map0.img".into()),
                    name_ref: None,
                    data_len: 100,
                    cs32: 0,
                    file_pos: 0,
                    offset: Some(20),
                }],
            }],
        };

        // New: Dir "Map" containing "Map0" (changed) and "Map1" (added)
        let new_tree = DirTree {
            root: DirBlock {
                entries: vec![RawEntry {
                    node_type: node_type::DIRECTORY,
                    name: Some("Map".into()),
                    name_ref: None,
                    data_len: 0,
                    cs32: 0,
                    file_pos: 0,
                    offset: Some(10),
                }],
            },
            blocks: vec![DirBlock {
                entries: vec![
                    RawEntry {
                        node_type: node_type::IMAGE,
                        name: Some("Map0.img".into()),
                        name_ref: None,
                        data_len: 150,
                        cs32: 0,
                        file_pos: 0,
                        offset: Some(20),
                    },
                    RawEntry {
                        node_type: node_type::IMAGE,
                        name: Some("Map1.img".into()),
                        name_ref: None,
                        data_len: 200,
                        cs32: 0,
                        file_pos: 0,
                        offset: Some(30),
                    },
                ],
            }],
        };

        let diffs = DiffEngine::diff_dirtree(&old_tree, &new_tree, "Map.wz");
        assert_eq!(diffs.len(), 2);

        let map0 = diffs
            .iter()
            .find(|d| d.path == "Map.wz/Map/Map0.img")
            .unwrap();
        assert_eq!(map0.diff_type, DiffType::Changed);

        let map1 = diffs
            .iter()
            .find(|d| d.path == "Map.wz/Map/Map1.img")
            .unwrap();
        assert_eq!(map1.diff_type, DiffType::Append);
    }
}
