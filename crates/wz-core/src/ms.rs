//! MapleStory `.ms` / `.mn` containers.
//!
//! An MS file is a bundle of `.img` payloads encrypted with keys derived from
//! the file name and a per-file salt. Version 2 uses SNOW 2.0; version 4 uses
//! ChaCha20. Version 2's header layout is:
//!
//! 1. `sum(fileName) % 312 + 30` random bytes,
//! 2. a 4-byte obfuscated salt length, then the salt bytes,
//! 3. a 9-byte SNOW-encrypted `{hash, version, entryCount}` header,
//! 4. a variable run of padding,
//! 5. the SNOW-encrypted entry table,
//! 6. the image payloads, each aligned to 1024 bytes.
//!
//! Version 4 inserts a masked version byte before the salt length, encodes the
//! salt differently, and uses ChaCha20 for its header, entry table, and image
//! prefix. Its entry records also contain two extra fields.
//!
//! Layout references: `Ms_File` / `Ms_Entry` / `Ms_Image` and
//! `Ms_FileV2` / `Ms_ImageV2` in WzComparerR2 (MIT).

use crate::error::{Error, Result};
use crate::reader::Slice;
use crate::snow2::Snow2;
use std::path::Path;

const MS_VERSION_SNOW2: u8 = 2;
const MS_VERSION_CHACHA20: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MsFormat {
    Snow2,
    ChaCha20,
}

impl TryFrom<u8> for MsFormat {
    type Error = Error;

    fn try_from(version: u8) -> Result<Self> {
        match version {
            MS_VERSION_SNOW2 => Ok(Self::Snow2),
            MS_VERSION_CHACHA20 => Ok(Self::ChaCha20),
            other => Err(Error::unsupported(format!(
                "MS version {other} is not supported"
            ))),
        }
    }
}

impl MsFormat {
    fn read_entries(self, f: &mut Slice, header: &MsHeader) -> Result<(Vec<MsEntry>, u64)> {
        match self {
            Self::Snow2 => read_entries_v2(f, header),
            Self::ChaCha20 => read_entries_v4(f, header),
        }
    }

    fn decrypt_image(self, header: &MsHeader, entry: &MsEntry, f: &mut Slice) -> Result<Vec<u8>> {
        let size = entry.size as usize;
        if size == 0 {
            return Ok(Vec::new());
        }

        match self {
            Self::ChaCha20 => {
                let mut buf = f.read_vec_at(entry.start_pos, size)?;
                let (key, nonce, counter) = image_key_v4(header, entry);
                let encrypted_len = size.min(1024);
                chacha20_xor(&key, &nonce, counter, &mut buf[..encrypted_len]);
                Ok(buf)
            }
            Self::Snow2 => {
                let aligned = (entry.size_aligned as usize).max(size);
                let mut buf = f.read_vec_at(entry.start_pos, aligned)?;
                if !buf.len().is_multiple_of(4) {
                    buf.resize(buf.len() + (4 - buf.len() % 4), 0);
                }

                let key = image_key(header, entry);
                let mut cipher = Snow2::new(&key, None);
                // The first 1024 bytes are run through the cipher twice.
                let head = size.min(1024);
                let head_aligned = head.div_ceil(4) * 4;
                cipher.decrypt(&mut buf[..head_aligned]);
                let mut second = Snow2::new(&key, None);
                second.decrypt(&mut buf[..head_aligned]);
                if buf.len() > head_aligned {
                    // The outer stream continues after the twice-decrypted prefix.
                    cipher.decrypt(&mut buf[head_aligned..]);
                }
                buf.truncate(size);
                Ok(buf)
            }
        }
    }
}

const CHACHA20_KEY_OBSCURE: [u8; 32] = [
    0x7B, 0x2F, 0x35, 0x48, 0x43, 0x95, 0x02, 0xB9, 0xAE, 0x91, 0xA6, 0xE1, 0xD8, 0xD6, 0x24, 0xB4,
    0x33, 0x10, 0x1D, 0x3D, 0xC1, 0xBB, 0xC6, 0xF4, 0xA5, 0xFE, 0xB3, 0x69, 0x6B, 0x56, 0xE4, 0x75,
];

/// Parsed MS header.
#[derive(Debug, Clone)]
pub struct MsHeader {
    /// Salt string mixed into every key derivation.
    pub key_salt: String,
    /// Lowercased file name with the salt appended.
    pub file_name_with_salt: String,
    pub hash: i32,
    pub version: u8,
    pub entry_count: i32,
    /// Offset of the encrypted 9-byte header.
    pub header_start: u64,
    /// Offset of the encrypted entry table.
    pub entry_start: u64,
    /// Offset of the first image payload; computed once entries are read.
    pub data_start: u64,
}

/// One `.img` inside an MS container.
#[derive(Debug, Clone)]
pub struct MsEntry {
    /// `/`-separated path inside the bundle, e.g. `Item/100.img`.
    pub name: String,
    pub checksum: i32,
    pub flags: i32,
    /// Absolute offset of the payload.
    pub start_pos: u64,
    /// Payload length in bytes.
    pub size: u32,
    /// Payload length rounded up; this is what the cipher covers.
    pub size_aligned: u32,
    pub unk1: i32,
    pub unk2: i32,
    /// Additional version 4 fields retained for image decryptors.
    pub unk3: i32,
    pub unk4: i32,
    /// Per-image 16 byte key seed.
    pub key: [u8; 16],
    /// Checksum recomputed from the fields, used to validate the image.
    pub calculated_checksum: i32,
}

/// Header + entry table of an MS container.
#[derive(Debug, Clone)]
pub struct MsFile {
    pub header: MsHeader,
    pub entries: Vec<MsEntry>,
}

impl MsFile {
    /// Read the header and entry table of `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<MsFile> {
        let path = path.as_ref();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| Error::invalid("MS file has a non-UTF-8 name"))?
            .to_lowercase();
        let mut f = Slice::open(path)?;
        MsFile::open_bytes(&mut f, &file_name)
    }

    /// Read the header and entry table from an already-open container.
    ///
    /// `file_name` must be the *lowercased* base name: every key in the format
    /// is derived from it.
    pub fn open_bytes(f: &mut Slice, file_name: &str) -> Result<MsFile> {
        let mut header = read_header(f, file_name)?;
        let (entries, data_start) = read_entries(f, &header)?;
        header.data_start = data_start;
        Ok(MsFile { header, entries })
    }

    /// Decrypt one entry's payload.
    pub fn read_image(&self, f: &mut Slice, entry: &MsEntry) -> Result<Vec<u8>> {
        decrypt_image(&self.header, entry, f)
    }
}

/// Derive the 16-byte SNOW key used for the encrypted header block.
fn header_key(file_name: &str, salt: &str) -> [u8; 16] {
    let combined = format!("{file_name}{salt}");
    let chars: Vec<char> = combined.chars().collect();
    let mut key = [0u8; 16];
    for (i, b) in key.iter_mut().enumerate() {
        let c = chars[i % chars.len()] as u16;
        *b = (c.wrapping_add(i as u16) & 0xFF) as u8;
    }
    key
}

/// Derive the 16-byte SNOW key used for the entry table.
fn entry_key(file_name_with_salt: &str) -> [u8; 16] {
    let chars: Vec<u32> = file_name_with_salt.encode_utf16().map(u32::from).collect();
    let len = chars.len();
    let mut key = [0u8; 16];
    for (i, b) in key.iter_mut().enumerate() {
        // `i + (i % 3 + 2) * c`, truncated to a byte.
        let c = chars[len - 1 - (i % len)];
        *b = (i as u32 + ((i % 3 + 2) as u32) * c) as u8;
    }
    key
}

fn read_header(f: &mut Slice, file_name: &str) -> Result<MsHeader> {
    let rand_byte_count: usize = file_name.chars().map(|c| c as usize).sum::<usize>() % 312 + 30;
    let raw_rand_bytes = f.read_vec_at(0, rand_byte_count)?;
    let encoded_version = f.read_vec_at(rand_byte_count as u64, 1)?[0];
    let shifted_rand0 = ((raw_rand_bytes[0] as i8) >> 1) as u8;

    // Version 4 adds a masked version byte before the salt length. Version 2
    // starts with the salt length directly, so its first byte is not a marker.
    if encoded_version ^ shifted_rand0 == MS_VERSION_CHACHA20 {
        let v4_result = read_header_v4(f, file_name, rand_byte_count);
        if v4_result.is_ok() {
            return v4_result;
        }
        let v2_result = read_header_v2(f, file_name, rand_byte_count);
        return if v2_result.is_ok() {
            v2_result
        } else {
            v4_result
        };
    }

    read_header_v2(f, file_name, rand_byte_count)
}

fn read_header_v2(f: &mut Slice, file_name: &str, rand_byte_count: usize) -> Result<MsHeader> {
    f.seek(0);
    let rand_bytes = f.read_vec(rand_byte_count)?;

    // The salt length is obfuscated with the first random byte.
    let hashed_salt_len = f.read_u32()? as i32;
    let salt_len = (hashed_salt_len as u8) ^ rand_bytes[0];
    if (salt_len as usize) > rand_bytes.len() {
        return Err(Error::invalid(
            "salt length exceeds random byte prefix in MS header",
        ));
    }
    let salt_bytes = f.read_vec(salt_len as usize * 2)?;
    let salt_chars: Vec<char> = (0..salt_len)
        .map(|i| {
            let b = rand_bytes[i as usize] ^ salt_bytes[i as usize * 2];
            char::from(b)
        })
        .collect();
    let salt: String = salt_chars.into_iter().collect();

    // Decrypt the 9 byte header block and validate it.
    let header_start = f.pos();
    let key = header_key(file_name, &salt);
    let mut block = f.read_vec(9)?;
    Snow2::new(&key, None).decrypt(&mut block);

    let hash = i32::from_le_bytes([block[0], block[1], block[2], block[3]]);
    let version = block[4];
    let entry_count = i32::from_le_bytes([block[5], block[6], block[7], block[8]]);

    if version != MS_VERSION_SNOW2 {
        return Err(Error::invalid(format!(
            "unsupported MS version {version}; supported versions are 2 and 4"
        )));
    }

    let mut actual = hashed_salt_len
        .wrapping_add(version as i32)
        .wrapping_add(entry_count);
    for pair in salt_bytes.as_chunks::<2>().0 {
        actual = actual.wrapping_add(u16::from_le_bytes([pair[0], pair[1]]) as i32);
    }
    if hash != actual {
        return Err(Error::invalid(format!(
            "MS header hash check failed (expected {hash}, computed {actual})"
        )));
    }

    let pad: usize = file_name.chars().map(|c| (c as usize) * 3).sum::<usize>() % 212 + 33;
    let entry_start = header_start + 9 + pad as u64;

    let file_name_with_salt = format!("{file_name}{salt}");
    Ok(MsHeader {
        key_salt: salt,
        file_name_with_salt,
        hash,
        version,
        entry_count,
        header_start,
        entry_start,
        data_start: 0,
    })
}

fn read_header_v4(f: &mut Slice, file_name: &str, rand_byte_count: usize) -> Result<MsHeader> {
    f.seek(0);
    let mut rand_bytes = f.read_vec(rand_byte_count)?;
    for byte in &mut rand_bytes {
        *byte = ((*byte as i8) >> 1) as u8;
    }

    let encrypted_version = f.read_u8()?;
    let version = encrypted_version ^ rand_bytes[0];
    if version != MS_VERSION_CHACHA20 {
        return Err(Error::invalid(format!(
            "unsupported MS version {version}; expected version 4"
        )));
    }

    let hashed_salt_len = f.read_i32()?;
    let salt_len = (hashed_salt_len as u8) ^ rand_bytes[0];
    if salt_len as usize > rand_bytes.len() {
        return Err(Error::invalid(
            "salt length exceeds random byte prefix in MS v4 header",
        ));
    }
    let salt_bytes = f.read_vec(salt_len as usize * 2)?;
    let mut salt = String::with_capacity(salt_len as usize);
    for i in 0..salt_len as usize {
        let a = (rand_bytes[i] ^ salt_bytes[i * 2]) as i32;
        let decoded = ((a | 0x4B) << 1) - a - 75;
        salt.push(char::from_u32(decoded as u32).unwrap_or('\u{FFFD}'));
    }

    let header_start = f.pos();
    let file_name_with_salt = format!("{file_name}{salt}");
    let header_key = chacha20_header_key(&file_name_with_salt);
    let mut block = f.read_vec(8)?;
    chacha20_xor(&header_key, &[0; 12], 0, &mut block);
    let hash = i32::from_le_bytes(
        block[0..4]
            .try_into()
            .map_err(|_| Error::invalid("invalid ms header hash slice"))?,
    );
    let entry_count = i32::from_le_bytes(
        block[4..8]
            .try_into()
            .map_err(|_| Error::invalid("invalid ms header entry count slice"))?,
    );

    let salt_sum = salt_bytes
        .as_chunks::<2>()
        .0
        .iter()
        .fold(0i32, |sum, pair| {
            sum.wrapping_add(u16::from_le_bytes([pair[0], pair[1]]) as i32)
        });
    let actual_hash = hashed_salt_len
        .wrapping_add(encrypted_version as i32)
        .wrapping_add(version as i32)
        .wrapping_add(entry_count)
        .wrapping_add(salt_sum);
    if hash != actual_hash {
        return Err(Error::invalid(format!(
            "MS v4 header hash check failed (expected {hash}, computed {actual_hash})"
        )));
    }
    if entry_count < 0 {
        return Err(Error::invalid(format!(
            "negative MS entry count {entry_count}"
        )));
    }

    let pad: usize = file_name.chars().map(|c| (c as usize) * 3).sum::<usize>() % 212 + 64;
    let entry_start = header_start + 8 + pad as u64;
    Ok(MsHeader {
        key_salt: salt,
        file_name_with_salt,
        hash,
        version,
        entry_count,
        header_start,
        entry_start,
        data_start: 0,
    })
}

fn read_entries(f: &mut Slice, header: &MsHeader) -> Result<(Vec<MsEntry>, u64)> {
    MsFormat::try_from(header.version)?.read_entries(f, header)
}

fn read_entries_v2(f: &mut Slice, header: &MsHeader) -> Result<(Vec<MsEntry>, u64)> {
    if header.entry_count <= 0 {
        return Ok((Vec::new(), 0));
    }
    let key = entry_key(&header.file_name_with_salt);
    let mut cipher = Snow2::new(&key, None);

    f.seek(header.entry_start);
    if header.entry_count as u64 > f.remaining() / 48 {
        return Err(Error::invalid(format!(
            "MS v2 entry count {} cannot fit in the remaining {} bytes",
            header.entry_count,
            f.remaining()
        )));
    }
    let mut out = Vec::with_capacity((header.entry_count as usize).min(4096));
    for _ in 0..header.entry_count {
        // Each record is 4 + name_len*2 + 4*7 + 16 bytes; read it as raw bytes
        // and decrypt the whole run at once so the cipher state stays in step.
        let name_len = f.read_u32()? as i32;
        if name_len < 0 {
            return Err(Error::invalid("negative MS entry name length"));
        }
        let mut name_bytes = f.read_vec(name_len as usize * 2)?;
        cipher.decrypt(&mut name_bytes);
        let name = String::from_utf16_lossy(
            &name_bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<_>>(),
        );

        let mut rest = f.read_vec(4 + 4 + 4 + 4 + 4 + 4 + 4 + 16)?;
        cipher.decrypt(&mut rest);
        let g = |o: usize| i32::from_le_bytes([rest[o], rest[o + 1], rest[o + 2], rest[o + 3]]);
        let checksum = g(0);
        let flags = g(4);
        let start_pos = g(8);
        let size = g(12);
        let size_aligned = g(16);
        let unk1 = g(20);
        let unk2 = g(24);
        let mut ekey = [0u8; 16];
        ekey.copy_from_slice(&rest[28..44]);

        let calculated_checksum = flags
            .wrapping_add(start_pos)
            .wrapping_add(size)
            .wrapping_add(size_aligned)
            .wrapping_add(unk1)
            .wrapping_add(ekey.iter().map(|&b| b as i32).sum::<i32>());

        out.push(MsEntry {
            name,
            checksum,
            flags,
            start_pos: start_pos as u32 as u64,
            size: size.max(0) as u32,
            size_aligned: size_aligned.max(0) as u32,
            unk1,
            unk2,
            unk3: 0,
            unk4: 0,
            key: ekey,
            calculated_checksum,
        });
    }

    // Payload data starts at the next 1024 byte boundary after the table.
    let mut data_start = f.pos();
    if data_start & 0x3FF != 0 {
        data_start = data_start - (data_start & 0x3FF) + 0x400;
    }
    for e in out.iter_mut() {
        e.start_pos = data_start + e.start_pos * 1024;
    }
    Ok((out, data_start))
}

fn read_entries_v4(f: &mut Slice, header: &MsHeader) -> Result<(Vec<MsEntry>, u64)> {
    if header.entry_count == 0 {
        return Ok((Vec::new(), 0));
    }

    f.seek(header.entry_start);
    if header.entry_count as u64 > f.remaining() / 56 {
        return Err(Error::invalid(format!(
            "MS v4 entry count {} cannot fit in the remaining {} bytes",
            header.entry_count,
            f.remaining()
        )));
    }
    let key = chacha20_entry_key(&header.file_name_with_salt);
    let mut reader = MsV4Reader::new(f, key);
    let mut out = Vec::with_capacity((header.entry_count as usize).min(4096));
    for _ in 0..header.entry_count {
        let name_len = reader.read_i32()?;
        if name_len < 0 {
            return Err(Error::invalid("negative MS v4 entry name length"));
        }
        let name_bytes = reader.read_vec(
            (name_len as usize)
                .checked_mul(2)
                .ok_or_else(|| Error::invalid("MS v4 entry name length overflow"))?,
        )?;
        let name = String::from_utf16_lossy(
            &name_bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
                .collect::<Vec<_>>(),
        );
        if name.is_empty() {
            return Err(Error::invalid("empty MS v4 entry name"));
        }
        let checksum = reader.read_i32()?;
        let flags = reader.read_i32()?;
        let start_pos = reader.read_i32()?;
        let size = reader.read_i32()?;
        let size_aligned = reader.read_i32()?;
        let unk1 = reader.read_i32()?;
        let unk2 = reader.read_i32()?;
        let mut ekey = [0u8; 16];
        ekey.copy_from_slice(&reader.read_vec(16)?);
        // The final two v4 fields are currently unknown but are part of every
        // entry. Consume them to keep the cipher stream aligned.
        let _unk3 = reader.read_i32()?;
        let _unk4 = reader.read_i32()?;
        let calculated_checksum = flags
            .wrapping_add(start_pos)
            .wrapping_add(size)
            .wrapping_add(size_aligned)
            .wrapping_add(unk1)
            .wrapping_add(ekey.iter().map(|&byte| byte as i32).sum::<i32>());
        out.push(MsEntry {
            name,
            checksum,
            flags,
            start_pos: start_pos as u32 as u64,
            size: size.max(0) as u32,
            size_aligned: size_aligned.max(0) as u32,
            unk1,
            unk2,
            unk3: _unk3,
            unk4: _unk4,
            key: ekey,
            calculated_checksum,
        });
    }

    let table_end = reader.pos();
    let data_start = v4_data_start(header.entry_start, table_end);
    for entry in &mut out {
        entry.start_pos = data_start + entry.start_pos * 1024;
    }
    Ok((out, data_start))
}

/// Match the v4 table reader's physical stream position after 64-byte reads,
/// then align the following data region to the next 1024-byte boundary.
fn v4_data_start(entry_start: u64, table_end: u64) -> u64 {
    let table_bytes = table_end - entry_start;
    let read_ahead_end = entry_start + table_bytes.div_ceil(64) * 64;
    read_ahead_end.div_ceil(1024) * 1024
}

/// Derive the per-image SNOW key.
fn image_key(header: &MsHeader, entry: &MsEntry) -> Vec<u8> {
    // FNV-1a over the salt's UTF-16 code units, then digit bytes of the result.
    let mut key_hash: u32 = 0x811C_9DC5;
    for c in header.key_salt.encode_utf16() {
        key_hash = (key_hash ^ c as u32).wrapping_mul(0x0100_0193);
    }
    let digits: Vec<u8> = key_hash
        .to_string()
        .bytes()
        .map(|b| b.wrapping_sub(b'0'))
        .collect();

    let name: Vec<u16> = entry.name.encode_utf16().collect();
    let mut img_key = [0u8; 16];
    for (i, b) in img_key.iter_mut().enumerate() {
        let c = name[i % name.len()] as u32;
        let a = (digits[i % digits.len()] % 2) as u32;
        let bidx = (digits[(i + 2) % digits.len()] as usize + i) % entry.key.len();
        let cpart = (digits[(i + 1) % digits.len()] as u32 + i as u32) % 5;
        *b = ((i as u32 + c * (a + entry.key[bidx] as u32 + cpart)) & 0xFF) as u8;
    }
    img_key.to_vec()
}

fn image_key_v4(header: &MsHeader, entry: &MsEntry) -> ([u8; 32], [u8; 12], u32) {
    let mut key_hash: u32 = 0x811C_9DC5;
    for unit in header.key_salt.encode_utf16() {
        key_hash = (key_hash ^ unit as u32).wrapping_mul(0x0100_0193);
    }
    let digits: Vec<u8> = key_hash
        .to_string()
        .bytes()
        .map(|byte| byte.wrapping_sub(b'0'))
        .collect();
    let name: Vec<u16> = entry.name.encode_utf16().collect();
    let mut key = [0u8; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        let name_unit = name[i % name.len()] as u32;
        let digit0 = digits[i % digits.len()] as u32;
        let digit1 = digits[(i + 1) % digits.len()] as u32;
        let digit2 = digits[(i + 2) % digits.len()] as usize;
        let seed = entry.key[(digit2 + i) % entry.key.len()] as u32;
        let value = i as u32 + name_unit * (digit0 % 2 + seed + (digit1 + i as u32) % 5);
        *byte = (value & 0xFF) as u8 ^ CHACHA20_KEY_OBSCURE[i];
    }

    let key_hash2 = key_hash >> 1;
    let key_hash3 = key_hash2 ^ 0x6C;
    let mut nonce_data = [0u8; 12];
    nonce_data[0..4].copy_from_slice(&key_hash.to_le_bytes());
    nonce_data[4..8].copy_from_slice(&key_hash2.to_le_bytes());
    nonce_data[8..12].copy_from_slice(&key_hash3.to_le_bytes());
    let mut a = 0u32;
    let mut b = 0u32;
    let mut c = 90u32;
    let mut d = 0i32;
    for (i, byte) in nonce_data.iter_mut().enumerate() {
        let mask = d
            .wrapping_add(11 * (i as i32 / 11))
            .wrapping_add((c ^ (i as u32 >> 2)) as i32)
            .wrapping_add((a ^ b) as i32) as u8;
        *byte ^= mask;
        d -= 1;
        a += 8;
        b += 17;
        c += 43;
    }
    let mut nonce = [0u8; 12];
    nonce[4..12].copy_from_slice(&nonce_data[0..8]);
    let counter =
        u32::from_le_bytes([nonce_data[8], nonce_data[9], nonce_data[10], nonce_data[11]]);
    (key, nonce, counter)
}

fn chacha20_header_key(file_name_with_salt: &str) -> [u8; 32] {
    let chars: Vec<u16> = file_name_with_salt.encode_utf16().collect();
    let mut key = [0u8; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = (chars[i % chars.len()] as u32 + i as u32) as u8 ^ CHACHA20_KEY_OBSCURE[i];
    }
    key
}

fn chacha20_entry_key(file_name_with_salt: &str) -> [u8; 32] {
    let chars: Vec<u16> = file_name_with_salt.encode_utf16().collect();
    let len = chars.len();
    let mut key = [0u8; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        let char_index = len - 1 - i % len;
        let value = i as u32 + ((i % 3 + 2) as u32) * chars[char_index] as u32;
        *byte = value as u8 ^ CHACHA20_KEY_OBSCURE[i];
    }
    key
}

/// Apply the IETF ChaCha20 stream for the requested nonce and initial counter.
fn chacha20_xor(key: &[u8; 32], nonce: &[u8; 12], counter: u32, bytes: &mut [u8]) {
    for (block_index, chunk) in bytes.chunks_mut(64).enumerate() {
        let block = chacha20_block(key, nonce, counter.wrapping_add(block_index as u32));
        for (byte, mask) in chunk.iter_mut().zip(block) {
            *byte ^= mask;
        }
    }
}

fn chacha20_block(key: &[u8; 32], nonce: &[u8; 12], counter: u32) -> [u8; 64] {
    let mut state = [0u32; 16];
    state[0..4].copy_from_slice(&[
        u32::from_le_bytes(*b"expa"),
        u32::from_le_bytes(*b"nd 3"),
        u32::from_le_bytes(*b"2-by"),
        u32::from_le_bytes(*b"te k"),
    ]);
    for (i, chunk) in key.as_chunks::<4>().0.iter().enumerate() {
        state[4 + i] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    state[12] = counter;
    for (i, chunk) in nonce.as_chunks::<4>().0.iter().enumerate() {
        state[13 + i] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }

    let mut working = state;
    for _ in 0..10 {
        chacha20_quarter_round(&mut working, 0, 4, 8, 12);
        chacha20_quarter_round(&mut working, 1, 5, 9, 13);
        chacha20_quarter_round(&mut working, 2, 6, 10, 14);
        chacha20_quarter_round(&mut working, 3, 7, 11, 15);
        chacha20_quarter_round(&mut working, 0, 5, 10, 15);
        chacha20_quarter_round(&mut working, 1, 6, 11, 12);
        chacha20_quarter_round(&mut working, 2, 7, 8, 13);
        chacha20_quarter_round(&mut working, 3, 4, 9, 14);
    }

    let mut output = [0u8; 64];
    for (i, (word, initial)) in working.iter().zip(state).enumerate() {
        output[i * 4..i * 4 + 4].copy_from_slice(&word.wrapping_add(initial).to_le_bytes());
    }
    output
}

fn chacha20_quarter_round(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    state[a] = state[a].wrapping_add(state[b]);
    state[d] = (state[d] ^ state[a]).rotate_left(16);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_left(12);
    state[a] = state[a].wrapping_add(state[b]);
    state[d] = (state[d] ^ state[a]).rotate_left(8);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_left(7);
}

/// ChaCha20 stream used by the v4 entry-table reader.
///
/// The file reader resets the block counter when a field read ends exactly at
/// a 64-byte boundary. Reads that cross a boundary continue with the next
/// counter value, so the reset is tied to field-read boundaries, not every
/// cipher block.
struct MsV4Cipher {
    key: [u8; 32],
    counter: u32,
    stream_block: [u8; 64],
    block_offset: usize,
}

impl MsV4Cipher {
    fn new(key: [u8; 32]) -> Self {
        Self {
            key,
            counter: 0,
            stream_block: [0; 64],
            block_offset: 64,
        }
    }

    fn xor(&mut self, bytes: &mut [u8]) {
        let mut offset = 0;
        while offset < bytes.len() {
            if self.block_offset == self.stream_block.len() {
                self.stream_block = chacha20_block(&self.key, &[0; 12], self.counter);
                self.counter = self.counter.wrapping_add(1);
                self.block_offset = 0;
            }
            let take = (bytes.len() - offset).min(self.stream_block.len() - self.block_offset);
            for i in 0..take {
                bytes[offset + i] ^= self.stream_block[self.block_offset + i];
            }
            offset += take;
            self.block_offset += take;
        }
        if self.block_offset == self.stream_block.len() {
            self.counter = 0;
        }
    }
}

/// Reader for the v4 entry table.
struct MsV4Reader<'a> {
    file: &'a mut Slice,
    cipher: MsV4Cipher,
}

impl<'a> MsV4Reader<'a> {
    fn new(file: &'a mut Slice, key: [u8; 32]) -> Self {
        Self {
            file,
            cipher: MsV4Cipher::new(key),
        }
    }

    fn pos(&self) -> u64 {
        self.file.pos()
    }

    fn read_vec(&mut self, len: usize) -> Result<Vec<u8>> {
        if len as u64 > self.file.remaining() {
            return Err(Error::invalid(format!(
                "MS v4 field length {len} exceeds the {} bytes left in the entry table",
                self.file.remaining()
            )));
        }
        let mut out = self.file.read_vec(len)?;
        self.cipher.xor(&mut out);
        Ok(out)
    }

    fn read_i32(&mut self) -> Result<i32> {
        let bytes = self.read_vec(4)?;
        let arr: [u8; 4] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| Error::invalid("expected 4 bytes for i32"))?;
        Ok(i32::from_le_bytes(arr))
    }
}

/// Decrypt one entry's payload into memory.
pub fn decrypt_image(header: &MsHeader, entry: &MsEntry, f: &mut Slice) -> Result<Vec<u8>> {
    MsFormat::try_from(header.version)?.decrypt_image(header, entry, f)
}

/// Recompute an image checksum the way `Ms_Entry.CalculatedCheckSum` does.
pub fn image_checksum_ok(entry: &MsEntry) -> bool {
    entry.checksum == entry.calculated_checksum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_v4_fixture(file_name: &str, salt: &str, payload: &[u8]) -> Vec<u8> {
        let lower = file_name.to_lowercase();
        let raw_rand: Vec<u8> = (0..lower.chars().map(|c| c as usize).sum::<usize>() % 312 + 30)
            .map(|i| (i as u8).wrapping_mul(7).wrapping_add(31))
            .collect();
        let rand: Vec<u8> = raw_rand
            .iter()
            .map(|byte| ((*byte as i8) >> 1) as u8)
            .collect();
        let encoded_version = MS_VERSION_CHACHA20 ^ rand[0];
        let salt_units: Vec<u16> = salt.encode_utf16().collect();
        let hashed_salt_len = (salt_units.len() as u8 ^ rand[0]) as i32;
        let mut salt_bytes = Vec::with_capacity(salt_units.len() * 2);
        for (i, &unit) in salt_units.iter().enumerate() {
            let a = (0..=u8::MAX)
                .find(|a| {
                    let a = *a as i32;
                    (((a | 0x4B) << 1) - a - 75) as u16 == unit
                })
                .expect("fixture salt character must be encodable");
            salt_bytes.push(rand[i] ^ a);
            salt_bytes.push(0);
        }

        let entry_name = "Item/1.img";
        let key: [u8; 16] = std::array::from_fn(|i| i as u8 + 1);
        let flags = 3i32;
        let size = payload.len() as i32;
        let size_aligned = (payload.len().div_ceil(1024) * 1024) as i32;
        let unk1 = 7i32;
        let unk2 = 9i32;
        let checksum = flags
            .wrapping_add(size)
            .wrapping_add(size_aligned)
            .wrapping_add(unk1)
            .wrapping_add(key.iter().map(|&byte| byte as i32).sum::<i32>());
        let name_units: Vec<u16> = entry_name.encode_utf16().collect();
        let mut table_parts = vec![(name_units.len() as i32).to_le_bytes().to_vec()];
        let mut name_bytes = Vec::with_capacity(name_units.len() * 2);
        for unit in &name_units {
            name_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        table_parts.push(name_bytes);
        for value in [checksum, flags, 0, size, size_aligned, unk1, unk2] {
            table_parts.push(value.to_le_bytes().to_vec());
        }
        table_parts.push(key.to_vec());
        table_parts.push(0i32.to_le_bytes().to_vec());
        table_parts.push(0i32.to_le_bytes().to_vec());

        let mut out = raw_rand;
        out.push(encoded_version);
        out.extend_from_slice(&hashed_salt_len.to_le_bytes());
        out.extend_from_slice(&salt_bytes);
        let entry_count = 1i32;
        let hash = salt_bytes.as_chunks::<2>().0.iter().fold(
            hashed_salt_len
                .wrapping_add(encoded_version as i32)
                .wrapping_add(MS_VERSION_CHACHA20 as i32)
                .wrapping_add(entry_count),
            |sum, pair| sum.wrapping_add(u16::from_le_bytes([pair[0], pair[1]]) as i32),
        );
        let mut header_block = [0u8; 8];
        header_block[..4].copy_from_slice(&hash.to_le_bytes());
        header_block[4..].copy_from_slice(&entry_count.to_le_bytes());
        let header_key = chacha20_header_key(&format!("{lower}{salt}"));
        chacha20_xor(&header_key, &[0; 12], 0, &mut header_block);
        out.extend_from_slice(&header_block);

        let header_start = (lower.chars().map(|c| c as usize).sum::<usize>() % 312
            + 30
            + 1
            + 4
            + salt_bytes.len()) as u64;
        let entry_start = header_start
            + 8
            + (lower.chars().map(|c| c as usize * 3).sum::<usize>() % 212 + 64) as u64;
        out.resize(entry_start as usize, 0);
        let file_key = chacha20_entry_key(&format!("{lower}{salt}"));
        let mut cipher = MsV4Cipher::new(file_key);
        let mut table = Vec::new();
        for mut part in table_parts {
            cipher.xor(&mut part);
            table.extend_from_slice(&part);
        }
        out.extend_from_slice(&table);
        let data_start = v4_data_start(entry_start, entry_start + table.len() as u64) as usize;
        out.resize(data_start, 0);

        let fixture_header = MsHeader {
            key_salt: salt.to_string(),
            file_name_with_salt: format!("{lower}{salt}"),
            hash,
            version: MS_VERSION_CHACHA20,
            entry_count: 1,
            header_start,
            entry_start,
            data_start: data_start as u64,
        };
        let fixture_entry = MsEntry {
            name: entry_name.to_string(),
            checksum,
            flags,
            start_pos: data_start as u64,
            size: payload.len() as u32,
            size_aligned: size_aligned as u32,
            unk1,
            unk2,
            unk3: 0,
            unk4: 0,
            key,
            calculated_checksum: checksum,
        };
        let (image_key, nonce, counter) = image_key_v4(&fixture_header, &fixture_entry);
        let mut encrypted_payload = payload.to_vec();
        chacha20_xor(&image_key, &nonce, counter, &mut encrypted_payload);
        out.extend_from_slice(&encrypted_payload);
        out.resize(data_start + size_aligned as usize, 0);
        out
    }

    #[test]
    fn header_key_is_deterministic_and_salted() {
        let a = header_key("base.ms", "xy");
        let b = header_key("base.ms", "xy");
        let c = header_key("base.ms", "xz");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn entry_key_is_deterministic() {
        let a = entry_key("base.mssalt");
        let b = entry_key("base.mssalt");
        assert_eq!(a, b);
    }

    #[test]
    fn image_key_uses_the_per_entry_seed() {
        let header = MsHeader {
            key_salt: "salt".into(),
            file_name_with_salt: "base.mssalt".into(),
            hash: 0,
            version: 2,
            entry_count: 1,
            header_start: 0,
            entry_start: 0,
            data_start: 0,
        };
        let mk = |seed: u8| MsEntry {
            name: "Item/100.img".into(),
            checksum: 0,
            flags: 0,
            start_pos: 0,
            size: 16,
            size_aligned: 16,
            unk1: 0,
            unk2: 0,
            unk3: 0,
            unk4: 0,
            key: [seed; 16],
            calculated_checksum: 0,
        };
        assert_ne!(image_key(&header, &mk(1)), image_key(&header, &mk(2)));
    }

    #[test]
    fn rand_byte_count_depends_on_the_name() {
        let a: usize = "base.ms".chars().map(|c| c as usize).sum();
        let b: usize = "other.ms".chars().map(|c| c as usize).sum();
        assert_ne!(a % 312, b % 312);
    }

    #[test]
    fn chacha20_matches_the_rfc_8439_block_vector() {
        let key: [u8; 32] = std::array::from_fn(|i| i as u8);
        let nonce = [
            0x00, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x4A, 0x00, 0x00, 0x00, 0x00,
        ];
        let block = chacha20_block(&key, &nonce, 1);
        assert_eq!(
            &block[..32],
            &[
                0x10, 0xF1, 0xE7, 0xE4, 0xD1, 0x3B, 0x59, 0x15, 0x50, 0x0F, 0xDD, 0x1F, 0xA3, 0x20,
                0x71, 0xC4, 0xC7, 0xD1, 0xF4, 0xC7, 0x33, 0xC0, 0x68, 0x03, 0x04, 0x22, 0xAA, 0x9A,
                0xC3, 0xD4, 0x6C, 0x4E,
            ]
        );
    }

    #[test]
    fn opens_and_decrypts_a_v4_ms_bundle() {
        let mut payload = vec![
            0x73, 0xF8, b'P', b'r', b'o', b'p', b'e', b'r', b't', b'y', 0x00, 0x00, 0x00,
        ];
        crate::crypto::apply_ascii_mask(&mut payload[2..10]);
        let bytes = build_v4_fixture("bundle.ms", "salt", &payload);
        let mut structure = crate::structure::Structure::from_bytes(bytes.clone(), "bundle.ms")
            .expect("public structure loading should recognize v4 MS bundles");
        assert_eq!(structure.image_count, 1);
        assert_eq!(structure.images[0].name, "Item/1.img");
        assert!(structure.verify_checksum(0).unwrap());
        structure
            .extract_image(0)
            .expect("MS image payload should be decrypted before parsing");
        assert!(structure.images[0].extracted);

        let mut slice = Slice::from_bytes(bytes, "bundle.ms");
        let ms = MsFile::open_bytes(&mut slice, "bundle.ms").unwrap();

        assert_eq!(ms.header.version, MS_VERSION_CHACHA20);
        assert_eq!(ms.header.entry_count, 1);
        assert_eq!(ms.entries[0].name, "Item/1.img");
        assert!(image_checksum_ok(&ms.entries[0]));
        let decrypted = ms.read_image(&mut slice, &ms.entries[0]).unwrap();
        assert_eq!(decrypted, payload);
    }

    #[test]
    fn v4_data_start_accounts_for_table_reader_read_ahead() {
        // The logical table ends at 4126, but a table starting at 39 is read
        // through byte 4135 in 64-byte blocks. That crosses the 4096 boundary.
        assert_eq!(v4_data_start(39, 4126), 5120);
        assert_eq!(v4_data_start(47, 778_235), 779_264);
    }

    #[test]
    fn v2_image_decryption_continues_outer_stream_after_prefix() {
        let header = MsHeader {
            key_salt: "salt".into(),
            file_name_with_salt: "bundle.mssalt".into(),
            hash: 0,
            version: MS_VERSION_SNOW2,
            entry_count: 1,
            header_start: 0,
            entry_start: 0,
            data_start: 0,
        };
        let mut entry = MsEntry {
            name: "Item/1.img".into(),
            checksum: 0,
            flags: 0,
            start_pos: 0,
            size: 2056,
            size_aligned: 3072,
            unk1: 0,
            unk2: 0,
            unk3: 0,
            unk4: 0,
            key: [0x37; 16],
            calculated_checksum: 0,
        };
        let key = image_key(&header, &entry);
        let mut plaintext: Vec<u8> = (0..entry.size_aligned)
            .map(|i| (i.wrapping_mul(37) ^ (i >> 3)) as u8)
            .collect();
        let expected = plaintext[..entry.size as usize].to_vec();

        let mut inner = Snow2::new(&key, None);
        inner.encrypt(&mut plaintext[..1024]);
        let mut outer = Snow2::new(&key, None);
        outer.encrypt(&mut plaintext);

        let mut source = Slice::from_bytes(plaintext, "v2.ms");
        entry.start_pos = 0;
        let decrypted = decrypt_image(&header, &entry, &mut source).unwrap();
        assert_eq!(decrypted, expected);
    }
}
