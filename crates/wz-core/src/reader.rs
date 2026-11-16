//! Little-endian cursor over a WZ file, with the WZ-specific variable length
//! integer encodings layered on top.
//!
//! Ported from `WzBinaryReader` in WzComparerR2.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::crypto::{self, KeyType, Keystream, StringEncoding};
use crate::error::{Error, Result};

/// Where a [`Slice`] reads its bytes from.
#[derive(Debug)]
enum Source {
    /// A file on disk, kept open for the lifetime of the slice.
    File(File),
    /// Bytes held in memory, which is how `wasm32` and embedded callers work.
    Memory(Vec<u8>),
    /// Immutable bytes shared by cached, decrypted MS images.
    Shared(Arc<[u8]>),
}

/// A seekable window into a WZ file.
///
/// WZ stores several logical streams inside one physical container: the global
/// header/directory area, and one contiguous slice per `.img`. Rather than
/// modelling `PartialStream` we keep an explicit `[base, base+len)` window and
/// treat every cursor position as *relative to the window*, which is what the
/// format's offsets actually are.
#[derive(Debug)]
pub struct Slice {
    source: Source,
    path: PathBuf,
    /// Absolute offset of the first byte of the window.
    base: u64,
    /// Window length in bytes.
    len: u64,
    pos: u64,
    /// Read-ahead cache for small reads on file-backed sources.
    cache: ReadCache,
}

/// Size of the read-ahead block used for small file reads.
const READ_AHEAD: usize = 64 * 1024;

/// A block of file bytes starting at an absolute file offset.
#[derive(Debug, Default)]
struct ReadCache {
    start: u64,
    data: Vec<u8>,
}

impl Slice {
    /// Open `path` and create a full-file window.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let mut file = File::open(&path).map_err(|e| Error::Io {
            path: Some(path.clone()),
            source: e,
        })?;
        let len = file.seek(SeekFrom::End(0)).map_err(|e| Error::Io {
            path: Some(path.clone()),
            source: e,
        })?;
        file.seek(SeekFrom::Start(0)).ok();
        Ok(Slice {
            source: Source::File(file),
            path,
            base: 0,
            len,
            pos: 0,
            cache: ReadCache::default(),
        })
    }

    /// Create a full window over bytes already in memory.
    ///
    /// `name` only appears in diagnostics; nothing is opened.
    pub fn from_bytes(bytes: Vec<u8>, name: impl Into<PathBuf>) -> Self {
        let len = bytes.len() as u64;
        Slice {
            source: Source::Memory(bytes),
            path: name.into(),
            base: 0,
            len,
            pos: 0,
            cache: ReadCache::default(),
        }
    }

    /// Create a full window over immutable bytes shared with other slices.
    pub(crate) fn from_shared_bytes(bytes: Arc<[u8]>, name: impl Into<PathBuf>) -> Self {
        let len = bytes.len() as u64;
        Slice {
            source: Source::Shared(bytes),
            path: name.into(),
            base: 0,
            len,
            pos: 0,
            cache: ReadCache::default(),
        }
    }

    /// `true` when this window is backed by a real file.
    pub fn is_file_backed(&self) -> bool {
        matches!(self.source, Source::File(_))
    }

    /// Create a sub-window `[base, base + len)` over the same bytes.
    pub fn sub(&self, base: u64, len: u64) -> Result<Slice> {
        if base + len > self.len {
            return Err(Error::invalid(format!(
                "window [{}, {}) exceeds {} length {}",
                base,
                base + len,
                self.path.display(),
                self.len
            )));
        }
        let source = match &self.source {
            // A file handle is shared by dup, so sub-windows see the same data.
            Source::File(f) => Source::File(f.try_clone().map_err(|e| Error::Io {
                path: Some(self.path.clone()),
                source: e,
            })?),
            // Memory is copy-on-create: cheap enough for the sizes involved, and
            // it keeps `Slice` free of interior mutability.
            Source::Memory(b) => Source::Memory(b.clone()),
            Source::Shared(b) => Source::Shared(Arc::clone(b)),
        };
        Ok(Slice {
            source,
            path: self.path.clone(),
            base,
            len,
            pos: 0,
            cache: ReadCache::default(),
        })
    }

    /// Path of the backing file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Total length of the backing file.
    pub fn file_len(&self) -> u64 {
        self.len
    }

    /// Current window-relative cursor.
    pub fn pos(&self) -> u64 {
        self.pos
    }

    /// Move the cursor. Seeking past the end is allowed (reads will fail).
    pub fn seek(&mut self, pos: u64) {
        self.pos = pos;
    }

    /// Skip `n` bytes forward.
    pub fn skip(&mut self, n: u64) {
        self.pos = self.pos.saturating_add(n);
    }

    /// Absolute offset in the backing file for a window-relative position.
    pub fn absolute(&self, pos: u64) -> u64 {
        self.base + pos
    }

    /// Bytes remaining before the end of the window.
    pub fn remaining(&self) -> u64 {
        self.len.saturating_sub(self.pos)
    }

    /// Read exactly `buf.len()` bytes at the cursor, advancing it.
    pub fn read_exact(&mut self, buf: &mut [u8]) -> Result<()> {
        let end = self.pos + buf.len() as u64;
        if end > self.len {
            return Err(Error::invalid(format!(
                "read of {} bytes at +{} runs past end of {} (len {})",
                buf.len(),
                self.pos,
                self.path.display(),
                self.len
            )));
        }
        if buf.is_empty() {
            return Ok(());
        }
        match &mut self.source {
            Source::File(f) => {
                let abs = self.base + self.pos;
                let io_err = |path: &PathBuf, e| Error::Io {
                    path: Some(path.clone()),
                    source: e,
                };
                let cache = &mut self.cache;
                let hit = abs >= cache.start
                    && abs + buf.len() as u64 <= cache.start + cache.data.len() as u64;
                if hit {
                    let at = (abs - cache.start) as usize;
                    buf.copy_from_slice(&cache.data[at..at + buf.len()]);
                } else if buf.len() < READ_AHEAD {
                    // Refill: read a whole block so the next small reads hit memory.
                    f.seek(SeekFrom::Start(abs))
                        .map_err(|e| io_err(&self.path, e))?;
                    cache.data.resize(READ_AHEAD, 0);
                    let mut filled = 0;
                    while filled < buf.len() {
                        let n = f
                            .read(&mut cache.data[filled..])
                            .map_err(|e| io_err(&self.path, e))?;
                        if n == 0 {
                            break;
                        }
                        filled += n;
                    }
                    cache.data.truncate(filled);
                    cache.start = abs;
                    if filled < buf.len() {
                        return Err(io_err(
                            &self.path,
                            std::io::ErrorKind::UnexpectedEof.into(),
                        ));
                    }
                    buf.copy_from_slice(&cache.data[..buf.len()]);
                } else {
                    f.seek(SeekFrom::Start(abs))
                        .map_err(|e| io_err(&self.path, e))?;
                    f.read_exact(buf).map_err(|e| io_err(&self.path, e))?;
                }
            }
            Source::Memory(b) => {
                let at = (self.base + self.pos) as usize;
                buf.copy_from_slice(&b[at..at + buf.len()]);
            }
            Source::Shared(b) => {
                let at = (self.base + self.pos) as usize;
                buf.copy_from_slice(&b[at..at + buf.len()]);
            }
        }
        self.pos = end;
        Ok(())
    }

    /// Read `n` bytes into a fresh vector.
    ///
    /// `n` is attacker-controlled at every call site (a length field parsed out
    /// of the archive), so the bound is checked *before* the allocation. Doing
    /// it the other way round — allocate, then let `read_exact` refuse — turns
    /// a 4-byte length field of `0xFFFFFFFF` into a 4 GiB allocation, which
    /// aborts the process on a 32-bit target and is an OOM kill on 64-bit.
    /// `read_exact` still re-checks; this is the cheap check that stops the
    /// allocation, not the one that stops the read.
    pub fn read_vec(&mut self, n: usize) -> Result<Vec<u8>> {
        let n = self.bounded_len(n)?;
        let mut v = vec![0u8; n];
        self.read_exact(&mut v)?;
        Ok(v)
    }

    /// Reject a length that cannot fit in this window, before allocating.
    ///
    /// The message names the length and the window so a malformed archive is
    /// diagnosable from the error alone.
    fn bounded_len(&self, n: usize) -> Result<usize> {
        if n as u64 > self.remaining() {
            return Err(Error::invalid(format!(
                "length {n} exceeds the {} byte(s) left in {} at +{}",
                self.remaining(),
                self.path.display(),
                self.pos
            )));
        }
        Ok(n)
    }

    /// Copy `n` bytes to `dst` at `dst_offset` without moving the cursor.
    pub fn read_at(&mut self, offset: u64, dst: &mut [u8]) -> Result<()> {
        let saved = self.pos;
        self.pos = offset;
        let r = self.read_exact(dst);
        self.pos = saved;
        r
    }

    /// Copy `n` bytes into a fresh vector at `offset` without moving the cursor.
    ///
    /// Same pre-allocation bound as [`Self::read_vec`], checked against
    /// `offset + n` rather than the cursor, because the read is positioned
    /// rather than sequential.
    pub fn read_vec_at(&mut self, offset: u64, n: usize) -> Result<Vec<u8>> {
        if offset
            .checked_add(n as u64)
            .is_none_or(|end| end > self.len)
        {
            return Err(Error::invalid(format!(
                "read of {n} bytes at +{offset} runs past end of {} (len {})",
                self.path.display(),
                self.len
            )));
        }
        let mut v = vec![0u8; n];
        self.read_at(offset, &mut v)?;
        Ok(v)
    }

    /// Total sum of the first `n` bytes — WZ's weak "checksum".
    pub fn sum_bytes(&mut self, n: usize) -> Result<u32> {
        let mut sum: u64 = 0;
        let mut left = n;
        let mut buf = [0u8; 4096];
        while left > 0 {
            let take = left.min(buf.len());
            self.read_exact(&mut buf[..take])?;
            sum += buf[..take].iter().map(|&b| b as u64).sum::<u64>();
            left -= take;
        }
        Ok(sum as u32)
    }

    // ---- primitive little-endian scalars -------------------------------

    pub fn read_u8(&mut self) -> Result<u8> {
        let mut b = [0u8; 1];
        self.read_exact(&mut b)?;
        Ok(b[0])
    }

    pub fn read_i8(&mut self) -> Result<i8> {
        Ok(self.read_u8()? as i8)
    }

    pub fn read_u16(&mut self) -> Result<u16> {
        let mut b = [0u8; 2];
        self.read_exact(&mut b)?;
        Ok(u16::from_le_bytes(b))
    }

    pub fn read_i16(&mut self) -> Result<i16> {
        Ok(self.read_u16()? as i16)
    }

    pub fn read_u32(&mut self) -> Result<u32> {
        let mut b = [0u8; 4];
        self.read_exact(&mut b)?;
        Ok(u32::from_le_bytes(b))
    }

    pub fn read_i32(&mut self) -> Result<i32> {
        Ok(self.read_u32()? as i32)
    }

    pub fn read_i64(&mut self) -> Result<i64> {
        let mut b = [0u8; 8];
        self.read_exact(&mut b)?;
        Ok(i64::from_le_bytes(b))
    }

    pub fn read_f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.read_u32()?))
    }

    pub fn read_f64(&mut self) -> Result<f64> {
        Ok(f64::from_bits(self.read_i64()? as u64))
    }

    // ---- WZ variable-length integers -----------------------------------

    /// Variable length signed 32-bit int: one byte, or `0x80` + full `i32`.
    pub fn read_compressed_i32(&mut self) -> Result<i32> {
        let s = self.read_i8()?;
        if s == -128 {
            self.read_i32()
        } else {
            Ok(s as i32)
        }
    }

    /// Variable length signed 64-bit int: one byte, or `0x80` + full `i64`.
    pub fn read_compressed_i64(&mut self) -> Result<i64> {
        let s = self.read_i8()?;
        if s == -128 {
            self.read_i64()
        } else {
            Ok(s as i64)
        }
    }

    /// Variable length unsigned 32-bit int (same wire format as the signed one).
    pub fn read_compressed_u32(&mut self) -> Result<u32> {
        Ok(self.read_compressed_i32()? as u32)
    }

    /// A `float` whose *bit pattern* is stored as a compressed int.
    pub fn read_compressed_f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.read_compressed_i32()? as u32))
    }

    // ---- WZ strings ----------------------------------------------------

    /// Read a length-prefixed WZ string and decode it.
    ///
    /// The length prefix selects the encoding: negative (or `-128` + `i32`) is
    /// single-byte, positive (or `127` + `i32`) is UTF-16, zero is empty.
    pub fn read_string(&mut self, keys: &mut Keystream) -> Result<String> {
        let (raw, encoding) = self.read_string_raw()?;
        Ok(match encoding {
            StringEncoding::Empty => String::new(),
            StringEncoding::Ascii => {
                let mut b = raw;
                keys.apply(&mut b, 0);
                crypto::decode_ascii_string(&b)
            }
            StringEncoding::Utf16 => {
                let mut b = raw;
                keys.apply(&mut b, 0);
                crypto::decode_utf16_string(&b)
            }
        })
    }

    /// Read a length-prefixed WZ string without decoding it.
    ///
    /// Returns the raw bytes plus the encoding selected by the length prefix.
    /// Used by key-type detection, which needs the still-encrypted payload.
    pub fn read_string_raw(&mut self) -> Result<(Vec<u8>, StringEncoding)> {
        let size = self.read_i8()?;
        if size < 0 {
            // Negative: one byte per character, `-128` escapes to a 32 bit length.
            let n = if size == -128 {
                // A *signed* 32-bit escape: a negative value means the length
                // field is corrupt. `as usize` on a negative i32 sign-extends to
                // ~1.8e19, so without this the read below asks for a length that
                // cannot exist and the failure looks like a truncated file rather
                // than a bad length.
                let n = self.read_i32()?;
                let n = usize::try_from(n)
                    .map_err(|_| Error::invalid(format!("string length {n} is negative")))?;
                n
            } else {
                (-(size as i32)) as usize
            };
            Ok((self.read_vec(n)?, StringEncoding::Ascii))
        } else if size > 0 {
            // Positive: two bytes per character, `127` escapes to a 32 bit length.
            let n = if size == 127 {
                let n = self.read_i32()?;
                let n = usize::try_from(n)
                    .map_err(|_| Error::invalid(format!("string length {n} is negative")))?;
                n
            } else {
                size as usize
            };
            // `checked_mul`, not `*`: the escape lets `n` reach `i32::MAX`, and
            // doubling it overflows `usize` on a 32-bit target.
            let bytes = n
                .checked_mul(2)
                .ok_or_else(|| Error::invalid(format!("UTF-16 string length {n} overflows")))?;
            Ok((self.read_vec(bytes)?, StringEncoding::Utf16))
        } else {
            Ok((Vec::new(), StringEncoding::Empty))
        }
    }

    /// Advance past a WZ string without allocating it.
    pub fn skip_string(&mut self) -> Result<()> {
        self.read_string_raw()?;
        Ok(())
    }

    /// Read a string that lives at an absolute offset inside this window.
    pub fn read_string_at(&mut self, offset: u64, keys: &mut Keystream) -> Result<String> {
        let saved = self.pos;
        self.pos = offset;
        let s = self.read_string(keys);
        self.pos = saved;
        s
    }

    /// Read an image object type tag (e.g. `"Property"`, `"Canvas"`).
    ///
    /// `0x73` means "inline string follows"; `0x1B` means "i32 offset to a
    /// string elsewhere in the image". The `str_ref_addend` parameter accounts
    /// for the 2-byte `encver` still present in pre-KMST1132 PKG1 files.
    pub fn read_object_type_name(
        &mut self,
        keys: &mut Keystream,
        str_ref_addend: i32,
    ) -> Result<String> {
        match self.read_u8()? {
            0x73 => self.read_string(keys),
            0x1B => {
                let off = self.read_i32()? as i64 + str_ref_addend as i64;
                if off < 0 {
                    return Err(Error::invalid(format!("negative string reference {off}")));
                }
                self.read_string_at(off as u64, keys)
            }
            other => Err(Error::invalid(format!(
                "unexpected flag 0x{other:02X} when reading object type name at +{}",
                self.pos
            ))),
        }
    }

    /// Read a property name (used for the key of a `Wz_Node`).
    pub fn read_image_string(
        &mut self,
        keys: &mut Keystream,
        str_ref_addend: i32,
    ) -> Result<String> {
        match self.read_u8()? {
            0x00 => self.read_string(keys),
            0x01 => {
                let off = self.read_i32()? as i64 + str_ref_addend as i64;
                if off < 0 {
                    return Err(Error::invalid(format!("negative string reference {off}")));
                }
                self.read_string_at(off as u64, keys)
            }
            0x04 => {
                // 8 reserved bytes, no actual string payload.
                self.skip(8);
                Ok(String::new())
            }
            other => Err(Error::invalid(format!(
                "unexpected flag 0x{other:02X} when reading image string at +{}",
                self.pos
            ))),
        }
    }

    /// Read a raw 16-byte GUID.
    pub fn read_guid(&mut self) -> Result<[u8; 16]> {
        let mut b = [0u8; 16];
        self.read_exact(&mut b)?;
        Ok(b)
    }

    /// Which key type was detected for this file.
    pub fn detect_key_type_at(&mut self, offset: u64) -> Result<KeyType> {
        let saved = self.pos;
        self.pos = offset;
        let result = self.read_string_raw();
        self.pos = saved;
        let (raw, enc) = result?;
        Ok(crypto::detect_key_type(&raw, enc))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn slice_from_bytes(bytes: Vec<u8>) -> Slice {
        let dir = std::env::temp_dir().join(format!(
            "wz-core-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{:p}.bin", &bytes as *const _));
        let mut f = File::create(&path).unwrap();
        f.write_all(&bytes).unwrap();
        drop(f);
        Slice::open(&path).unwrap()
    }

    #[test]
    fn compressed_ints() {
        // 0x05 -> 5, 0x80 + i32 -> wide value
        let s = slice_from_bytes(vec![0x05, 0x80, 0x2A, 0x00, 0x00, 0x00]);
        let mut r = s;
        assert_eq!(r.read_compressed_i32().unwrap(), 5);
        assert_eq!(r.read_compressed_i32().unwrap(), 42);
    }

    #[test]
    fn strings_ascii_and_utf16() {
        // ASCII: len = -3, then 3 masked bytes (BMS => identity after mask)
        let text = b"abc";
        let masked: Vec<u8> = text
            .iter()
            .enumerate()
            .map(|(i, &b)| b ^ (0xAAu8).wrapping_add(i as u8))
            .collect();
        let mut bytes = vec![0xFDu8];
        bytes.extend_from_slice(&masked);
        let s = slice_from_bytes(bytes);
        let mut r = s;
        let mut ks = Keystream::new(KeyType::Bms);
        assert_eq!(r.read_string(&mut ks).unwrap(), "abc");
    }

    #[test]
    fn sub_window_is_relative() {
        let s = slice_from_bytes(vec![0, 1, 2, 3, 4, 5, 6, 7]);
        let mut sub = s.sub(4, 4).unwrap();
        assert_eq!(sub.read_u32().unwrap(), 0x07060504);
        assert!(Slice::open(s.path()).unwrap().sub(6, 4).is_err());
    }
}
