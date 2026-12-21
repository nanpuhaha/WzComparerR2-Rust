//! 퍼징 타깃(`fuzz/fuzz_targets/*.rs`) 본문. 타깃 파일은 입력을 이 함수에 넘기기만 한다(#46).
//!
//! 워크스페이스 멤버라서 `tests/regressions.rs` 가 `fuzz/regressions/<타깃>/` 회귀 시드와
//! 합성 시드를 3 OS 게이트에서 돌린다. nightly·cargo-fuzz 없이도 이전에 찾은 패닉·과할당이
//! 다시 생기지 않는지 확인한다.

use std::sync::Arc;

use wz_core::patch::PatchHeader;
use wz_core::{ms, ImageValue, Node, WzArchive};
use wz_image::TextureFormat;
use wz_pool::{ByteSource, MemorySource};

/// 한 입력에서 파싱할 이미지 엔트리 수 상한. 큰 디렉터리로 시간만 쓰지 않게 한다.
const MAX_IMAGES: usize = 8;
/// 노드 트리 방문 상한.
const MAX_NODES: usize = 4096;

fn source(data: &[u8], name: &str) -> Arc<dyn ByteSource> {
    Arc::new(MemorySource::named(data.to_vec(), name))
}

fn walk(node: &Node, budget: &mut usize) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    if let Some(ImageValue::Str(s) | ImageValue::Uol(s)) = &node.value {
        let _ = s.len();
    }
    for child in node.object_children() {
        walk(child, budget);
    }
}

/// WZ(PKG1/PKG2) 와 MS 아카이브: 버전 감지 → 디렉터리 트리 → 이미지 트리.
pub fn run_archive(data: &[u8]) {
    // 첫 바이트 홀짝으로 이름을 바꿔 MS 경로(`try_open_ms`)와 WZ 경로를 둘 다 탄다.
    let name = if data.first().is_some_and(|b| b & 1 == 1) {
        "Data/Mob/Mob_000.ms"
    } else {
        "Data/Mob/Mob_000.wz"
    };
    let src = source(data, name);
    // PKG2(KMST1196+) 의 `hashVersion` 자동 감지는 원본처럼 2³² 전수 탐색이라 입력 하나에 수 초가
    // 걸린다(설계상 비용, 퍼저에서는 시간 초과로만 보인다). PKG1 이 아니면 입력 끝 4바이트를
    // `hashVersion` 으로 강제해 전수 탐색을 건너뛰고, 후보 하나의 검증·디렉터리 파싱은 그대로 탄다.
    // WZ 가 아니면(감지 실패) 0 으로 둬야 MS 경로(`try_open_ms`)를 탄다.
    let pkg2 = wz_core::detect::detect(src.as_ref()).is_ok_and(|d| !d.profile.starts_with("PKG1"));
    let forced = if !pkg2 || data.len() < 4 {
        0
    } else {
        let tail = &data[data.len() - 4..];
        u64::from(u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]) | 1)
    };
    let Ok(archive) = WzArchive::open_source(src, forced) else {
        return;
    };
    let Ok(tree) = archive.read_tree() else {
        return;
    };
    let offsets = image_offsets(&tree);
    for offset in offsets {
        if let Ok(node) = archive.parse_image_at(offset) {
            let mut budget = MAX_NODES;
            walk(&node, &mut budget);
        }
    }
}

/// 파싱할 이미지 오프셋, 앞에서 [`MAX_IMAGES`] 개.
///
/// 디렉터리 블록은 깊이 우선 전위 순서로 평탄화돼 있다(`DirTree::blocks`). 디렉터리 항목도
/// `offset` 을 가지므로, 이미지 항목만 골라야 예산이 디렉터리 표가 아닌 이미지 파서에 쓰인다.
fn image_offsets(tree: &wz_core::dirtree::DirTree) -> Vec<u64> {
    use wz_core::dirtree::node_type::{IMAGE, IMAGE_NAMED_BY_REF};
    std::iter::once(&tree.root)
        .chain(&tree.blocks)
        .flat_map(|block| &block.entries)
        .filter(|entry| matches!(entry.node_type, IMAGE | IMAGE_NAMED_BY_REF))
        .filter_map(|entry| entry.offset)
        .take(MAX_IMAGES)
        .collect()
}

/// 타깃 본문: 입력 바이트 하나를 받아 파싱하고 결과는 버린다.
pub type Target = fn(&[u8]);

/// [`run_archive`] 등 타깃 이름과 본문 표. 회귀 시험과 시드 생성이 같은 이름을 쓴다.
pub const TARGETS: &[(&str, Target)] = &[
    ("wz_archive", run_archive),
    ("ms_file", run_ms),
    ("patch_file", run_patch),
    ("texture_decode", run_texture),
    ("sound_format", run_sound),
];

/// MS v1/v2 헤더·엔트리 테이블과 엔트리 복호화.
pub fn run_ms(data: &[u8]) {
    let src = source(data, "Data/Mob/Mob_000.ms");
    if let Ok(file) = ms::read(&src, "Data/Mob/Mob_000.ms") {
        for entry in file.entries.iter().take(MAX_IMAGES) {
            let _ = ms::decrypt_entry(src.as_ref(), &file, entry);
        }
    }
    if let Ok(file) = ms::read_v2(&src, "Data/Mob/Mob_000.ms") {
        for entry in file.entries.iter().take(MAX_IMAGES) {
            let _ = ms::decrypt_v2_entry(src.as_ref(), &file, entry);
        }
    }
}

/// `.patch` 헤더(SFX 꼬리 포함)와 파트 목록.
pub fn run_patch(data: &[u8]) {
    let src = source(data, "fuzz.patch");
    if let Ok(header) = PatchHeader::parse(&src) {
        let _ = header.read_patch(&src);
    }
}

/// 텍스처 디코더. 입력 앞 14바이트가 형식·크기·배율·페이지, 나머지가 픽셀 바이트다.
///
/// 크기는 실제 파일처럼 32비트 그대로 받는다. 크기 필드로 거대한 버퍼를 잡는 경로는
/// 퍼저의 메모리 상한(`-rss_limit_mb`·`-malloc_limit_mb`)에 걸린다.
pub fn run_texture(data: &[u8]) {
    if data.len() < 14 {
        return;
    }
    let u32_at = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    let format = TextureFormat::from_u32(u32_at(0));
    let width = u32_at(4);
    let height = u32_at(8);
    let scale = u32::from(data[12]);
    let pages = u32::from(data[13] & 0x0F);
    let page = u32::from(data[13] >> 4);
    let body = &data[14..];
    let _ = wz_image::decode_to_rgba8(format, width, height, body);
    let _ = wz_image::decode_page_to_rgba8(format, width, height, scale, pages, page, body);
    let _ = wz_image::decode_raw_page_to_rgba8(format, width, height, scale, pages, page, body);
}

/// 사운드 `WAVEFORMATEX` 헤더.
pub fn run_sound(data: &[u8]) {
    let _ = wz_core::decode_wave_format(data);
}

fn patch_file(parts: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    // `Vec` 에 쓰는 압축은 실패하지 않는다. 실패해도 빈 페이로드 시드가 될 뿐이다.
    let payload = enc
        .write_all(parts)
        .and_then(|()| enc.finish())
        .unwrap_or_default();
    let mut data = vec![0u8; 16];
    data[8..12].copy_from_slice(&200i32.to_le_bytes());
    let crc = wz_core::compute_patch_checksum(&payload, 0);
    data[12..16].copy_from_slice(&crc.to_le_bytes());
    data.extend_from_slice(&payload);
    data
}

/// 시드 하나: `(타깃, 파일 이름, 바이트)`.
pub type Seed = (&'static str, String, Vec<u8>);

/// 합성 시작 코퍼스. 결정적이다.
#[must_use]
pub fn seeds() -> Vec<Seed> {
    let mut out = Vec::new();

    // WZ 아카이브: PKG1 합성 팩들. 첫 바이트가 짝수라 `.wz` 이름으로 열린다.
    let (mob, mob_links) = corpus_builder::outlink_mob_pkg1();
    let packs: [(&str, Vec<u8>); 7] = [
        ("sounds", corpus_builder::sounds_pkg1()),
        ("models", corpus_builder::models_pkg1()),
        ("props", corpus_builder::props_pkg1()),
        ("strings", corpus_builder::strings_pkg1()),
        ("quests", corpus_builder::quests_pkg1()),
        ("outlink_mob", mob),
        ("outlink_links", mob_links),
    ];
    for (name, bytes) in packs {
        out.push(("wz_archive", name.to_owned(), bytes));
    }

    // MS: 헤더 판정까지 가는 최소 입력. 테이블은 SNOW2 키스트림 XOR 라 변이가 그대로 닿는다.
    out.push(("ms_file", "zeros_1k".to_owned(), vec![0u8; 1024]));

    // .patch: 파트 하나(Create)와 SFX 꼬리.
    let mut create = Vec::new();
    create.extend_from_slice(b"Base.wz");
    create.push(0);
    create.extend_from_slice(&10i32.to_le_bytes());
    create.extend_from_slice(&12345u32.to_le_bytes());
    create.extend_from_slice(&[0xAA; 10]);
    let patch = patch_file(&create);
    let mut sfx = b"MZ".to_vec();
    sfx.resize(64, 0);
    sfx.extend_from_slice(&patch);
    sfx.extend_from_slice(&u32::try_from(patch.len()).unwrap_or(0).to_le_bytes());
    sfx.extend_from_slice(&0u32.to_le_bytes());
    sfx.extend_from_slice(&0xF2F7_FBF3u32.to_le_bytes());
    out.push(("patch_file", "create".to_owned(), patch));
    out.push(("patch_file", "sfx".to_owned(), sfx));

    // 텍스처: corpus-builder 텍스처 케이스를 [`run_texture`] 입력 형식으로.
    for case in corpus_builder::texture_corpus() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&case.format.to_le_bytes());
        bytes.extend_from_slice(&case.width.to_le_bytes());
        bytes.extend_from_slice(&case.height.to_le_bytes());
        bytes.push(case.scale);
        bytes.push(u8::try_from(case.pages.clamp(0, 15)).unwrap_or(0));
        bytes.extend_from_slice(&case.texels);
        out.push(("texture_decode", case.id(), bytes));
    }

    // 사운드 WAVEFORMATEX: PCM 16비트 스테레오.
    let mut wave = Vec::new();
    wave.extend_from_slice(&1u16.to_le_bytes());
    wave.extend_from_slice(&2u16.to_le_bytes());
    wave.extend_from_slice(&44_100u32.to_le_bytes());
    wave.extend_from_slice(&176_400u32.to_le_bytes());
    wave.extend_from_slice(&4u16.to_le_bytes());
    wave.extend_from_slice(&16u16.to_le_bytes());
    wave.extend_from_slice(&0u16.to_le_bytes());
    out.push(("sound_format", "pcm16".to_owned(), wave));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::dirtree::{node_type, DirBlock, DirTree, RawEntry};

    fn entry(node_type: u8, offset: u64) -> RawEntry {
        RawEntry {
            node_type,
            name: None,
            name_ref: None,
            data_len: 0,
            cs32: 0,
            file_pos: offset,
            offset: Some(offset),
        }
    }

    #[test]
    fn image_budget_skips_directories() {
        let dirs = (0..MAX_IMAGES as u64 + 2).map(|i| entry(node_type::DIRECTORY, i));
        let tree = DirTree {
            root: DirBlock {
                entries: dirs.collect(),
            },
            blocks: vec![DirBlock {
                entries: vec![
                    entry(node_type::IMAGE, 100),
                    entry(node_type::IMAGE_NAMED_BY_REF, 101),
                ],
            }],
        };
        assert_eq!(image_offsets(&tree), vec![100, 101]);
    }
}
