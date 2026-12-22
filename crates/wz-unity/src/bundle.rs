//! 원본 `UnityFsBundle`: UnityFS 번들을 열고 블록 단위로 임의 읽기를 한다.
//!
//! 헤더(빅 엔디언): `"UnityFS\0"` | version u32 | unityVersion cstr | unityRevision cstr |
//! size i64 | compressedBlocksInfoSize u32 | uncompressedBlocksInfoSize u32 | flags u32.
//! flags: `0x3F` blocksInfo 압축(0 raw, 2·3 LZ4/LZ4HC), `0x80` blocksInfo 가 파일 끝,
//! `0x200` blocksInfo 뒤 데이터를 16 으로 정렬. 버전 7 이상은 헤더 뒤를 16 으로 정렬한다.
//! blocksInfo: hash[16] | blockCount u32 | (uncompressed u32, compressed u32, flags u16)* |
//! nodeCount u32 | (offset i64, size i64, flags u32, name cstr)*.
//! 노드 범위는 모든 블록을 푼 뒤 이어 붙인 주소 공간 기준이다.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use crate::error::{unity_err, Result};
use crate::reader::ByteReader;
use crate::stream::{wrap_if_shielded, DataStream, FileStream};

const FLAG_BLOCKS_INFO_AT_END: u32 = 0x80;
const FLAG_BLOCK_INFO_NEED_PADDING_AT_START: u32 = 0x200;
const SUPPORTED_FILE_VERSION: u32 = 8;
const MAX_BLOCKS_INFO_SIZE: u64 = 256 * 1024 * 1024;
const MAX_BLOCK_COUNT: u32 = 1_000_000;
const MAX_NODE_COUNT: u32 = 1_000_000;
const MAX_BLOCK_SIZE: u32 = 512 * 1024 * 1024;
const MAX_READ_SIZE: usize = 1024 * 1024 * 1024;
const BLOCK_CACHE_CAPACITY: usize = 8;
const SIGNATURE: &[u8; 8] = b"UnityFS\0";

/// 번들 안 노드 하나(SerializedFile 또는 `.resS` 같은 자원 파일).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleNode {
    /// 푼 데이터 영역 시작 기준 위치.
    pub offset: u64,
    pub size: u64,
    pub flags: u32,
    pub name: String,
}

impl BundleNode {
    /// flags 의 0x4: SerializedFile 이다(아니면 `.resS` 같은 자원).
    pub fn is_serialized_file(&self) -> bool {
        self.flags & 4 != 0
    }
}

#[derive(Debug, Clone, Copy)]
struct Block {
    uncompressed: u32,
    compressed: u32,
    flags: u16,
}

#[derive(Default)]
struct BlockCache {
    blocks: HashMap<usize, std::sync::Arc<Vec<u8>>>,
    order: Vec<usize>,
}

/// 열린 UnityFS 번들. 여러 스레드에서 읽어도 된다.
pub struct UnityFsBundle {
    source: Box<dyn DataStream>,
    blocks: Vec<Block>,
    block_file_offsets: Vec<u64>,
    /// `prefix[i]` = i 번째 블록이 시작하는 푼 주소. 길이는 블록 수 + 1.
    prefix: Vec<u64>,
    nodes: Vec<BundleNode>,
    cache: Mutex<BlockCache>,
}

impl std::fmt::Debug for UnityFsBundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnityFsBundle")
            .field("blocks", &self.blocks.len())
            .field("nodes", &self.nodes)
            .finish()
    }
}

impl UnityFsBundle {
    /// 디스크의 번들 파일을 연다.
    pub fn open(path: &Path) -> Result<Self> {
        Self::from_stream(Box::new(FileStream::open(path)?))
    }

    /// 아무 임의 읽기 원천에서 연다. Addressable Shield 로 감쌌으면 먼저 푼다.
    pub fn from_stream(source: Box<dyn DataStream>) -> Result<Self> {
        let source = wrap_if_shielded(source)?;
        let mut bundle = Self {
            source,
            blocks: Vec::new(),
            block_file_offsets: Vec::new(),
            prefix: Vec::new(),
            nodes: Vec::new(),
            cache: Mutex::new(BlockCache::default()),
        };
        bundle.parse()?;
        Ok(bundle)
    }

    pub fn nodes(&self) -> &[BundleNode] {
        &self.nodes
    }

    /// 푼 데이터 영역 전체 크기.
    pub fn decompressed_size(&self) -> u64 {
        self.prefix.last().copied().unwrap_or(0)
    }

    /// 이름(대소문자 구분)으로 노드를 찾는다.
    pub fn find_node(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.name == name)
    }

    /// 노드 안 `[offset, offset+length)` 를 읽는다. 걸치는 블록만 푼다.
    pub fn read_node_range(
        &self,
        node_index: usize,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>> {
        let node = self
            .nodes
            .get(node_index)
            .ok_or_else(|| unity_err!("노드 번호가 범위를 벗어났다: {node_index}"))?;
        if length > MAX_READ_SIZE {
            return Err(unity_err!("한 번에 읽는 크기가 한도를 넘는다: {length}"));
        }
        if node.size < length as u64 || offset > node.size - length as u64 {
            return Err(unity_err!(
                "노드 {} 읽기가 범위를 벗어났다: 위치 {offset}, 길이 {length}, 크기 {}",
                node.name,
                node.size
            ));
        }
        self.read_data_range(node.offset + offset, length)
    }

    /// 노드 전체를 읽는다.
    pub fn read_node(&self, node_index: usize) -> Result<Vec<u8>> {
        let size = self
            .nodes
            .get(node_index)
            .ok_or_else(|| unity_err!("노드 번호가 범위를 벗어났다: {node_index}"))?
            .size;
        let size = usize::try_from(size).map_err(|_| unity_err!("노드가 너무 크다: {size}"))?;
        self.read_node_range(node_index, 0, size)
    }

    /// 푼 주소 공간 기준 `[offset, offset+length)` 를 읽는다.
    pub fn read_data_range(&self, offset: u64, length: usize) -> Result<Vec<u8>> {
        if length == 0 {
            return Ok(Vec::new());
        }
        if length > MAX_READ_SIZE {
            return Err(unity_err!("한 번에 읽는 크기가 한도를 넘는다: {length}"));
        }
        let (first, last) = blocks_for_range(&self.prefix, offset, length)
            .ok_or_else(|| unity_err!("데이터 범위를 벗어났다: 위치 {offset}, 길이 {length}"))?;
        let mut out = Vec::with_capacity(length);
        let mut cursor = offset;
        for index in first..=last {
            let block = self.decompress_block(index)?;
            let inner = (cursor - self.prefix[index]) as usize;
            if inner > block.len() {
                return Err(unity_err!("블록 안 위치가 범위를 벗어났다"));
            }
            let take = (length - out.len()).min(block.len() - inner);
            out.extend_from_slice(&block[inner..inner + take]);
            cursor += take as u64;
        }
        Ok(out)
    }

    /// 캐시를 비운다.
    pub fn clear_block_cache(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            *cache = BlockCache::default();
        }
    }

    fn parse(&mut self) -> Result<()> {
        let file_len = self.source.len();
        let mut head = vec![0u8; file_len.min(256) as usize];
        self.source.read_at(0, &mut head)?;
        let mut r = ByteReader::new(&head, false);
        let signature = r
            .take(8)
            .map_err(|_| unity_err!("UnityFS 파일이 아니다(너무 짧다)"))?;
        if signature != SIGNATURE {
            let printable: String = signature
                .iter()
                .map(|&b| {
                    if (0x20..0x7F).contains(&b) {
                        b as char
                    } else {
                        '?'
                    }
                })
                .collect();
            return Err(unity_err!("UnityFS 파일이 아니다(서명 = {printable})"));
        }
        let file_version = r.u32()?;
        if file_version != SUPPORTED_FILE_VERSION {
            return Err(unity_err!("지원하지 않는 UnityFS 버전: {file_version}"));
        }
        r.cstring()?; // unityVersion
        r.cstring()?; // unityRevision
        let bundle_size = r.i64()?;
        if bundle_size < 0 || bundle_size as u64 > file_len {
            return Err(unity_err!(
                "번들 크기가 이상하다: {bundle_size}(파일 {file_len} 바이트)"
            ));
        }
        let bundle_size = bundle_size as u64;
        let compressed_info = r.u32()? as u64;
        let uncompressed_info = r.u32()? as u64;
        if compressed_info == 0
            || compressed_info > MAX_BLOCKS_INFO_SIZE
            || uncompressed_info == 0
            || uncompressed_info > MAX_BLOCKS_INFO_SIZE
        {
            return Err(unity_err!(
                "blocksInfo 크기가 이상하다: 압축 {compressed_info}, 풀면 {uncompressed_info}"
            ));
        }
        let flags = r.u32()?;
        let header_end = align_up(r.position() as u64, 16);
        if header_end > bundle_size {
            return Err(unity_err!("번들 헤더가 번들 크기를 넘는다"));
        }
        let info_pos = if flags & FLAG_BLOCKS_INFO_AT_END != 0 {
            bundle_size - compressed_info.min(bundle_size)
        } else {
            header_end
        };
        let info_end = info_pos + compressed_info;
        if info_pos < header_end || info_end > bundle_size {
            return Err(unity_err!(
                "blocksInfo 범위를 벗어났다: {info_pos}..{info_end}, 번들 {bundle_size}"
            ));
        }
        let mut packed = vec![0u8; compressed_info as usize];
        self.source.read_at(info_pos, &mut packed)?;
        let info = match flags & 0x3F {
            0 => {
                if packed.len() as u64 != uncompressed_info {
                    return Err(unity_err!(
                        "raw blocksInfo 크기가 맞지 않는다: {} != {uncompressed_info}",
                        packed.len()
                    ));
                }
                packed
            }
            2 | 3 => lz4_decompress(&packed, uncompressed_info as usize)
                .map_err(|e| unity_err!("LZ4 풀기 실패: blocksInfo: {e}"))?,
            other => return Err(unity_err!("지원하지 않는 blocksInfo 압축 방식: {other}")),
        };
        let total = self.parse_blocks_info(&info)?;

        let data_base = if flags & FLAG_BLOCKS_INFO_AT_END != 0 {
            header_end
        } else {
            header_end + compressed_info
        };
        let data_start = if flags & FLAG_BLOCK_INFO_NEED_PADDING_AT_START != 0 {
            align_up(data_base, 16)
        } else {
            data_base
        };
        let mut file_pos = data_start;
        let mut data_pos = 0u64;
        self.prefix.push(0);
        for block in &self.blocks {
            self.block_file_offsets.push(file_pos);
            file_pos += block.compressed as u64;
            data_pos += block.uncompressed as u64;
            self.prefix.push(data_pos);
        }
        let data_limit = if flags & FLAG_BLOCKS_INFO_AT_END != 0 {
            info_pos
        } else {
            bundle_size
        };
        if data_start > data_limit || file_pos > data_limit {
            return Err(unity_err!(
                "블록 데이터 영역이 범위를 벗어났다: {data_start}..{file_pos}, 한계 {data_limit}"
            ));
        }
        if data_pos != total {
            return Err(unity_err!("블록을 푼 크기가 맞지 않는다"));
        }
        for node in &self.nodes {
            if node.size > data_pos || node.offset > data_pos - node.size {
                return Err(unity_err!(
                    "노드 {} 범위 {}..{} 가 푼 데이터 크기 {data_pos} 를 넘는다",
                    node.name,
                    node.offset,
                    node.offset.saturating_add(node.size)
                ));
            }
        }
        Ok(())
    }

    fn parse_blocks_info(&mut self, info: &[u8]) -> Result<u64> {
        let mut r = ByteReader::new(info, false);
        r.skip(16)?; // hash
        let block_count = r.u32()?;
        if block_count == 0
            || block_count > MAX_BLOCK_COUNT
            || block_count as usize > r.remaining() / 10
        {
            return Err(unity_err!("블록 개수가 이상하다: {block_count}"));
        }
        for _ in 0..block_count {
            let uncompressed = r.u32()?;
            let compressed = r.u32()?;
            let flags = r.u16()?;
            if uncompressed == 0
                || compressed == 0
                || uncompressed > MAX_BLOCK_SIZE
                || compressed > MAX_BLOCK_SIZE
            {
                return Err(unity_err!(
                    "블록 크기가 이상하다: 압축 {compressed}, 풀면 {uncompressed}"
                ));
            }
            match flags & 0x3F {
                0 if compressed != uncompressed => {
                    return Err(unity_err!(
                        "raw 블록 크기가 맞지 않는다: {compressed} != {uncompressed}"
                    ))
                }
                0 | 2 | 3 => {}
                other => {
                    return Err(unity_err!(
                        "지원하지 않는 블록 압축 방식: {other}(raw·LZ4·LZ4HC 만)"
                    ))
                }
            }
            self.blocks.push(Block {
                uncompressed,
                compressed,
                flags,
            });
        }
        let node_count = r.u32()?;
        if node_count > MAX_NODE_COUNT || node_count as usize > r.remaining() / 21 {
            return Err(unity_err!("노드 개수가 이상하다: {node_count}"));
        }
        for _ in 0..node_count {
            let offset = r.i64()?;
            let size = r.i64()?;
            if offset < 0 || size < 0 {
                return Err(unity_err!(
                    "노드 위치·크기가 음수다: 위치 {offset}, 크기 {size}"
                ));
            }
            let flags = r.u32()?;
            let name = r.cstring()?;
            self.nodes.push(BundleNode {
                offset: offset as u64,
                size: size as u64,
                flags,
                name,
            });
        }
        Ok(self.blocks.iter().map(|b| b.uncompressed as u64).sum())
    }

    fn decompress_block(&self, index: usize) -> Result<std::sync::Arc<Vec<u8>>> {
        if let Ok(mut cache) = self.cache.lock() {
            if let Some(hit) = cache.blocks.get(&index).cloned() {
                cache.order.retain(|&i| i != index);
                cache.order.push(index);
                return Ok(hit);
            }
        }
        let block = *self
            .blocks
            .get(index)
            .ok_or_else(|| unity_err!("블록 번호가 범위를 벗어났다: {index}"))?;
        let mut raw = vec![0u8; block.compressed as usize];
        self.source
            .read_at(self.block_file_offsets[index], &mut raw)?;
        let data = match block.flags & 0x3F {
            0 => raw,
            2 | 3 => lz4_decompress(&raw, block.uncompressed as usize)
                .map_err(|e| unity_err!("LZ4 풀기 실패: 블록 {index}: {e}"))?,
            other => return Err(unity_err!("지원하지 않는 블록 압축 방식: {other}")),
        };
        let data = std::sync::Arc::new(data);
        if let Ok(mut cache) = self.cache.lock() {
            if let Some(hit) = cache.blocks.get(&index).cloned() {
                return Ok(hit);
            }
            if cache.order.len() >= BLOCK_CACHE_CAPACITY {
                let evict = cache.order.remove(0);
                cache.blocks.remove(&evict);
            }
            cache.blocks.insert(index, data.clone());
            cache.order.push(index);
        }
        Ok(data)
    }
}

/// 원본은 실패만 검사하고 푼 길이가 모자라도 나머지를 0 으로 둔다. 같게 한다.
fn lz4_decompress(input: &[u8], size: usize) -> std::result::Result<Vec<u8>, String> {
    let mut out = vec![0u8; size];
    lz4_flex::block::decompress_into(input, &mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub(crate) fn align_up(value: u64, alignment: u64) -> u64 {
    value.div_ceil(alignment) * alignment
}

/// `[offset, offset+length)` 가 걸치는 블록의 처음·끝 번호(둘 다 포함).
fn blocks_for_range(prefix: &[u64], offset: u64, length: usize) -> Option<(usize, usize)> {
    if prefix.len() < 2 || length == 0 {
        return None;
    }
    let end = offset.checked_add(length as u64)?;
    if end > *prefix.last()? {
        return None;
    }
    let find = |value: u64| prefix.partition_point(|&p| p <= value) - 1;
    let first = find(offset);
    let last = find(end - 1);
    (last >= first).then_some((first, last))
}

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod testing {
    //! 시험용 UnityFS 번들 만들기.

    pub struct NodeSpec<'a> {
        pub name: &'a str,
        pub flags: u32,
        pub data: &'a [u8],
    }

    /// `block_size` 단위로 블록을 자르고, `lz4` 면 블록과 blocksInfo 를 LZ4 로 싼다.
    pub fn build(
        nodes: &[NodeSpec<'_>],
        block_size: usize,
        lz4: bool,
        info_at_end: bool,
    ) -> Vec<u8> {
        let mut data = Vec::new();
        let mut entries = Vec::new();
        for node in nodes {
            entries.push((
                data.len() as i64,
                node.data.len() as i64,
                node.flags,
                node.name,
            ));
            data.extend_from_slice(node.data);
        }
        let mut blocks = Vec::new();
        let mut packed_data = Vec::new();
        for chunk in data.chunks(block_size) {
            let packed = if lz4 {
                lz4_flex::block::compress(chunk)
            } else {
                chunk.to_vec()
            };
            blocks.push((
                chunk.len() as u32,
                packed.len() as u32,
                if lz4 { 3u16 } else { 0 },
            ));
            packed_data.extend_from_slice(&packed);
        }
        let mut info = vec![0u8; 16];
        info.extend_from_slice(&(blocks.len() as u32).to_be_bytes());
        for (u, c, f) in &blocks {
            info.extend_from_slice(&u.to_be_bytes());
            info.extend_from_slice(&c.to_be_bytes());
            info.extend_from_slice(&f.to_be_bytes());
        }
        info.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for (offset, size, flags, name) in &entries {
            info.extend_from_slice(&offset.to_be_bytes());
            info.extend_from_slice(&size.to_be_bytes());
            info.extend_from_slice(&flags.to_be_bytes());
            info.extend_from_slice(name.as_bytes());
            info.push(0);
        }
        let packed_info = if lz4 {
            lz4_flex::block::compress(&info)
        } else {
            info.clone()
        };
        let mut flags = if lz4 { 2u32 } else { 0 };
        if info_at_end {
            flags |= super::FLAG_BLOCKS_INFO_AT_END;
        }
        let mut head = super::SIGNATURE.to_vec();
        head.extend_from_slice(&8u32.to_be_bytes());
        head.extend_from_slice(b"5.x.x\0");
        head.extend_from_slice(b"2022.3.0f1\0");
        let size_at = head.len();
        head.extend_from_slice(&0i64.to_be_bytes());
        head.extend_from_slice(&(packed_info.len() as u32).to_be_bytes());
        head.extend_from_slice(&(info.len() as u32).to_be_bytes());
        head.extend_from_slice(&flags.to_be_bytes());
        head.resize(super::align_up(head.len() as u64, 16) as usize, 0);
        let mut out = head;
        if info_at_end {
            out.extend_from_slice(&packed_data);
            out.extend_from_slice(&packed_info);
        } else {
            out.extend_from_slice(&packed_info);
            out.extend_from_slice(&packed_data);
        }
        let total = out.len() as i64;
        out[size_at..size_at + 8].copy_from_slice(&total.to_be_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{build, NodeSpec};
    use super::*;
    use crate::stream::{shield_for_test, MemoryStream};

    fn payload(len: usize, seed: u8) -> Vec<u8> {
        (0..len)
            .map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed))
            .collect()
    }

    fn open(bytes: Vec<u8>) -> Result<UnityFsBundle> {
        UnityFsBundle::from_stream(Box::new(MemoryStream::new(bytes)))
    }

    #[test]
    fn reads_nodes_across_blocks_in_every_layout() {
        let a = payload(300, 1);
        let b = payload(90, 9);
        for lz4 in [false, true] {
            for at_end in [false, true] {
                let bytes = build(
                    &[
                        NodeSpec {
                            name: "CAB-a",
                            flags: 4,
                            data: &a,
                        },
                        NodeSpec {
                            name: "CAB-a.resS",
                            flags: 0,
                            data: &b,
                        },
                    ],
                    128,
                    lz4,
                    at_end,
                );
                let bundle = open(bytes).unwrap();
                assert_eq!(bundle.nodes().len(), 2, "lz4={lz4} end={at_end}");
                assert!(bundle.nodes()[0].is_serialized_file());
                assert!(!bundle.nodes()[1].is_serialized_file());
                assert_eq!(bundle.decompressed_size(), 390);
                assert_eq!(bundle.read_node(0).unwrap(), a);
                let i = bundle.find_node("CAB-a.resS").unwrap();
                assert_eq!(bundle.read_node(i).unwrap(), b);
                // 블록 경계(128)에 걸친 범위
                assert_eq!(bundle.read_node_range(0, 120, 20).unwrap(), a[120..140]);
                assert!(bundle.read_node_range(1, 80, 20).is_err());
            }
        }
    }

    #[test]
    fn shielded_bundles_open_like_plain_ones() {
        let a = payload(200, 3);
        let bytes = build(
            &[NodeSpec {
                name: "CAB-x",
                flags: 4,
                data: &a,
            }],
            64,
            true,
            false,
        );
        let shielded = shield_for_test(&bytes, 64, [1; 32], [2; 16]);
        let bundle = open(shielded).unwrap();
        assert_eq!(bundle.read_node(0).unwrap(), a);
    }

    #[test]
    fn rejects_bad_signature_version_and_compression() {
        assert!(open(b"NotUnity........".to_vec())
            .unwrap_err()
            .message()
            .contains("UnityFS"));
        let good = build(
            &[NodeSpec {
                name: "n",
                flags: 4,
                data: &[1, 2, 3],
            }],
            64,
            false,
            false,
        );
        let mut bad_version = good.clone();
        bad_version[11] = 7;
        assert!(open(bad_version).unwrap_err().message().contains("버전"));
        // blocksInfo 압축 방식 1(LZMA)은 원본도 거부한다.
        let flags_at = 8 + 4 + 6 + 11 + 8 + 4 + 4;
        let mut lzma = good.clone();
        lzma[flags_at + 3] = 1;
        assert!(open(lzma).unwrap_err().message().contains("압축"));
        // 잘린 파일
        let mut cut = good;
        cut.truncate(40);
        assert!(open(cut).is_err());
    }

    #[test]
    fn block_ranges_use_the_prefix_sums() {
        let prefix = [0, 10, 20, 25];
        assert_eq!(blocks_for_range(&prefix, 0, 10), Some((0, 0)));
        assert_eq!(blocks_for_range(&prefix, 9, 2), Some((0, 1)));
        assert_eq!(blocks_for_range(&prefix, 20, 5), Some((2, 2)));
        assert_eq!(blocks_for_range(&prefix, 20, 6), None);
        assert_eq!(blocks_for_range(&prefix, 0, 0), None);
    }
}
