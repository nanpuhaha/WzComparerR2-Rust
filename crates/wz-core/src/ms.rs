//! MapleStory `.ms` / `.mn` containers.
//!
//! An MS file is a bundle of `.img` payloads, all SNOW 2.0 encrypted with keys
//! derived from the file name and a per-file salt. The header layout is:
//!
//! 1. `sum(fileName) % 312 + 30` random bytes,
//! 2. a 4-byte obfuscated salt length, then the salt bytes,
//! 3. a 9-byte SNOW-encrypted `{hash, version, entryCount}` header,
//! 4. a variable run of padding,
//! 5. the SNOW-encrypted entry table, aligned to 1024 bytes,
//! 6. the image payloads, each aligned to 1024 bytes.
//!
//! Ported from `Ms_File` / `Ms_Entry` / `Ms_Image` in WzComparerR2.

use crate::error::{Error, Result};
use crate::reader::Slice;
use crate::snow2::Snow2;
use std::path::Path;

/// Only MS container version 2 exists in the wild.
const SUPPORTED_VERSION: u8 = 2;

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
        let header = read_header(f, file_name)?;
        let entries = read_entries(f, &header)?;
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

    if version != SUPPORTED_VERSION {
        return Err(Error::invalid(format!(
            "MS version check failed (expected {SUPPORTED_VERSION}, got {version})"
        )));
    }

    let mut actual = hashed_salt_len
        .wrapping_add(version as i32)
        .wrapping_add(entry_count);
    for pair in salt_bytes.chunks_exact(2) {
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

fn read_entries(f: &mut Slice, header: &MsHeader) -> Result<Vec<MsEntry>> {
    if header.entry_count <= 0 {
        return Ok(Vec::new());
    }
    let key = entry_key(&header.file_name_with_salt);
    let mut cipher = Snow2::new(&key, None);

    f.seek(header.entry_start);
    let mut out = Vec::with_capacity(header.entry_count as usize);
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
                .chunks_exact(2)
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
    Ok(out)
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

/// Decrypt one entry's payload into memory.
pub fn decrypt_image(header: &MsHeader, entry: &MsEntry, f: &mut Slice) -> Result<Vec<u8>> {
    let size = entry.size as usize;
    if size == 0 {
        return Ok(Vec::new());
    }
    let aligned = (entry.size_aligned as usize).max(size);
    let mut buf = f.read_vec_at(entry.start_pos, aligned)?;
    buf.truncate(size);
    if buf.len() % 4 != 0 {
        buf.resize(buf.len() + (4 - buf.len() % 4), 0);
    }

    let key = image_key(header, entry);
    let mut cipher = Snow2::new(&key, None);
    // The first 1024 bytes are run through the cipher twice.
    let head = (size).min(1024);
    cipher.decrypt(&mut buf[..head]);
    let mut second = Snow2::new(&key, None);
    second.decrypt(&mut buf[..head]);
    if buf.len() > head {
        let mut rest = Snow2::new(&key, None);
        rest.decrypt(&mut buf[head..]);
    }
    buf.truncate(size);
    Ok(buf)
}

/// Recompute an image checksum the way `Ms_Entry.CalculatedCheckSum` does.
pub fn image_checksum_ok(entry: &MsEntry) -> bool {
    entry.checksum == entry.calculated_checksum
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
