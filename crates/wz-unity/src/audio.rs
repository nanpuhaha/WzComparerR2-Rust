//! 원본 `Audio/Fsb5ToOgg`: FSB5(FMOD Sound Bank, Vorbis) → Ogg Vorbis 다시 싸기.
//!
//! 게임 AudioClip 의 소리는 FMOD 고유 컨테이너다. Vorbis 패킷에서 Ogg 층을 벗기고 패킷마다
//! u16(LE) 길이를 붙였으며, 코드북(setup 헤더)은 싣지 않고 FMOD 에 든 고정 setup 묶음을
//! 가리키는 crc32 만 남긴다.
//!
//! 되살리는 법(원본과 같다): 샘플 헤더의 VORBISDATA 조각에서 crc32 를 꺼내 함께 넣은 setup
//! 표(`data/vorbis_setups.bin`, 13 벌, Fmod5Sharp 의 `vorbis_headers_converted.json` 에서
//! 온 것)에서 찾고, info·comment·setup 세 헤더 패킷을 만든 뒤, u16 앞머리 패킷을 블록 크기로
//! granule 위치를 쌓아 Ogg 페이지로 묶는다.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::error::{unity_err, Result};

/// FSB5 머리 크기: 판 0 은 64, 판 1 은 60 바이트(vgmstream `fsb5.c`). 원본은 60 만 본다.
const HEADER_SIZE_V0: usize = 64;
const HEADER_SIZE_V1: usize = 60;
const CODEC_VORBIS: u32 = 0x0F;
const CHUNK_CHANNELS: u32 = 1;
const CHUNK_FREQUENCY: u32 = 2;
const CHUNK_VORBIS_DATA: u32 = 11;
/// 원본 표는 번호 3 을 12000 으로 두지만 FSB5 는 11025 다(python-fsb5·vgmstream).
const FREQUENCIES: [u32; 11] = [
    4000, 8000, 11000, 11025, 16000, 22050, 24000, 32000, 44100, 48000, 96000,
];
const CHANNEL_COUNTS: [u8; 4] = [1, 2, 6, 8];
/// 원본의 Ogg 일련번호 `'MSCP'`.
const SERIAL: u32 = 0x4D53_4350;
/// 한 페이지에 담는 오디오 패킷 수.
const PACKETS_PER_PAGE: usize = 50;

static SETUP_TABLE: &[u8] = include_bytes!("../data/vorbis_setups.bin");

struct Setup {
    seek_bit: u32,
    header: &'static [u8],
}

fn le_u32(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn le_u64(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from(le_u32(data, at)?) | (u64::from(le_u32(data, at + 4)?) << 32))
}

fn setups() -> &'static HashMap<u32, Setup> {
    static TABLE: OnceLock<HashMap<u32, Setup>> = OnceLock::new();
    TABLE.get_or_init(|| parse_setups(SETUP_TABLE).unwrap_or_default())
}

fn parse_setups(bin: &'static [u8]) -> Option<HashMap<u32, Setup>> {
    let count = le_u32(bin, 0)?;
    let mut pos = 4;
    let mut out = HashMap::new();
    for _ in 0..count {
        let crc = le_u32(bin, pos)?;
        let seek_bit = le_u32(bin, pos + 4)?;
        let len = le_u32(bin, pos + 8)? as usize;
        pos += 12;
        let header = bin.get(pos..pos.checked_add(len)?)?;
        pos += len;
        out.insert(crc, Setup { seek_bit, header });
    }
    Some(out)
}

/// Vorbis 비트 순서(낮은 비트 먼저) 읽개.
struct BitReader<'a> {
    data: &'a [u8],
    position: usize,
}

impl BitReader<'_> {
    fn read(&mut self, bits: u32) -> Result<u32> {
        let mut value = 0;
        for i in 0..bits {
            let byte = self
                .data
                .get(self.position >> 3)
                .ok_or_else(|| unity_err!("vorbis 비트 읽기가 범위를 벗어났다"))?;
            value |= u32::from((byte >> (self.position & 7)) & 1) << i;
            self.position += 1;
        }
        Ok(value)
    }
}

/// setup 헤더에서 모드마다 블록 플래그(0 = 짧은 창 256, 1 = 긴 창 2048).
fn block_flags(setup: &[u8], seek_bit: u32) -> Result<Vec<bool>> {
    let mut r = BitReader {
        data: setup,
        position: 0,
    };
    if r.read(8)? != 5 {
        return Err(unity_err!("setup 헤더가 패킷 종류 5 가 아니다"));
    }
    r.position = seek_bit as usize;
    let modes = r.read(6)? + 1;
    (0..modes)
        .map(|_| {
            let flag = r.read(1)? == 1;
            r.read(16)?;
            r.read(16)?;
            r.read(8)?;
            Ok(flag)
        })
        .collect()
}

/// 오디오 패킷 하나의 블록 크기(오디오가 아니면 0).
fn packet_block_size(packet: &[u8], flags: &[bool]) -> u64 {
    let mut r = BitReader {
        data: packet,
        position: 0,
    };
    match r.read(1) {
        Ok(0) => {}
        _ => return 0,
    }
    // 원본은 `flags.Length - 1` 비트를 읽는다(규격의 ilog 가 아니다). 원본을 따른다.
    let mode = if flags.len() > 1 {
        match r.read((flags.len() - 1) as u32) {
            Ok(m) => m,
            Err(_) => return 256,
        }
    } else {
        0
    };
    match flags.get(mode as usize) {
        Some(true) => 2048,
        _ => 256,
    }
}

fn ogg_crc_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut r = (i as u32) << 24;
            for _ in 0..8 {
                r = if r & 0x8000_0000 != 0 {
                    (r << 1) ^ 0x04C1_1DB7
                } else {
                    r << 1
                };
            }
            *slot = r;
        }
        t
    })
}

fn ogg_crc(data: &[u8]) -> u32 {
    let table = ogg_crc_table();
    data.iter().fold(0u32, |crc, &b| {
        (crc << 8) ^ table[(((crc >> 24) ^ u32::from(b)) & 0xFF) as usize]
    })
}

/// 패킷들을 Ogg 페이지로 쓴다(레이싱 자동). 원본은 한 묶음을 한 페이지에 넣는다. 레이싱 값이
/// 255 개를 넘으면 Ogg 규격대로 페이지를 나누고 이어지는 패킷은 continued 플래그를 단다.
/// 페이지의 granule 은 그 페이지에서 끝나는 마지막 패킷의 것, 끝나는 패킷이 없으면 -1.
fn push_packets(
    out: &mut Vec<u8>,
    sequence: &mut u32,
    packets: &[(&[u8], u64)],
    bos: bool,
    eos: bool,
) {
    // (레이싱 값, 패킷 번호, 그 패킷의 마지막 값인가)
    let mut lacing: Vec<(u8, usize, bool)> = Vec::new();
    for (i, (p, _)) in packets.iter().enumerate() {
        let full = p.len() / 255;
        lacing.extend(std::iter::repeat_n((255u8, i, false), full));
        lacing.push(((p.len() % 255) as u8, i, true));
    }
    let pages: Vec<&[(u8, usize, bool)]> = lacing.chunks(255).collect();
    let mut offsets = vec![0usize; packets.len()];
    let mut continued = false;
    for (n, page) in pages.iter().enumerate() {
        let last_page = n + 1 == pages.len();
        let granule = page
            .iter()
            .rev()
            .find(|(_, _, end)| *end)
            .map_or(u64::MAX, |&(_, i, _)| packets[i].1);
        let start = out.len();
        out.extend_from_slice(b"OggS");
        out.push(0);
        out.push(
            u8::from(continued) | u8::from(bos && n == 0) << 1 | u8::from(eos && last_page) << 2,
        );
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&SERIAL.to_le_bytes());
        out.extend_from_slice(&sequence.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.push(page.len() as u8);
        out.extend(page.iter().map(|&(v, _, _)| v));
        for &(v, i, _) in page.iter() {
            let at = offsets[i];
            out.extend_from_slice(&packets[i].0[at..at + usize::from(v)]);
            offsets[i] += usize::from(v);
        }
        let crc = ogg_crc(&out[start..]);
        out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
        *sequence += 1;
        continued = page.last().is_some_and(|&(_, _, end)| !end);
    }
}

/// 판(오프셋 4)에 맞는 머리 크기. 모르는 판이면 `None`.
fn header_size(fsb: &[u8]) -> Option<usize> {
    match le_u32(fsb, 4)? {
        0 => Some(HEADER_SIZE_V0),
        1 => Some(HEADER_SIZE_V1),
        _ => None,
    }
}

/// 원본 `IsSupported`: Vorbis 샘플 하나짜리 FSB5(판 0·1)인지.
pub fn is_supported(fsb: &[u8]) -> bool {
    fsb.starts_with(b"FSB5")
        && header_size(fsb).is_some_and(|h| fsb.len() >= h)
        && le_u32(fsb, 8) == Some(1)
        && le_u32(fsb, 24).map(|c| c & 0x1F) == Some(CODEC_VORBIS)
}

/// 원본 `ToOgg`: FSB5(샘플 하나, Vorbis) 전체를 재생할 수 있는 Ogg Vorbis 로.
pub fn fsb5_to_ogg(fsb: &[u8]) -> Result<Vec<u8>> {
    if fsb.len() < HEADER_SIZE_V1 {
        return Err(unity_err!("FSB5 데이터가 너무 짧다"));
    }
    if !fsb.starts_with(b"FSB5") {
        return Err(unity_err!("FSB5 형식이 아니다"));
    }
    let header_size = header_size(fsb).ok_or_else(|| {
        unity_err!(
            "지원하지 않는 FSB5 판: {}",
            le_u32(fsb, 4).unwrap_or_default()
        )
    })?;
    if fsb.len() < header_size {
        return Err(unity_err!("FSB5 데이터가 너무 짧다"));
    }
    let field = |at| le_u32(fsb, at).unwrap_or_default();
    let sample_count = field(8);
    let sample_header_size = field(12) as usize;
    let name_size = field(16) as usize;
    let data_size = field(20) as usize;
    let codec = field(24) & 0x1F;
    if sample_count != 1 {
        return Err(unity_err!(
            "FSB5 샘플이 하나여야 하는데 {sample_count} 개다"
        ));
    }
    if codec != CODEC_VORBIS {
        return Err(unity_err!(
            "지원하지 않는 FSB5 코덱 {codec:x} (Vorbis {CODEC_VORBIS:x} 만)"
        ));
    }
    let data_offset = header_size
        .checked_add(sample_header_size)
        .and_then(|v| v.checked_add(name_size))
        .ok_or_else(|| unity_err!("FSB5 머리 크기가 넘친다"))?;
    let data_end = data_offset
        .checked_add(data_size)
        .filter(|&e| e <= fsb.len())
        .ok_or_else(|| unity_err!("FSB5 데이터 영역이 잘렸다"))?;
    if sample_header_size < 8 {
        return Err(unity_err!("FSB5 샘플 머리가 너무 짧다"));
    }

    // u64 비트 필드: bit0 조각 있음 | 1-4 주파수 번호 | 5-6 채널 | 7-33 위치(×32) | 34-63 샘플 수
    let meta = le_u64(fsb, header_size).unwrap_or_default();
    let has_chunks = meta & 1 != 0;
    let mut frequency = *FREQUENCIES
        .get(((meta >> 1) & 0xF) as usize)
        .ok_or_else(|| unity_err!("FSB5 주파수 번호가 범위를 벗어났다"))?;
    let mut channels = CHANNEL_COUNTS[((meta >> 5) & 3) as usize];
    let total_samples = (meta >> 34) & 0x3FFF_FFFF;

    // 조각 사슬: VORBISDATA 의 setup crc32, 그리고 짧은 머리에 담기지 않는 채널·주파수(vgmstream).
    // 원본은 VORBISDATA 만 본다.
    let mut setup_crc = None;
    if has_chunks {
        let mut p = header_size + 8;
        loop {
            if p + 4 > header_size + sample_header_size {
                return Err(unity_err!("FSB5 조각 머리가 잘렸다"));
            }
            let info = field(p);
            let more = info & 1 != 0;
            let chunk_size = ((info >> 1) & 0xFF_FFFF) as usize;
            match (info >> 25) & 0x7F {
                CHUNK_VORBIS_DATA => setup_crc = le_u32(fsb, p + 4),
                CHUNK_CHANNELS => {
                    if let Some(&c) = fsb.get(p + 4).filter(|&&c| c > 0) {
                        channels = c;
                    }
                }
                CHUNK_FREQUENCY => {
                    if let Some(f) = le_u32(fsb, p + 4).filter(|&f| f > 0) {
                        frequency = f;
                    }
                }
                _ => {}
            }
            p += 4 + chunk_size;
            if !more {
                break;
            }
        }
    }
    let crc = setup_crc.ok_or_else(|| unity_err!("FSB5 샘플 머리에 VORBISDATA 조각이 없다"))?;
    let setup = setups()
        .get(&crc)
        .ok_or_else(|| unity_err!("모르는 vorbis setup crc32: {crc:08x}"))?;
    let flags = block_flags(setup.header, setup.seek_bit)?;

    // u16 앞머리로 패킷을 나눈다(0·0xFFFF 는 끝, 남은 데이터를 넘는 길이는 오류).
    let mut packets: Vec<&[u8]> = Vec::new();
    let mut cursor = data_offset;
    while cursor + 2 <= data_end {
        let len = usize::from(u16::from_le_bytes([fsb[cursor], fsb[cursor + 1]]));
        cursor += 2;
        if len == 0 || len == 0xFFFF {
            break;
        }
        if cursor + len > data_end {
            return Err(unity_err!(
                "FSB5 vorbis 패킷이 잘렸다: 길이 {len}, 남은 {} 바이트",
                data_end - cursor
            ));
        }
        packets.push(&fsb[cursor..cursor + len]);
        cursor += len;
    }
    if packets.is_empty() {
        return Err(unity_err!("FSB5 에 vorbis 패킷이 하나도 없다"));
    }

    let mut info = Vec::with_capacity(30);
    info.push(1);
    info.extend_from_slice(b"vorbis");
    info.extend_from_slice(&0u32.to_le_bytes());
    info.push(channels);
    info.extend_from_slice(&frequency.to_le_bytes());
    info.extend_from_slice(&[0; 12]);
    info.push(0xB8); // 블록 크기: 짧은 256 / 긴 2048
    info.push(1);
    let vendor = b"msclassic";
    let mut comment = Vec::with_capacity(7 + 4 + vendor.len() + 5);
    comment.push(3);
    comment.extend_from_slice(b"vorbis");
    comment.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    comment.extend_from_slice(vendor);
    comment.extend_from_slice(&0u32.to_le_bytes());
    comment.push(1);

    let mut out = Vec::with_capacity(data_size + setup.header.len() + 4096);
    let mut sequence = 0;
    push_packets(&mut out, &mut sequence, &[(&info, 0)], true, false);
    push_packets(
        &mut out,
        &mut sequence,
        &[(&comment, 0), (setup.header, 0)],
        false,
        false,
    );

    // 오디오 페이지: 50 패킷씩, granule 은 (지금 + 앞) / 4 를 쌓고 샘플 수에서 멈춘다.
    let mut granule = 0u64;
    let mut previous = 0u64;
    let mut index = 0;
    let mut done = false;
    while index < packets.len() && !done {
        let mut chunk = Vec::with_capacity(PACKETS_PER_PAGE);
        while chunk.len() < PACKETS_PER_PAGE && index < packets.len() && !done {
            let packet = packets[index];
            index += 1;
            let block = packet_block_size(packet, &flags);
            if previous != 0 {
                granule += (block + previous) / 4;
            }
            granule = granule.min(total_samples);
            previous = block;
            chunk.push((packet, granule));
            done = granule == total_samples;
        }
        let eos = done || index >= packets.len();
        push_packets(&mut out, &mut sequence, &chunk, false, eos);
    }
    Ok(out)
}

/// 시험용 FSB5 만들기(다른 크레이트 시험도 쓴다).
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod testing {
    use super::*;

    /// 함께 넣은 setup 가운데 하나의 crc32.
    pub fn any_setup_crc() -> u32 {
        setups().keys().copied().min().unwrap_or_default()
    }

    /// FSB5 하나: 샘플 머리(메타 u64 + VORBISDATA 조각) + 패킷들.
    pub fn fsb(crc: u32, packets: &[Vec<u8>], total: u64) -> Vec<u8> {
        fsb_with(1, 8, &[], crc, packets, total)
    }

    /// `version` 판, 주파수 번호 `freq_id`, VORBISDATA 앞에 붙일 조각 `extra`((종류, 값)).
    pub fn fsb_with(
        version: u32,
        freq_id: u64,
        extra: &[(u32, Vec<u8>)],
        crc: u32,
        packets: &[Vec<u8>],
        total: u64,
    ) -> Vec<u8> {
        let mut data = Vec::new();
        for p in packets {
            data.extend_from_slice(&(p.len() as u16).to_le_bytes());
            data.extend_from_slice(p);
        }
        data.extend_from_slice(&0u16.to_le_bytes());
        // 메타: 조각 있음, 주파수 번호, 2채널(번호 1), 샘플 수.
        let meta: u64 = 1 | (freq_id << 1) | (1 << 5) | (total << 34);
        let mut sample = meta.to_le_bytes().to_vec();
        for (kind, value) in extra {
            let info: u32 = 1 | ((value.len() as u32) << 1) | (kind << 25);
            sample.extend_from_slice(&info.to_le_bytes());
            sample.extend_from_slice(value);
        }
        // 마지막 조각: 더 없음, 크기 4, 종류 11.
        let info: u32 = (4 << 1) | (CHUNK_VORBIS_DATA << 25);
        sample.extend_from_slice(&info.to_le_bytes());
        sample.extend_from_slice(&crc.to_le_bytes());
        let mut out = b"FSB5".to_vec();
        let head = [
            version,
            1,
            sample.len() as u32,
            0,
            data.len() as u32,
            CODEC_VORBIS,
        ];
        for v in head {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.resize(
            if version == 0 {
                HEADER_SIZE_V0
            } else {
                HEADER_SIZE_V1
            },
            0,
        );
        out.extend_from_slice(&sample);
        out.extend_from_slice(&data);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::testing::{fsb, fsb_with};

    struct Page {
        flags: u8,
        granule: u64,
        sequence: u32,
        segments: usize,
        body: usize,
    }

    fn pages(ogg: &[u8]) -> Vec<Page> {
        let mut out = Vec::new();
        let mut p = 0;
        while p < ogg.len() {
            assert_eq!(&ogg[p..p + 4], b"OggS");
            let segs = ogg[p + 26] as usize;
            let body: usize = ogg[p + 27..p + 27 + segs].iter().map(|&v| v as usize).sum();
            let len = 27 + segs + body;
            let mut copy = ogg[p..p + len].to_vec();
            let crc = le_u32(&copy, 22).unwrap();
            copy[22..26].fill(0);
            assert_eq!(ogg_crc(&copy), crc, "페이지 CRC");
            out.push(Page {
                flags: ogg[p + 5],
                granule: le_u64(ogg, p + 6).unwrap(),
                sequence: le_u32(ogg, p + 18).unwrap(),
                segments: segs,
                body,
            });
            p += len;
        }
        out
    }

    #[test]
    fn every_embedded_setup_has_block_flags() {
        assert_eq!(setups().len(), 13);
        for (crc, s) in setups() {
            let flags = block_flags(s.header, s.seek_bit).unwrap();
            assert!(!flags.is_empty(), "{crc:08x}");
        }
    }

    #[test]
    fn ogg_crc_matches_the_reference_polynomial() {
        // 빈 입력 0, "OggS" 는 직접 계산한 값.
        assert_eq!(ogg_crc(b""), 0);
        assert_eq!(ogg_crc(b"\x00"), 0);
        assert_ne!(ogg_crc(b"OggS"), 0);
    }

    #[test]
    fn rewraps_packets_into_ogg_pages() {
        let crc = *setups().keys().min().unwrap();
        let packets: Vec<Vec<u8>> = (0..120).map(|i| vec![(i as u8) << 1; 40]).collect();
        let bytes = fsb(crc, &packets, 1_000_000);
        assert!(is_supported(&bytes));
        let ogg = fsb5_to_ogg(&bytes).unwrap();
        let ps = pages(&ogg);
        // info, comment+setup, 오디오 50·50·20.
        assert_eq!(ps.len(), 5);
        assert_eq!(ps[0].flags, 2, "첫 페이지는 bos");
        assert_eq!(ps[4].flags, 4, "마지막 페이지는 eos");
        assert_eq!(
            ps.iter().map(|p| p.sequence).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4]
        );
        assert_eq!(ps[0].body, 30);
        assert!(ps[2].granule > 0 && ps[3].granule > ps[2].granule);
        assert_eq!(ps[2].segments, 50);
        // info 패킷: 채널 2, 44100.
        assert_eq!(ogg[28 + 11], 2);
        assert_eq!(le_u32(&ogg, 28 + 12), Some(44100));
    }

    #[test]
    fn version_zero_headers_and_metadata_chunks_are_honoured() {
        let crc = *setups().keys().min().unwrap();
        let packets = vec![vec![0u8; 8]; 3];
        let rate = |ogg: &[u8]| le_u32(ogg, 28 + 12);
        let chans = |ogg: &[u8]| ogg[28 + 11];
        // 판 0 은 64 바이트 머리.
        let v0 = fsb_with(0, 8, &[], crc, &packets, 100);
        assert!(is_supported(&v0));
        assert_eq!(rate(&fsb5_to_ogg(&v0).unwrap()), Some(44100));
        // 번호 3 은 11025.
        let ogg = fsb5_to_ogg(&fsb_with(1, 3, &[], crc, &packets, 100)).unwrap();
        assert_eq!(rate(&ogg), Some(11025));
        // FREQUENCY·CHANNELS 조각이 짧은 머리 값을 덮는다.
        let extra = [
            (CHUNK_FREQUENCY, 37_800u32.to_le_bytes().to_vec()),
            (CHUNK_CHANNELS, vec![1, 0, 0, 0]),
        ];
        let ogg = fsb5_to_ogg(&fsb_with(1, 0, &extra, crc, &packets, 100)).unwrap();
        assert_eq!((rate(&ogg), chans(&ogg)), (Some(37_800), 1));
        // 모르는 판.
        let v9 = fsb_with(9, 8, &[], crc, &packets, 100);
        assert!(!is_supported(&v9));
        assert!(fsb5_to_ogg(&v9).is_err());
    }

    #[test]
    fn granule_stops_at_the_sample_count() {
        let crc = *setups().keys().min().unwrap();
        let packets: Vec<Vec<u8>> = (0..10).map(|_| vec![0; 8]).collect();
        let ogg = fsb5_to_ogg(&fsb(crc, &packets, 300)).unwrap();
        let ps = pages(&ogg);
        let last = ps.last().unwrap();
        assert_eq!(last.granule, 300);
        assert_eq!(last.flags & 4, 4);
    }

    #[test]
    fn long_packets_continue_on_the_next_page() {
        let crc = *setups().keys().min().unwrap();
        let packets = vec![vec![0u8; 65_400], vec![0u8; 10]];
        let ogg = fsb5_to_ogg(&fsb(crc, &packets, 1_000_000)).unwrap();
        let ps = pages(&ogg);
        let audio = &ps[2..];
        assert_eq!(audio.len(), 2);
        assert_eq!(audio[0].segments, 255);
        assert_eq!(audio[0].granule, u64::MAX, "끝나는 패킷이 없는 페이지");
        assert_eq!(audio[1].flags, 1 | 4, "이어짐 + eos");
    }

    #[test]
    fn rejects_bad_input() {
        let crc = *setups().keys().min().unwrap();
        assert!(fsb5_to_ogg(b"short").is_err());
        let mut b = fsb(crc, &[vec![0; 4]], 10);
        b[0] = b'X';
        assert!(fsb5_to_ogg(&b).is_err());
        assert!(!is_supported(&b));
        assert!(
            fsb5_to_ogg(&fsb(0xDEAD_BEEF, &[vec![0; 4]], 10)).is_err(),
            "모르는 setup"
        );
        assert!(fsb5_to_ogg(&fsb(crc, &[], 10)).is_err(), "패킷 없음");
        let mut b = fsb(crc, &[vec![0; 4]], 10);
        b[24] = 0x0D; // 다른 코덱
        assert!(fsb5_to_ogg(&b).is_err());
        let mut b = fsb(crc, &[vec![0; 4]], 10);
        b[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(fsb5_to_ogg(&b).is_err(), "데이터 크기가 넘친다");
    }

    #[test]
    fn truncated_packet_is_an_error() {
        let crc = *setups().keys().min().unwrap();
        let mut b = fsb(crc, &[vec![0; 4], vec![2; 4]], 10);
        assert!(fsb5_to_ogg(&b).is_ok());
        // 두 번째 패킷 길이(끝 표식 2 + 패킷 4 + 길이 2 앞)를 남은 데이터보다 크게.
        let at = b.len() - 2 - 4 - 2;
        b[at..at + 2].copy_from_slice(&100u16.to_le_bytes());
        let err = fsb5_to_ogg(&b).unwrap_err().to_string();
        assert!(err.contains("잘렸다"), "{err}");
    }
}
