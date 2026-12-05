//! WZ file headers.
//!
//! The classic `PKG1` header is `magic`, `data size`, `header size`, and a
//! copyright string. `KMST1132`+ dropped the 2 byte encryption-version field
//! from the data section, so its presence has to be sniffed rather than read.
//!
//! Newer Korean clients use `PKG2`, either a small header with two 32-bit
//! hashes or a randomised header whose length identifies the client version.
//!
//! Ported from `Wz_Header` / `Wz_File.GetHeader` in WzComparerR2.

use std::io::Write;

use crate::error::{Error, Result};
use crate::reader::Slice;

/// Header magic for the classic format.
pub const PKG1: &[u8; 4] = b"PKG1";
/// Header magic for the newer Korean format.
pub const PKG2: &[u8; 4] = b"PKG2";

/// Parsed WZ file header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Header {
    Pkg1(Pkg1Header),
    /// Small `PKG2` header: literal signature plus two 32-bit hashes.
    Pkg2(Pkg2Header),
    /// `PKG2` with a randomised header carrying 64-bit hashes.
    Pkg2Random(Pkg2RandomHeader),
}

/// Classic `PKG1` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkg1Header {
    pub copyright: String,
    /// Offset of the directory tree (and of the data section).
    pub header_size: i32,
    pub data_size: i64,
    pub file_size: i64,
    pub dir_start: u64,
    /// `true` when KMST1132+ removed the 2-byte encver field.
    pub encver_missing: bool,
    /// The encver field, when present.
    pub encver: u16,
}

/// Small `PKG2` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkg2Header {
    pub copyright: String,
    pub header_size: i32,
    pub data_size: i64,
    pub file_size: i64,
    pub dir_start: u64,
    pub hash1: u32,
    pub hash2: u32,
}

/// `PKG2` header with a randomised, position-scattered body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkg2RandomHeader {
    pub header_size: i32,
    pub data_size: i64,
    pub file_size: i64,
    pub dir_start: u64,
    pub hash1: u64,
    pub hash2: u64,
}

impl Header {
    /// Offset of the directory tree.
    pub fn dir_start(&self) -> u64 {
        match self {
            Header::Pkg1(h) => h.dir_start,
            Header::Pkg2(h) => h.dir_start,
            Header::Pkg2Random(h) => h.dir_start,
        }
    }

    /// Offset of the image data section.
    pub fn header_size(&self) -> u32 {
        match self {
            Header::Pkg1(h) => h.header_size as u32,
            Header::Pkg2(h) => h.header_size as u32,
            Header::Pkg2Random(h) => h.header_size as u32,
        }
    }

    /// Client version, when it can be determined.
    pub fn wz_version(&self) -> Option<u32> {
        match self {
            Header::Pkg1(h) if h.encver_missing => Some(777),
            Header::Pkg1(h) => Some(h.encver as u32),
            Header::Pkg2(_) => None,
            Header::Pkg2Random(h) => match h.header_size {
                383 => Some(1208),
                353 => Some(1206),
                163 => Some(1205),
                200 => Some(1204),
                150 => Some(1202),
                68 => Some(1201),
                _ => None,
            },
        }
    }

    /// `true` for the classic format.
    pub fn is_pkg1(&self) -> bool {
        matches!(self, Header::Pkg1(_))
    }

    /// The alternative reading of a PKG1 header, for a file where the 2-byte
    /// `encver` field was removed (KMST1132+), or `None` if already read that
    /// way.
    ///
    /// The sniff that decides this — "the first `u16` of the data section should
    /// exceed 0xFF" — cannot see every case. A directory beginning with an entry
    /// count of 34 followed by a directory node type of 0 reads as `0x0022`,
    /// which is a perfectly plausible version, so the field looks present when
    /// it is not. Real archives do exactly this, and the two readings are then
    /// indistinguishable from the header alone: one skips the directory's first
    /// two bytes, the other does not. Only a later consistency check separates
    /// them, so the caller tries both.
    pub fn without_encver(&self) -> Option<Header> {
        match self {
            Header::Pkg1(h) if !h.encver_missing => Some(Header::Pkg1(Pkg1Header {
                dir_start: h.header_size as u64,
                encver_missing: true,
                // The fixed version the client uses when the field is absent.
                encver: 777,
                ..h.clone()
            })),
            _ => None,
        }
    }

    /// Short label used by the CLI.
    pub fn label(&self) -> String {
        match self {
            Header::Pkg1(h) => match h.wz_version_check() {
                Some(v) => format!("PKG1 (v{v})"),
                None => "PKG1".to_string(),
            },
            Header::Pkg2(_) => "PKG2".to_string(),
            Header::Pkg2Random(h) => format!("PKG2/random ({} byte header)", h.header_size),
        }
    }

    /// Copyright string embedded in the header, or an empty string.
    ///
    /// Randomised `PKG2` headers have no readable copyright.
    pub fn copyright_text(&self) -> &str {
        match self {
            Header::Pkg1(h) => &h.copyright,
            Header::Pkg2(h) => &h.copyright,
            Header::Pkg2Random(_) => "",
        }
    }
}

impl Pkg1Header {
    fn wz_version_check(&self) -> Option<u32> {
        if self.encver_missing {
            Some(777)
        } else {
            Some(self.encver as u32)
        }
    }
}

/// Byte offsets of the 4 scattered hash1 bytes in each randomised header.
const KMST1201_HASH1: [usize; 4] = [0x43, 0x1A, 0x30, 0x10];
const KMST1201_HASH2: [usize; 4] = [0x2D, 0x07, 0x3F, 0x2E];
const KMST1201_DATA: [usize; 4] = [0x15, 0x19, 0x39, 0x41];

const KMST1202_HASH1: [usize; 8] = [0x48, 0x24, 0x0F, 0x31, 0x46, 0x47, 0x63, 0x67];
const KMST1202_HASH2: [usize; 8] = [0x8E, 0x8C, 0x93, 0x0E, 0x64, 0x7B, 0x2E, 0x4D];
const KMST1202_DATA: [usize; 4] = [0x12, 0x09, 0x02, 0x95];

const KMST1204_HASH1: [usize; 8] = [0x1E, 0x1A, 0x10, 0x01, 0x0F, 0x48, 0xC5, 0x99];
const KMST1204_HASH2: [usize; 8] = [0x64, 0x6C, 0x25, 0x16, 0x0A, 0x03, 0xA2, 0xAA];
const KMST1204_DATA: [usize; 4] = [0x14, 0xB0, 0xB6, 0xB7];

const KMST1205_HASH1: [usize; 8] = [0x84, 0x32, 0x43, 0x7F, 0x62, 0x01, 0x83, 0x27];
const KMST1205_HASH2: [usize; 8] = [0xA2, 0x1B, 0x05, 0x0D, 0x9A, 0x85, 0x79, 0x4D];
const KMST1205_DATA: [usize; 4] = [0x08, 0x8F, 0x3F, 0x63];

const KMST1206_HASH1: [usize; 8] = [0x4F, 0x4C, 0x15E, 0xE6, 0x155, 0x34, 0x51, 0x13F];
const KMST1206_HASH2: [usize; 8] = [0xFF, 0x111, 0x98, 0x23, 0x1C, 0x39, 0xB0, 0x13D];
const KMST1206_DATA: [usize; 4] = [0x27, 0x32, 0x1E, 0x12F];

const KMST1208_HASH1: [usize; 8] = [0xA1, 0xBF, 0x6C, 0x150, 0x82, 0x62, 0x135, 0x10];
const KMST1208_HASH2: [usize; 8] = [0x10D, 0xBE, 0xE3, 0x78, 0x85, 0x35, 0x158, 0x81];
const KMST1208_DATA: [usize; 4] = [0xC3, 0x104, 0x121, 0xFD];

fn gather_u32(buf: &[u8], offsets: &[usize]) -> u32 {
    (buf[offsets[0]] as u32)
        | ((buf[offsets[1]] as u32) << 8)
        | ((buf[offsets[2]] as u32) << 16)
        | ((buf[offsets[3]] as u32) << 24)
}

fn gather_u64(buf: &[u8], offsets: &[usize]) -> u64 {
    (buf[offsets[0]] as u64)
        | ((buf[offsets[1]] as u64) << 8)
        | ((buf[offsets[2]] as u64) << 16)
        | ((buf[offsets[3]] as u64) << 24)
        | ((buf[offsets[4]] as u64) << 32)
        | ((buf[offsets[5]] as u64) << 40)
        | ((buf[offsets[6]] as u64) << 48)
        | ((buf[offsets[7]] as u64) << 56)
}

/// Scramble mask for the KMST1206 header: `(byte)(0x5A - 0x65 * offset)`.
fn gather_mask_1206(offsets: &[usize]) -> u64 {
    let mut buf = [0u8; 8];
    for (i, &o) in offsets.iter().enumerate() {
        buf[i] = (0x5Au8).wrapping_sub(0x65u8.wrapping_mul(o as u8));
    }
    u64::from_le_bytes(buf)
}

/// Scramble mask for the KMST1208 header: `(byte)((0x61 * (offset >> 2)) ^ (0xF0 - 0x0B * offset))`.
fn gather_mask_1208(offsets: &[usize]) -> u64 {
    let mut buf = [0u8; 8];
    for (i, &o) in offsets.iter().enumerate() {
        let t1 = 0x61u8.wrapping_mul((o >> 2) as u8);
        let t2 = 0xF0u8.wrapping_sub(0x0Bu8.wrapping_mul(o as u8));
        buf[i] = t1 ^ t2;
    }
    u64::from_le_bytes(buf)
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum MaskMode {
    None,
    Kmst1206,
    Kmst1208,
}

fn try_random_header_64(
    file: &mut Slice,
    header_len: usize,
    hash1_offsets: &[usize],
    hash2_offsets: &[usize],
    data_offsets: &[usize],
    mask_mode: MaskMode,
) -> Result<Header> {
    let file_size = file.file_len();
    if file_size < header_len as u64 {
        return Err(Error::invalid("file shorter than randomised header"));
    }
    let expected = file_size - header_len as u64;
    if expected > u32::MAX as u64 {
        return Err(Error::invalid("data section larger than 4 GiB"));
    }
    let buf = file.read_vec_at(0, header_len)?;
    let mut data_size = gather_u32(&buf, data_offsets);
    match mask_mode {
        MaskMode::Kmst1206 => data_size ^= gather_mask_1206(data_offsets) as u32,
        MaskMode::Kmst1208 => data_size ^= gather_mask_1208(data_offsets) as u32,
        MaskMode::None => {}
    }
    if data_size as u64 != expected {
        return Err(Error::invalid("randomised header data size mismatch"));
    }
    let mut hash1 = gather_u64(&buf, hash1_offsets);
    let mut hash2 = gather_u64(&buf, hash2_offsets);
    match mask_mode {
        MaskMode::Kmst1206 => {
            hash1 ^= gather_mask_1206(hash1_offsets);
            hash2 ^= gather_mask_1206(hash2_offsets);
        }
        MaskMode::Kmst1208 => {
            hash1 ^= gather_mask_1208(hash1_offsets);
            hash2 ^= gather_mask_1208(hash2_offsets);
        }
        MaskMode::None => {}
    }
    Ok(Header::Pkg2Random(Pkg2RandomHeader {
        header_size: header_len as i32,
        data_size: expected as i64,
        file_size: file_size as i64,
        dir_start: header_len as u64,
        hash1,
        hash2,
    }))
}

fn try_random_header_32(file: &mut Slice) -> Result<Header> {
    const HEADER_LEN: usize = 68;
    let file_size = file.file_len();
    if file_size < HEADER_LEN as u64 {
        return Err(Error::invalid("file shorter than randomised header"));
    }
    let expected = file_size - HEADER_LEN as u64;
    if expected > u32::MAX as u64 {
        return Err(Error::invalid("data section larger than 4 GiB"));
    }
    let buf = file.read_vec_at(0, HEADER_LEN)?;
    let data_size = gather_u32(&buf, &KMST1201_DATA);
    if data_size as u64 != expected {
        return Err(Error::invalid("randomised header data size mismatch"));
    }
    Ok(Header::Pkg2Random(Pkg2RandomHeader {
        header_size: HEADER_LEN as i32,
        data_size: expected as i64,
        file_size: file_size as i64,
        dir_start: HEADER_LEN as u64,
        hash1: gather_u32(&buf, &KMST1201_HASH1) as u64,
        hash2: gather_u32(&buf, &KMST1201_HASH2) as u64,
    }))
}

fn probe_kmst1208(f: &mut Slice) -> Result<Header> {
    try_random_header_64(
        f,
        383,
        &KMST1208_HASH1,
        &KMST1208_HASH2,
        &KMST1208_DATA,
        MaskMode::Kmst1208,
    )
}

fn probe_kmst1206(f: &mut Slice) -> Result<Header> {
    try_random_header_64(
        f,
        353,
        &KMST1206_HASH1,
        &KMST1206_HASH2,
        &KMST1206_DATA,
        MaskMode::Kmst1206,
    )
}

fn probe_kmst1205(f: &mut Slice) -> Result<Header> {
    try_random_header_64(
        f,
        163,
        &KMST1205_HASH1,
        &KMST1205_HASH2,
        &KMST1205_DATA,
        MaskMode::None,
    )
}

fn probe_kmst1204(f: &mut Slice) -> Result<Header> {
    try_random_header_64(
        f,
        200,
        &KMST1204_HASH1,
        &KMST1204_HASH2,
        &KMST1204_DATA,
        MaskMode::None,
    )
}

fn probe_kmst1202(f: &mut Slice) -> Result<Header> {
    try_random_header_64(
        f,
        150,
        &KMST1202_HASH1,
        &KMST1202_HASH2,
        &KMST1202_DATA,
        MaskMode::None,
    )
}

fn probe_kmst1201(f: &mut Slice) -> Result<Header> {
    try_random_header_32(f)
}

/// Parse the header of an already-open file.
pub fn parse(file: &mut Slice) -> Result<Header> {
    let file_size = file.file_len();
    if file_size < 4 {
        return Err(Error::invalid("file is too small to contain a WZ header"));
    }
    file.seek(0);
    let magic = file.read_vec(4)?;
    if magic == PKG1 {
        return parse_pkg1(file);
    }
    if magic == PKG2 {
        return parse_pkg2(file);
    }

    // No literal signature: a randomised header whose length identifies the
    // client version. Probe the newest layout first.
    const PROBES: [fn(&mut Slice) -> Result<Header>; 6] = [
        probe_kmst1208,
        probe_kmst1206,
        probe_kmst1205,
        probe_kmst1204,
        probe_kmst1202,
        probe_kmst1201,
    ];
    for probe in PROBES {
        if let Ok(h) = probe(file) {
            return Ok(h);
        }
    }
    Err(Error::invalid(
        "unrecognised WZ header (no PKG1/PKG2 signature)",
    ))
}

fn parse_pkg1(file: &mut Slice) -> Result<Header> {
    let file_size = file.file_len();
    file.seek(4);
    let data_size = file.read_i64()?;
    let header_size = file.read_i32()?;
    if header_size <= 0 || header_size as u64 > file_size {
        return Err(Error::invalid(format!(
            "PKG1 header size {header_size} is out of range"
        )));
    }
    // `header_size` is validated against `file_size`, but not against the
    // cursor. `file.pos()` is 16 here, so a header_size of 1..=15 would make
    // this subtraction wrap to a ~2^64 length and the `read_vec` below would try
    // to allocate the address space. The subtraction is on u64, so it cannot
    // panic on its own — it just produces a length that is nonsense.
    let copyright_len = (header_size as u64)
        .checked_sub(file.pos())
        .ok_or_else(|| {
            Error::invalid(format!(
                "PKG1 header size {header_size} is smaller than the {}-byte prefix already read",
                file.pos()
            ))
        })?;
    let copyright_bytes = file.read_vec(copyright_len as usize)?;
    let copyright = String::from_utf8_lossy(&copyright_bytes)
        .trim_end_matches('\0')
        .to_string();

    // KMST1132 removed the 2 byte encver, so sniff for it: read two bytes at
    // the start of the data section and check the value looks like a version.
    let mut encver_missing = false;
    let mut encver: u16 = 0;
    if data_size >= 2 {
        file.seek(header_size as u64);
        encver = file.read_u16()?;
        if encver > 0xff {
            encver_missing = true;
        } else if encver == 0x80 {
            // Ambiguous: the first data field is a compressed int. If decoding
            // it yields a plausible property count whose low byte is zero, the
            // encver really is gone.
            if data_size >= 5 {
                file.seek(header_size as u64);
                let prop_count = file.read_compressed_i32()?;
                if prop_count > 0 && (prop_count & 0xff) == 0 && prop_count <= 0xffff {
                    encver_missing = true;
                }
            }
        }
    } else {
        encver_missing = true;
    }

    let dir_start = header_size as u64 + if encver_missing { 0 } else { 2 };
    Ok(Header::Pkg1(Pkg1Header {
        copyright,
        header_size,
        data_size,
        file_size: file_size as i64,
        dir_start,
        encver_missing,
        encver,
    }))
}

fn parse_pkg2(file: &mut Slice) -> Result<Header> {
    let file_size = file.file_len();
    file.seek(4);
    let data_size = file.read_i64()?;
    let header_size = file.read_i32()?;
    if header_size <= 0 || header_size as u64 > file_size {
        return Err(Error::invalid(format!(
            "PKG2 header size {header_size} is out of range"
        )));
    }
    // Same underflow as `parse_pkg1`: validated against `file_size` but not
    // against the cursor. PKG2's cursor is also 16.
    let copyright_len = (header_size as u64)
        .checked_sub(file.pos())
        .ok_or_else(|| {
            Error::invalid(format!(
                "PKG2 header size {header_size} is smaller than the {}-byte prefix already read",
                file.pos()
            ))
        })?;
    let copyright_bytes = file.read_vec(copyright_len as usize)?;
    let copyright = String::from_utf8_lossy(&copyright_bytes)
        .trim_end_matches('\0')
        .to_string();
    let hash1 = file.read_u32()?;
    let hash2 = file.read_u32()?;
    let dir_start = file.pos();
    Ok(Header::Pkg2(Pkg2Header {
        copyright,
        header_size,
        data_size,
        file_size: file_size as i64,
        dir_start,
        hash1,
        hash2,
    }))
}

/// Serialise a header for tests and round-trip tooling.
///
/// `header_size` counts everything up to (not including) the optional 2-byte
/// encver, which is how the reader interprets it.
pub fn write(header: &Header, out: &mut Vec<u8>) -> Result<()> {
    match header {
        Header::Pkg1(h) => {
            out.extend_from_slice(PKG1);
            out.extend_from_slice(&h.data_size.to_le_bytes());
            let copyright = h.copyright.as_bytes();
            let header_size = 4 + 8 + 4 + copyright.len();
            out.extend_from_slice(&(header_size as i32).to_le_bytes());
            out.write_all(copyright).map_err(Error::from)?;
            if !h.encver_missing {
                out.extend_from_slice(&h.encver.to_le_bytes());
            }
        }
        Header::Pkg2(h) => {
            out.extend_from_slice(PKG2);
            out.extend_from_slice(&h.data_size.to_le_bytes());
            let copyright = h.copyright.as_bytes();
            let header_size = 4 + 8 + 4 + copyright.len();
            out.extend_from_slice(&(header_size as i32).to_le_bytes());
            out.write_all(copyright).map_err(Error::from)?;
            out.extend_from_slice(&h.hash1.to_le_bytes());
            out.extend_from_slice(&h.hash2.to_le_bytes());
        }
        Header::Pkg2Random(h) => {
            let len = h.header_size as usize;
            let mut buf = vec![0u8; len];
            for (i, off) in KMST1205_HASH1.iter().enumerate() {
                if *off < len {
                    buf[*off] = ((h.hash1 >> (8 * i)) & 0xFF) as u8;
                }
            }
            for (i, off) in KMST1205_HASH2.iter().enumerate() {
                if *off < len {
                    buf[*off] = ((h.hash2 >> (8 * i)) & 0xFF) as u8;
                }
            }
            for (i, off) in KMST1205_DATA.iter().enumerate() {
                if *off < len {
                    buf[*off] = ((h.data_size as u32 >> (8 * i)) & 0xFF) as u8;
                }
            }
            out.write_all(&buf).map_err(Error::from)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_temp(bytes: &[u8], tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("wz-hdr-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(format!("{tag}.wz"));
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn pkg1_with_encver() {
        let mut out = Vec::new();
        write(
            &Header::Pkg1(Pkg1Header {
                copyright: "test".into(),
                header_size: 0,
                data_size: 100,
                file_size: 0,
                dir_start: 0,
                encver_missing: false,
                // Real encvers are single bytes; anything above 0xFF is
                // indistinguishable from data (see `parse_pkg1`).
                encver: 0x78,
            }),
            &mut out,
        )
        .unwrap();

        let p = write_temp(&out, "withencver");
        let mut f = Slice::open(&p).unwrap();
        match parse(&mut f).unwrap() {
            Header::Pkg1(h) => {
                assert_eq!(h.encver, 0x78);
                assert!(!h.encver_missing);
                assert_eq!(h.copyright, "test");
                // The encver sits at `header_size`; the tree starts after it.
                assert_eq!(h.header_size, 20);
                assert_eq!(h.dir_start, 22);
                assert_eq!(Header::Pkg1(h).wz_version(), Some(0x78));
            }
            _ => panic!("expected pkg1"),
        }
    }

    #[test]
    fn pkg1_encver_above_a_byte_is_treated_as_missing() {
        let mut out = Vec::new();
        write(
            &Header::Pkg1(Pkg1Header {
                copyright: String::new(),
                header_size: 0,
                data_size: 0,
                file_size: 0,
                dir_start: 0,
                encver_missing: false,
                encver: 0x123,
            }),
            &mut out,
        )
        .unwrap();
        let p = write_temp(&out, "bigencver");
        let mut f = Slice::open(&p).unwrap();
        match parse(&mut f).unwrap() {
            Header::Pkg1(h) => assert!(h.encver_missing),
            _ => panic!("expected pkg1"),
        }
    }

    #[test]
    fn pkg1_without_encver_sniffs() {
        let mut out = Vec::new();
        write(
            &Header::Pkg1(Pkg1Header {
                copyright: "ab".into(),
                header_size: 0,
                data_size: 2,
                file_size: 0,
                dir_start: 0,
                encver_missing: true,
                encver: 0,
            }),
            &mut out,
        )
        .unwrap();
        // Two data bytes whose u16 reading exceeds 0xFF, so no encver was there.
        out.extend_from_slice(&[0x80, 0x01]);

        let p = write_temp(&out, "noencver");
        let mut f = Slice::open(&p).unwrap();
        match parse(&mut f).unwrap() {
            Header::Pkg1(h) => {
                assert!(h.encver_missing);
                assert_eq!(h.dir_start, 18);
                assert_eq!(h.copyright, "ab");
                assert_eq!(Header::Pkg1(h).wz_version(), Some(777));
            }
            _ => panic!("expected pkg1"),
        }
    }

    #[test]
    fn pkg1_ambiguous_compressed_int_is_treated_as_data() {
        // header_size 16, so the first data byte is read as the encver: 0x80.
        // Decoding it as a compressed int gives 0x00000100, whose low byte is
        // zero, which is the documented "ambiguous" signal.
        let mut out = Vec::new();
        write(
            &Header::Pkg1(Pkg1Header {
                copyright: String::new(),
                header_size: 0,
                data_size: 5,
                file_size: 0,
                dir_start: 0,
                encver_missing: true,
                encver: 0,
            }),
            &mut out,
        )
        .unwrap();
        // Append the ambiguous data bytes after the 16 byte header.
        out.extend_from_slice(&[0x80, 0x00, 0x01, 0x00, 0x00]);

        let p = write_temp(&out, "ambiguous");
        let mut f = Slice::open(&p).unwrap();
        match parse(&mut f).unwrap() {
            Header::Pkg1(h) => assert!(h.encver_missing),
            _ => panic!("expected pkg1"),
        }
    }

    #[test]
    fn unrecognised_header_is_rejected() {
        let p = write_temp(b"not a wz file at all, really not", "junk");
        let mut f = Slice::open(&p).unwrap();
        assert!(parse(&mut f).is_err());
    }
}
