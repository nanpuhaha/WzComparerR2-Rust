//! `Canvas` (a.k.a. `Wz_Png`) support: payload extraction and pixel decoding.
//!
//! A canvas stores a zlib-compressed texture. Newer clients wrap the zlib
//! stream in length-prefixed chunks that are each XOR-obfuscated with the file
//! keystream restarting at offset 0; older ones store a plain zlib stream
//! behind a single leading version byte.
//!
//! Supported texture encodings mirror WzComparerR2's `ImageCodec`. BC7 and
//! RGBA32Float are recognised but reported as unsupported rather than silently
//! producing garbage.
//!
//! Ported from `Wz_Png` / `ImageCodec` in WzComparerR2.

use std::io::Read;

use flate2::read::{DeflateDecoder, ZlibDecoder};

use crate::crypto::{KeyType, Keystream};
use crate::error::{Error, Result};
use crate::reader::Slice;

/// WZ texture encoding.
///
/// The legacy numbering folds `scale` into the format code, which is why the
/// discriminant values look irregular (257 = 1 + 256, 513 = 1 + 512, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum TextureFormat {
    /// Raw 32-bit BGRA pixels.
    Raw = 0,
    /// 16-bit ARGB4444.
    Argb4444 = 1,
    /// 32-bit RGBA.
    Argb8888 = 2,
    /// 16-bit ARGB1555 (5 bits per channel + 1 alpha bit).
    Argb1555 = 257,
    /// 16-bit RGB565.
    Rgb565 = 513,
    /// Single 16-bit channel, used for masks.
    R16 = 769,
    /// BC2 / DXT3: explicit 4-bit alpha.
    Dxt3 = 1026,
    /// BC3 / DXT5: interpolated alpha.
    Dxt5 = 2050,
    /// 8-bit alpha only.
    A8 = 2304,
    /// 32-bit R10G10B10A2.
    Rgba1010102 = 2562,
    /// BC1.
    Dxt1 = 4097,
    /// BC7 — recognised, not decoded.
    Bc7 = 4098,
    /// 4x32-bit float RGBA — recognised, not decoded.
    Rgba32Float = 4100,
}

impl std::fmt::Display for TextureFormat {
    /// The variant name, which is what the bindings and diagnostics show.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

impl TextureFormat {
    /// Decode the on-disk format code.
    pub fn from_i32(v: i32) -> Option<TextureFormat> {
        use TextureFormat::*;
        Some(match v {
            0 => Raw,
            1 => Argb4444,
            2 => Argb8888,
            257 => Argb1555,
            513 => Rgb565,
            769 => R16,
            1026 => Dxt3,
            2050 => Dxt5,
            2304 => A8,
            2562 => Rgba1010102,
            4097 => Dxt1,
            4098 => Bc7,
            4100 => Rgba32Float,
            _ => return None,
        })
    }

    /// `true` for the block-compressed encodings.
    pub fn is_block_compressed(self) -> bool {
        matches!(
            self,
            TextureFormat::Dxt1 | TextureFormat::Dxt3 | TextureFormat::Dxt5 | TextureFormat::Bc7
        )
    }

    /// Bytes one 4x4 block occupies for this encoding.
    pub fn block_size(self) -> Option<usize> {
        match self {
            TextureFormat::Dxt1 => Some(8),
            TextureFormat::Dxt3 | TextureFormat::Dxt5 => Some(16),
            TextureFormat::Bc7 => Some(16),
            _ => None,
        }
    }

    /// Uncompressed size of one page, in bytes, ignoring the legacy `scale`.
    pub fn uncompressed_size(self, width: i32, height: i32) -> Result<usize> {
        let w = width.max(0) as usize;
        let h = height.max(0) as usize;
        w.checked_mul(h)
            .ok_or_else(|| Error::invalid("canvas dimensions overflow"))
            .map(|px| match self {
                TextureFormat::Argb4444
                | TextureFormat::Argb1555
                | TextureFormat::Rgb565
                | TextureFormat::R16 => px * 2,
                TextureFormat::Argb8888 | TextureFormat::Rgba1010102 | TextureFormat::Raw => px * 4,
                TextureFormat::Dxt3 | TextureFormat::Dxt5 | TextureFormat::Bc7 => {
                    w.div_ceil(4) * h.div_ceil(4) * 16
                }
                TextureFormat::Dxt1 => w.div_ceil(4) * h.div_ceil(4) * 8,
                TextureFormat::A8 => px,
                TextureFormat::Rgba32Float => px * 16,
            })
    }
}

/// Maximum allowed single dimension (width or height) for a canvas.
pub const MAX_CANVAS_DIMENSION: usize = 16384;
/// Maximum allowed uncompressed RGBA pixel buffer size (256 MiB).
pub const MAX_CANVAS_RGBA_BYTES: usize = 256 * 1024 * 1024;

/// Everything read out of a `Canvas` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PngInfo {
    pub width: i32,
    pub height: i32,
    /// Length of the compressed blob, including the leading version byte.
    pub data_len: u32,
    pub format: TextureFormat,
    /// Legacy `scale` exponent; the real divisor is `1 << scale`.
    pub scale: u32,
    /// Page count; 0 means single page.
    pub pages: u32,
    /// Unused header field, preserved so callers can inspect raw bytes.
    pub unknown1: i32,
    /// Offset of the compressed blob, relative to the start of the `.img`.
    pub offset: u32,
}

impl PngInfo {
    /// `1 << scale`, or 1 when scale is 0.
    pub fn actual_scale(&self) -> u32 {
        if self.scale > 0 {
            1u32 << self.scale.min(20)
        } else {
            1
        }
    }

    /// Effective page count (at least 1).
    pub fn actual_pages(&self) -> u32 {
        if self.pages > 0 {
            self.pages
        } else {
            1
        }
    }

    /// Width/height of the stored pixel data, after dividing out `scale`.
    pub fn storage_size(&self) -> Result<(usize, usize)> {
        let scale = self.actual_scale();
        let (mut w, mut h) = (self.width, self.height);
        if scale > 1 {
            let s = scale as i32;
            if w % s != 0 || h % s != 0 {
                return Err(Error::invalid(format!(
                    "canvas {}x{} is not divisible by scale {}",
                    w, h, s
                )));
            }
            w /= s;
            h /= s;
        }
        if w <= 0 || h <= 0 {
            return Err(Error::invalid(format!(
                "canvas has degenerate size {}x{}",
                w, h
            )));
        }
        if (w as usize) > MAX_CANVAS_DIMENSION || (h as usize) > MAX_CANVAS_DIMENSION {
            return Err(Error::invalid(format!(
                "canvas dimensions {}x{} exceed maximum limit {}",
                w, h, MAX_CANVAS_DIMENSION
            )));
        }
        let total_px = (w as usize)
            .checked_mul(h as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| Error::invalid("canvas dimensions overflow"))?;
        if total_px > MAX_CANVAS_RGBA_BYTES {
            return Err(Error::invalid(format!(
                "canvas raw size {} bytes exceeds maximum allowed buffer size of {} bytes",
                total_px, MAX_CANVAS_RGBA_BYTES
            )));
        }
        Ok((w as usize, h as usize))
    }

    /// Uncompressed size of one page.
    pub fn raw_size_per_page(&self) -> Result<usize> {
        let (w, h) = self.storage_size()?;
        self.format.uncompressed_size(w as i32, h as i32)
    }

    /// Uncompressed size of every page.
    pub fn raw_size(&self) -> Result<usize> {
        self.raw_size_per_page()?
            .checked_mul(self.actual_pages() as usize)
            .ok_or_else(|| Error::invalid("canvas raw size overflow"))
    }
}

/// A decoded image: RGBA8, RGBA16 for the single-channel `R16` format, or
/// float RGBA for `Rgba32Float`.
///
/// `Eq` is deliberately not derived: float samples make it meaningless, and
/// NaN would make it false anyway.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Decoded {
    /// 8 bits per channel, 4 channels, row-major, no padding.
    Rgba8 {
        width: i32,
        height: i32,
        data: Vec<u8>,
    },
    /// 16 bits per channel, 4 channels (`R16` widened to opaque grey).
    Rgba16 {
        width: i32,
        height: i32,
        data: Vec<u8>,
    },
    /// 32-bit float per channel, 4 channels, row major, no padding.
    ///
    /// `Rgba32Float` canvases are HDR: values may sit outside `0.0..=1.0`, so
    /// they are kept as floats rather than clamped into an integer format.
    Rgba32F {
        width: i32,
        height: i32,
        data: Vec<f32>,
    },
}

impl Decoded {
    pub fn width(&self) -> i32 {
        match self {
            Decoded::Rgba8 { width, .. } | Decoded::Rgba16 { width, .. } => *width,
            Decoded::Rgba32F { width, .. } => *width,
        }
    }

    pub fn height(&self) -> i32 {
        match self {
            Decoded::Rgba8 { height, .. } | Decoded::Rgba16 { height, .. } => *height,
            Decoded::Rgba32F { height, .. } => *height,
        }
    }

    /// Convert any decoded canvas representation into a standard 8-bit RGBA byte buffer.
    pub fn to_rgba8(&self) -> (u32, u32, Vec<u8>) {
        let w = self.width().max(0) as u32;
        let h = self.height().max(0) as u32;
        match self {
            Decoded::Rgba8 { data, .. } => (w, h, data.clone()),
            Decoded::Rgba16 { data, .. } => {
                let px_bytes = (w as usize)
                    .checked_mul(h as usize)
                    .and_then(|px| px.checked_mul(4))
                    .unwrap_or(0);
                let mut out = Vec::with_capacity(px_bytes);
                for chunk in data.as_chunks::<2>().0 {
                    out.push(chunk[0]);
                }
                (w, h, out)
            }
            Decoded::Rgba32F { data, .. } => {
                let px_bytes = (w as usize)
                    .checked_mul(h as usize)
                    .and_then(|px| px.checked_mul(4))
                    .unwrap_or(0);
                let mut out = Vec::with_capacity(px_bytes);
                for &val in data {
                    let clamped = (val.clamp(0.0, 1.0) * 255.0).round() as u8;
                    out.push(clamped);
                }
                (w, h, out)
            }
        }
    }
}

/// Peel the chunked obfuscation layer off a canvas payload.
///
/// Each chunk is `[len: i32 LE][len bytes of keystream-obfuscated deflate]`,
/// and the keystream restarts at offset 0 for every chunk. Returns the
/// concatenated deflate stream, still carrying its zlib header.
fn strip_chunked_encryption(raw: Vec<u8>, key: KeyType) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut p = 0usize;
    let mut chunks = 0usize;
    while p + 4 <= raw.len() {
        let len = i32::from_le_bytes([raw[p], raw[p + 1], raw[p + 2], raw[p + 3]]);
        if len <= 0 {
            break;
        }
        let start = p + 4;
        let end = match start.checked_add(len as usize) {
            Some(e) if e <= raw.len() => e,
            _ => break,
        };
        let mut chunk = raw[start..end].to_vec();
        Keystream::new(key).apply(&mut chunk, 0);
        out.extend_from_slice(&chunk);
        p = end;
        chunks += 1;
    }
    if chunks == 0 {
        // No chunk framing was understood; hand back the original bytes so the
        // inflate error describes compression rather than framing.
        return raw;
    }
    out
}

/// Which deflate framing a canvas payload uses.
#[derive(Clone, Copy)]
enum Wrap {
    /// Standard zlib: 2 byte header, deflate body, adler32 trailer.
    Zlib,
    /// Headerless deflate.
    Raw,
}

/// Decode one framing, discarding `skip` leading output bytes.
///
/// Returns `None` when the framing does not apply — either the header does not
/// validate, the stream errors, or fewer than `cap` bytes come out. Requiring
/// `cap` bytes is what stops a mis-detected framing from silently producing a
/// short but "valid looking" page.
fn inflate_attempt(data: &[u8], wrap: Wrap, skip: usize, cap: Option<usize>) -> Option<Vec<u8>> {
    let mut r: Box<dyn Read + '_> = match wrap {
        Wrap::Zlib => Box::new(ZlibDecoder::new(data)),
        Wrap::Raw => Box::new(DeflateDecoder::new(data)),
    };

    let mut sink = vec![0u8; 64 * 1024];
    let mut left = skip;
    while left > 0 {
        let want = left.min(sink.len());
        let n = r.read(&mut sink[..want]).ok()?;
        if n == 0 {
            return None;
        }
        left -= n;
    }

    let mut out = Vec::new();
    loop {
        let n = r.read(&mut sink).ok()?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&sink[..n]);
        if let Some(c) = cap {
            if out.len() >= c {
                break;
            }
        }
    }
    match cap {
        Some(c) if out.len() < c => None,
        _ if out.is_empty() => None,
        _ => Some(out),
    }
}

/// Inflate `bytes`, discarding `skip` leading output bytes.
///
/// `cap` bounds how much output is materialised; pass `None` to read
/// everything.
pub fn inflate(bytes: &[u8], skip: usize, cap: Option<usize>) -> Result<Vec<u8>> {
    if bytes.is_empty() {
        return Err(Error::invalid("canvas payload is empty"));
    }
    // Ordered so the correct framing is tried first: a valid zlib header wins,
    // then headerless deflate from byte zero, then deflate whose 2 byte zlib
    // header is still attached (what WzComparerR2's plain branch feeds in).
    let mut attempts: Vec<(&[u8], Wrap)> = vec![(bytes, Wrap::Zlib), (bytes, Wrap::Raw)];
    if bytes.len() > 2 {
        attempts.push((&bytes[2..], Wrap::Raw));
    }
    for (data, wrap) in attempts {
        if let Some(v) = inflate_attempt(data, wrap, skip, cap) {
            return Ok(v);
        }
    }
    Err(Error::invalid(format!(
        "canvas payload could not be inflated ({} bytes of compressed data)",
        bytes.len()
    )))
}

/// Read and inflate a canvas payload, skipping the first `skip_bytes` of output.
///
/// Skipping rather than keeping is what makes multi-page canvases cheap: to
/// reach page 3 we count the output of pages 1 and 2 but never allocate it.
pub fn read_raw_data(
    img: &mut Slice,
    info: &PngInfo,
    key: KeyType,
    skip_bytes: usize,
) -> Result<Vec<u8>> {
    let compressed = compressed_payload(img, info, key)?;
    inflate(&compressed, skip_bytes, None)
}

/// Return the compressed bytes of a canvas, undoing chunk obfuscation if needed.
fn compressed_payload(img: &mut Slice, info: &PngInfo, key: KeyType) -> Result<Vec<u8>> {
    let end = info.offset as u64 + info.data_len as u64;
    if end > img.file_len() {
        return Err(Error::invalid("canvas payload runs past end of image"));
    }
    // Byte `offset` is a format/version byte. A plain zlib stream follows, and
    // its 2 byte header is 0x78 0x9C at the compression level MapleStory uses.
    let body_start = info.offset as u64 + 1;
    let mut head = [0u8; 2];
    img.read_at(body_start, &mut head)?;

    if u16::from_le_bytes(head) == 0x9C78 {
        return img.read_vec_at(body_start, (end - body_start) as usize);
    }

    // Otherwise assume length-prefixed chunks starting at `body_start`.
    let mut len_bytes = [0u8; 4];
    img.read_at(body_start, &mut len_bytes)?;
    let first = i32::from_le_bytes(len_bytes);
    if first > 0 && (body_start + 4 + first as u64) <= end {
        let chunked = img.read_vec_at(body_start, (first as usize) + 4)?;
        return Ok(strip_chunked_encryption(chunked, key));
    }
    // Last resort: the whole remainder, unstripped.
    img.read_vec_at(body_start, (end - body_start) as usize)
}

/// Inflate one page worth of pixels.
///
/// Only the requested page is materialised; earlier pages are decompressed and
/// discarded, which is much cheaper than decoding them one at a time.
pub(crate) fn extract_page(
    img: &mut Slice,
    info: &PngInfo,
    key: KeyType,
    page: u32,
) -> Result<Decoded> {
    let per_page = info.raw_size_per_page()?;
    let pages = info.actual_pages();
    if page >= pages {
        return Err(Error::invalid(format!(
            "page {} out of range (canvas has {} page(s))",
            page, pages
        )));
    }
    let compressed = compressed_payload(img, info, key)?;
    let pixels = inflate(&compressed, page as usize * per_page, Some(per_page))?;
    decode_pixels(info, &pixels[..per_page])
}

/// Decode raw pixel bytes into RGBA according to the canvas format.
pub(crate) fn decode_pixels(info: &PngInfo, pixels: &[u8]) -> Result<Decoded> {
    let (w, h) = info.storage_size()?;
    use TextureFormat::*;

    let buf_len = w
        .checked_mul(h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| Error::invalid("canvas dimension overflow"))?;
    let mut out = vec![0u8; buf_len];
    let r8 = |out: Vec<u8>| -> Result<Decoded> {
        Ok(Decoded::Rgba8 {
            width: w as i32,
            height: h as i32,
            data: out,
        })
    };

    match info.format {
        Raw | Argb8888 => {
            let n = w * h;
            if info.format == Raw {
                // `Raw` is BGRA on disk.
                for (i, px) in pixels.as_chunks::<4>().0.iter().take(n).enumerate() {
                    out[i * 4..i * 4 + 4].copy_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
            } else {
                out.copy_from_slice(&pixels[..n * 4]);
            }
            r8(out)
        }
        Argb4444 => {
            for (i, px) in pixels.as_chunks::<2>().0.iter().take(w * h).enumerate() {
                let v = u16::from_le_bytes([px[0], px[1]]);
                out[i * 4] = expand4((v >> 8) & 0xF);
                out[i * 4 + 1] = expand4((v >> 4) & 0xF);
                out[i * 4 + 2] = expand4(v & 0xF);
                out[i * 4 + 3] = expand4((v >> 12) & 0xF);
            }
            r8(out)
        }
        Argb1555 => {
            for (i, px) in pixels.as_chunks::<2>().0.iter().take(w * h).enumerate() {
                let v = u16::from_le_bytes([px[0], px[1]]);
                out[i * 4] = expand5((v >> 10) & 0x1F);
                out[i * 4 + 1] = expand5((v >> 5) & 0x1F);
                out[i * 4 + 2] = expand5(v & 0x1F);
                out[i * 4 + 3] = u8::from(v & 0x8000 != 0) * 255;
            }
            r8(out)
        }
        Rgb565 => {
            for (i, px) in pixels.as_chunks::<2>().0.iter().take(w * h).enumerate() {
                let v = u16::from_le_bytes([px[0], px[1]]);
                out[i * 4] = expand5((v >> 11) & 0x1F);
                out[i * 4 + 1] = expand6((v >> 5) & 0x3F);
                out[i * 4 + 2] = expand5(v & 0x1F);
                out[i * 4 + 3] = 255;
            }
            r8(out)
        }
        Rgba1010102 => {
            for (i, px) in pixels.as_chunks::<4>().0.iter().take(w * h).enumerate() {
                let v = u32::from_le_bytes([px[0], px[1], px[2], px[3]]);
                out[i * 4] = (((v >> 22) & 0x3FF) as u8) >> 2;
                out[i * 4 + 1] = (((v >> 12) & 0x3FF) as u8) >> 2;
                out[i * 4 + 2] = (((v >> 2) & 0x3FF) as u8) >> 2;
                out[i * 4 + 3] = ((v & 0x3) as u8) * 85;
            }
            r8(out)
        }
        A8 => {
            // Alpha-only textures render as opaque black plus stored alpha.
            for (i, &a) in pixels.iter().take(w * h).enumerate() {
                out[i * 4 + 3] = a;
            }
            r8(out)
        }
        R16 => {
            let mut wide = vec![0u8; w * h * 8];
            for (i, px) in pixels.as_chunks::<2>().0.iter().take(w * h).enumerate() {
                let v = u16::from_le_bytes([px[0], px[1]]);
                for c in 0..4 {
                    wide[i * 8 + c * 2] = v as u8;
                    wide[i * 8 + c * 2 + 1] = (v >> 8) as u8;
                }
            }
            Ok(Decoded::Rgba16 {
                width: w as i32,
                height: h as i32,
                data: wide,
            })
        }
        Dxt1 => decode_bc(pixels, w, h, BcKind::Dxt1),
        Dxt3 => decode_bc(pixels, w, h, BcKind::Dxt3),
        Dxt5 => decode_bc(pixels, w, h, BcKind::Dxt5),
        Bc7 => decode_bc7(pixels, w, h),
        Rgba32Float => {
            let need = w * h * 16;
            if pixels.len() < need {
                return Err(Error::invalid(format!(
                    "RGBA32Float canvas: got {} bytes, expected {}",
                    pixels.len(),
                    need
                )));
            }
            let mut out = vec![0f32; w * h * 4];
            for (i, px) in pixels.as_chunks::<16>().0.iter().take(w * h).enumerate() {
                for c in 0..4 {
                    out[i * 4 + c] = f32::from_le_bytes([
                        px[c * 4],
                        px[c * 4 + 1],
                        px[c * 4 + 2],
                        px[c * 4 + 3],
                    ]);
                }
            }
            Ok(Decoded::Rgba32F {
                width: w as i32,
                height: h as i32,
                data: out,
            })
        }
    }
}

#[derive(Clone, Copy)]
enum BcKind {
    Dxt1,
    Dxt3,
    Dxt5,
}

/// Decode a BC1 / BC2 / BC3 page.
fn decode_bc(pixels: &[u8], w: usize, h: usize, kind: BcKind) -> Result<Decoded> {
    let block_bytes = match kind {
        BcKind::Dxt1 => 8,
        _ => 16,
    };
    let blocks_x = w.div_ceil(4);
    let blocks_y = h.div_ceil(4);
    let need = blocks_x * blocks_y * block_bytes;
    if pixels.len() < need {
        return Err(Error::invalid(format!(
            "block-compressed canvas: got {} bytes, expected {}",
            pixels.len(),
            need
        )));
    }

    let mut out = vec![0u8; w * h * 4];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let bo = (by * blocks_x + bx) * block_bytes;
            let block = &pixels[bo..bo + block_bytes];

            // Colour half: always two RGB565 endpoints plus a 2-bit index plane.
            let (color_off, alpha) = match kind {
                BcKind::Dxt1 => (0, None),
                BcKind::Dxt3 => (8, Some(AlphaSource::Explicit4Bit(block))),
                BcKind::Dxt5 => (8, Some(AlphaSource::Interpolated(block))),
            };
            let c0 = u16::from_le_bytes([block[color_off], block[color_off + 1]]);
            let c1 = u16::from_le_bytes([block[color_off + 2], block[color_off + 3]]);
            let palette = build_color_palette(c0, c1, matches!(kind, BcKind::Dxt1));
            let indices = u32::from_le_bytes([
                block[color_off + 4],
                block[color_off + 5],
                block[color_off + 6],
                block[color_off + 7],
            ]);

            for py in 0..4usize {
                for px in 0..4usize {
                    let x = bx * 4 + px;
                    let y = by * 4 + py;
                    if x >= w || y >= h {
                        continue;
                    }
                    let texel = py * 4 + px;
                    let ci = ((indices >> (texel * 2)) & 0x3) as usize;
                    let p = palette[ci];
                    // BC1 stores alpha in the palette; BC2/BC3 have a dedicated
                    // alpha block that always wins.
                    let a = match &alpha {
                        Some(src) => src.at(texel),
                        None => p[3],
                    };
                    let o = (y * w + x) * 4;
                    out[o] = p[0];
                    out[o + 1] = p[1];
                    out[o + 2] = p[2];
                    out[o + 3] = a;
                }
            }
        }
    }
    Ok(Decoded::Rgba8 {
        width: w as i32,
        height: h as i32,
        data: out,
    })
}

/// Decode a BC7 page.
///
/// Unlike BC1/2/3 there is no per-block size arithmetic to do: every block is 16
/// bytes regardless of mode, because the mode selects subsets rather than a
/// different layout. Only the block grid needs padding out to whole 4x4 tiles.
fn decode_bc7(pixels: &[u8], w: usize, h: usize) -> Result<Decoded> {
    let blocks_x = w.div_ceil(4);
    let blocks_y = h.div_ceil(4);
    let need = blocks_x * blocks_y * 16;
    if pixels.len() < need {
        return Err(Error::invalid(format!(
            "BC7 canvas: got {} bytes, expected {}",
            pixels.len(),
            need
        )));
    }

    let mut out = vec![0u8; w * h * 4];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let bo = (by * blocks_x + bx) * 16;
            let mut block = [0u8; 16];
            block.copy_from_slice(&pixels[bo..bo + 16]);
            let texels = crate::bc7::decode_block(&block);

            for py in 0..4usize {
                for px in 0..4usize {
                    let x = bx * 4 + px;
                    let y = by * 4 + py;
                    if x >= w || y >= h {
                        continue;
                    }
                    let o = (y * w + x) * 4;
                    out[o..o + 4].copy_from_slice(&texels[py * 4 + px]);
                }
            }
        }
    }
    Ok(Decoded::Rgba8 {
        width: w as i32,
        height: h as i32,
        data: out,
    })
}

/// The four RGBA entries of a BC colour half.
///
/// DXT1 has two modes: when `c0 <= c1` the block is "punch-through", where the
/// third entry is the plain midpoint and the fourth is fully transparent.
/// Otherwise all four are opaque and the inner two are one-third blends.
/// BC2/BC3 colour halves always use the opaque form.
fn build_color_palette(c0: u16, c1: u16, is_dxt1: bool) -> [[u8; 4]; 4] {
    let a = rgb565_to_rgb(c0);
    let b = rgb565_to_rgb(c1);
    let opaque = |c: [u8; 3]| [c[0], c[1], c[2], 255];
    if is_dxt1 && c0 <= c1 {
        [opaque(a), opaque(b), opaque(mix(a, b, 2)), [0, 0, 0, 0]]
    } else {
        [
            opaque(a),
            opaque(b),
            opaque(mix(a, b, 1)),
            opaque(mix(a, b, 3)),
        ]
    }
}

/// `step` 1 => `(2*a + b) / 3`, step 2 => `(a + b) / 2`, step 3 => `(a + 2*b) / 3`.
fn mix(a: [u8; 3], b: [u8; 3], step: u32) -> [u8; 3] {
    let f = |x: u8, y: u8| -> u8 {
        match step {
            1 => ((x as u16 * 2 + y as u16) / 3) as u8,
            2 => ((x as u16 + y as u16) / 2) as u8,
            _ => ((x as u16 + y as u16 * 2) / 3) as u8,
        }
    };
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

enum AlphaSource<'a> {
    /// BC2: 8 bytes, two 4-bit values per byte, in texel order.
    Explicit4Bit(&'a [u8]),
    /// BC3: two 8-bit endpoints plus a 6-byte 3-bit index plane.
    Interpolated(&'a [u8]),
}

impl AlphaSource<'_> {
    fn at(&self, texel: usize) -> u8 {
        match self {
            AlphaSource::Explicit4Bit(block) => {
                let byte = block[texel / 2];
                if texel.is_multiple_of(2) {
                    (byte >> 4) * 17
                } else {
                    (byte & 0xF) * 17
                }
            }
            AlphaSource::Interpolated(block) => {
                let a0 = block[0];
                let a1 = block[1];
                let idx = ((block[2 + texel / 3] as u32) >> ((texel % 3) * 3)) & 0x7;
                let table = build_alpha_table(a0, a1);
                table[idx as usize]
            }
        }
    }
}

/// The eight alpha values of a BC3 alpha block.
///
/// The interpolants follow the DXT5 spec: between `a0` and `a1` in one branch,
/// and against `0`/`255` in the other. Each step is a rounded division, written
/// as `div_ceil` to match the spec's "add divisor-1 then divide" form.
fn build_alpha_table(a0: u8, a1: u8) -> [u8; 8] {
    if a0 > a1 {
        [
            a0,
            a1,
            (6 * a0 as u16 + a1 as u16).div_ceil(6) as u8,
            (5 * a0 as u16 + 2 * a1 as u16).div_ceil(6) as u8,
            (4 * a0 as u16 + 3 * a1 as u16).div_ceil(6) as u8,
            (3 * a0 as u16 + 4 * a1 as u16).div_ceil(6) as u8,
            (2 * a0 as u16 + 5 * a1 as u16).div_ceil(6) as u8,
            a1,
        ]
    } else {
        [
            a0,
            a1,
            (4 * a0 as u16 + a1 as u16).div_ceil(5) as u8,
            (3 * a0 as u16 + 2 * a1 as u16).div_ceil(5) as u8,
            (2 * a0 as u16 + 3 * a1 as u16).div_ceil(5) as u8,
            (a0 as u16 + 4 * a1 as u16).div_ceil(5) as u8,
            0,
            255,
        ]
    }
}

fn rgb565_to_rgb(v: u16) -> [u8; 3] {
    [
        expand5((v >> 11) & 0x1F),
        expand6((v >> 5) & 0x3F),
        expand5(v & 0x1F),
    ]
}

fn expand4(v: u16) -> u8 {
    let v = (v & 0xF) as u8;
    (v << 4) | v
}

fn expand5(v: u16) -> u8 {
    let v = (v & 0x1F) as u8;
    (v << 3) | (v >> 2)
}

fn expand6(v: u16) -> u8 {
    let v = (v & 0x3F) as u8;
    (v << 2) | (v >> 4)
}

/// Encode a [`Decoded`] image as a PNG byte stream.
///
/// PNG has no float sample type, so an HDR [`Decoded::Rgba32F`] is tone-mapped
/// into 16-bit rather than clipped: the divisor is the image's own maximum, which
/// preserves relative brightness. Use [`Decoded::Rgba32F`] directly when the
/// float data matters more than being able to write a PNG.
pub(crate) fn encode_png(img: &Decoded) -> Result<Vec<u8>> {
    // `png` takes the sample buffer by slice, so a tone-mapped float image has to
    // be materialised first.
    let mapped;
    let (color, depth, data) = match img {
        Decoded::Rgba8 { data, .. } => (png::ColorType::Rgba, png::BitDepth::Eight, data),
        Decoded::Rgba16 { data, .. } => (png::ColorType::Rgba, png::BitDepth::Sixteen, data),
        Decoded::Rgba32F { data, .. } => {
            mapped = tone_map_to_16bit(data);
            (png::ColorType::Rgba, png::BitDepth::Sixteen, &mapped)
        }
    };
    let mut out = Vec::new();
    {
        // `write_header` consumes the encoder and hands back a writer that must
        // be finished explicitly to flush everything into `out`.
        let mut enc = png::Encoder::new(&mut out, img.width() as u32, img.height() as u32);
        enc.set_color(color);
        enc.set_depth(depth);
        let mut writer = enc.write_header().map_err(png_err)?;
        writer.write_image_data(data).map_err(png_err)?;
        writer.finish().map_err(png_err)?;
    }
    Ok(out)
}

/// Scale HDR samples into `u16`, tone-mapping colour and alpha separately.
///
/// PNG has no float sample type, so an HDR [`Decoded::Rgba32F`] must be converted
/// to integers somehow, and clipping would blow out everything above 1.0. Scaling
/// by the peak preserves relative brightness instead.
///
/// The two groups are scaled independently, and that separation matters: alpha is
/// not luminance, so dividing it by the colour peak would turn an opaque HDR
/// image with a bright highlight into a mostly transparent one. A group whose
/// peak is zero (an all-black or fully transparent image) maps to zero, which is
/// the honest answer rather than a division by zero.
fn tone_map_to_16bit(data: &[f32]) -> Vec<u8> {
    let peak_of = |offset: usize| -> f32 {
        data.iter()
            .skip(offset)
            .step_by(4)
            .filter(|v| v.is_finite())
            .fold(0f32, |m, v| m.max(*v))
    };
    let rgb_peak = peak_of(0).max(peak_of(1)).max(peak_of(2));
    let alpha_peak = peak_of(3);

    let mut out = vec![0u8; data.len() * 2];
    for (i, &v) in data.iter().enumerate() {
        let peak = if i % 4 == 3 { alpha_peak } else { rgb_peak };
        // NaN fails every comparison below, so it lands on 0.
        let n = if peak > 0.0 {
            (v / peak).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = (n * f32::from(u16::MAX)).round() as u16;
        out[i * 2] = q as u8;
        out[i * 2 + 1] = (q >> 8) as u8;
    }
    out
}

fn png_err(e: png::EncodingError) -> Error {
    Error::io(format!("png encoding failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(format: TextureFormat, w: i32, h: i32) -> PngInfo {
        PngInfo {
            width: w,
            height: h,
            data_len: 0,
            format,
            scale: 0,
            pages: 0,
            unknown1: 0,
            offset: 0,
        }
    }

    fn rgba8(d: Decoded) -> (i32, Vec<u8>) {
        match d {
            Decoded::Rgba8 { width, data, .. } => (width, data),
            other => panic!("expected rgba8, got {other:?}"),
        }
    }

    #[test]
    fn argb1555_expansion() {
        let i = info(TextureFormat::Argb1555, 1, 1);
        // 0xFFFF: opaque white. 0x8000: opaque black. 0x7FFF: transparent white.
        assert_eq!(
            rgba8(decode_pixels(&i, &[0xFF, 0xFF]).unwrap()).1,
            vec![255, 255, 255, 255]
        );
        assert_eq!(
            rgba8(decode_pixels(&i, &[0x00, 0x80]).unwrap()).1,
            vec![0, 0, 0, 255]
        );
        assert_eq!(
            rgba8(decode_pixels(&i, &[0xFF, 0x7F]).unwrap()).1,
            vec![255, 255, 255, 0]
        );
    }

    #[test]
    fn rgb565_expansion() {
        let i = info(TextureFormat::Rgb565, 1, 1);
        assert_eq!(
            rgba8(decode_pixels(&i, &[0xFF, 0xFF]).unwrap()).1,
            vec![255, 255, 255, 255]
        );
        assert_eq!(
            rgba8(decode_pixels(&i, &[0x00, 0xF8]).unwrap()).1,
            vec![255, 0, 0, 255]
        );
    }

    #[test]
    fn raw_is_bgra() {
        let i = info(TextureFormat::Raw, 1, 1);
        assert_eq!(
            rgba8(decode_pixels(&i, &[1, 2, 3, 4]).unwrap()).1,
            vec![3, 2, 1, 4]
        );
    }

    #[test]
    fn argb4444_expansion() {
        let i = info(TextureFormat::Argb4444, 1, 1);
        assert_eq!(
            rgba8(decode_pixels(&i, &[0xFF, 0xFF]).unwrap()).1,
            vec![255, 255, 255, 255]
        );
    }

    #[test]
    fn r16_widens_to_opaque_grey16() {
        let i = info(TextureFormat::R16, 2, 1);
        match decode_pixels(&i, &[0x34, 0x12, 0x00, 0x00]).unwrap() {
            Decoded::Rgba16 { data, .. } => {
                assert_eq!(&data[0..2], &[0x34, 0x12]);
                assert_eq!(data.len(), 2 * 8);
            }
            _ => panic!("expected rgba16"),
        }
    }

    #[test]
    fn rgba32_float_reads_little_endian_and_keeps_hdr_range() {
        let i = info(TextureFormat::Rgba32Float, 2, 1);
        let mut px = Vec::new();
        // First texel: 0.5, -2.0 (out of range, must survive), 1.0, 4.0 (HDR alpha).
        for v in [0.5f32, -2.0, 1.0, 4.0] {
            px.extend_from_slice(&v.to_le_bytes());
        }
        // Second texel: all zero.
        px.extend_from_slice(&[0u8; 16]);

        match decode_pixels(&i, &px).unwrap() {
            Decoded::Rgba32F {
                width,
                height,
                data,
            } => {
                assert_eq!((width, height), (2, 1));
                assert_eq!(&data[0..4], &[0.5, -2.0, 1.0, 4.0]);
                assert_eq!(&data[4..8], &[0.0, 0.0, 0.0, 0.0]);
            }
            other => panic!("expected rgba32f, got {other:?}"),
        }
    }

    #[test]
    fn rgba32_float_rejects_a_short_buffer() {
        let i = info(TextureFormat::Rgba32Float, 2, 1);
        let err = decode_pixels(&i, &[0u8; 16]).unwrap_err();
        assert!(format!("{err}").contains("expected 32"), "{err}");
    }

    #[test]
    fn rgba32_float_encodes_by_tone_mapping_not_clipping() {
        // Peak is 4.0, so 4.0 becomes full scale and 1.0 becomes a quarter of it.
        let data = vec![4.0, 1.0, 0.0, 1.0];
        let img = Decoded::Rgba32F {
            width: 1,
            height: 1,
            data: data.clone(),
        };
        let png = encode_png(&img).expect("tone-mapped HDR should encode");
        assert_eq!(&png[1..4], b"PNG");

        // Check the 16-bit samples through the mapping helper directly, so the
        // test needs no PNG parser of its own.
        let mapped = tone_map_to_16bit(&data);
        let peak = u16::from_le_bytes([mapped[0], mapped[1]]);
        let quarter = u16::from_le_bytes([mapped[2], mapped[3]]);
        assert_eq!(peak, u16::MAX, "the peak sample should map to full scale");
        assert!(
            (quarter as i32 - u16::MAX as i32 / 4).abs() <= 1,
            "got {quarter}"
        );
    }

    #[test]
    fn tone_mapping_scales_alpha_independently_of_colour() {
        // Colour peak is 4.0 and alpha peak is 1.0. If alpha were divided by the
        // colour peak it would become 0.25, turning an opaque image into a mostly
        // transparent one.
        let data = vec![4.0, 1.0, 0.0, 1.0];
        let mapped = tone_map_to_16bit(&data);
        let sample = |i: usize| u16::from_le_bytes([mapped[i * 2], mapped[i * 2 + 1]]);

        assert_eq!(sample(0), u16::MAX, "colour peak maps to full scale");
        assert!(
            (sample(1) as i32 - u16::MAX as i32 / 4).abs() <= 1,
            "a quarter of the peak should be about a quarter scale, got {}",
            sample(1)
        );
        assert_eq!(sample(2), 0, "a zero sample stays zero");
        assert_eq!(sample(3), u16::MAX, "opaque alpha must stay opaque");
    }

    #[test]
    fn tone_mapping_handles_a_zero_peak_without_dividing_by_zero() {
        // All black but fully opaque: colour peak is zero, alpha peak is one.
        let mapped = tone_map_to_16bit(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
        let sample = |i: usize| u16::from_le_bytes([mapped[i * 2], mapped[i * 2 + 1]]);
        for i in 0..2 {
            assert_eq!(
                (sample(i * 4), sample(i * 4 + 1), sample(i * 4 + 2)),
                (0, 0, 0)
            );
            assert_eq!(sample(i * 4 + 3), u16::MAX, "black pixels stay opaque");
        }

        // Entirely zero, alpha included: transparent, and no NaN leaks through.
        let zeroed = tone_map_to_16bit(&[0.0; 8]);
        assert!(zeroed.iter().all(|b| *b == 0), "{zeroed:?}");
    }

    #[test]
    fn tone_mapping_ignores_non_finite_samples_when_finding_the_peak() {
        let data = vec![f32::NAN, f32::INFINITY, 2.0, 1.0];
        let mapped = tone_map_to_16bit(&data);
        let sample = |i: usize| u16::from_le_bytes([mapped[i * 2], mapped[i * 2 + 1]]);
        // The infinite NaN/inf samples must not become the divisor.
        assert_eq!(
            sample(2),
            u16::MAX,
            "the finite peak should map to full scale"
        );
    }

    #[test]
    fn sizes_account_for_pages_and_scale() {
        let mut i = info(TextureFormat::Argb8888, 4, 4);
        assert_eq!(i.raw_size_per_page().unwrap(), 64);
        i.pages = 3;
        assert_eq!(i.raw_size().unwrap(), 192);
        i.pages = 0;
        i.scale = 1;
        assert_eq!(i.storage_size().unwrap(), (2, 2));
        assert_eq!(i.raw_size_per_page().unwrap(), 16);
    }

    #[test]
    fn dxt1_solid_red_block() {
        let i = info(TextureFormat::Dxt1, 4, 4);
        // c0 = c1 = 0xF800 (red) with c0 <= c1, so index 0 is opaque red.
        let block = [0x00u8, 0xF8, 0x00, 0xF8, 0, 0, 0, 0];
        let (w, data) = rgba8(decode_pixels(&i, &block).unwrap());
        assert_eq!(w, 4);
        assert!(
            data.as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [255, 0, 0, 255]),
            "{data:?}"
        );
    }

    #[test]
    fn dxt1_transparent_fourth_colour() {
        let i = info(TextureFormat::Dxt1, 4, 4);
        // c0 = 0x001F (blue) and c1 = 0xF800 (red). c0 <= c1 selects the
        // "punch-through" mode where palette entry 3 is fully transparent.
        // 5-bit channels expand to 8 bits, so 31 becomes 255.
        let block = |indices: [u8; 4]| -> Vec<u8> {
            let mut b = Vec::with_capacity(8);
            b.extend_from_slice(&[0x1Fu8, 0x00, 0x00, 0xF8]);
            b.extend_from_slice(&indices);
            b
        };

        // Indices 0,1,2,3 packed two bits per texel, lowest texel in the low bits.
        let (_, data) = rgba8(decode_pixels(&i, &block([0x00, 0x00, 0x00, 0x00])).unwrap());
        assert!(
            data.as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0, 0, 255, 255]),
            "all index 0: {data:?}"
        );

        let (_, data) = rgba8(decode_pixels(&i, &block([0xFF, 0xFF, 0xFF, 0xFF])).unwrap());
        assert!(
            data.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 0]),
            "all index 3: {data:?}"
        );

        // 0 | 1<<2 | 2<<4 | 3<<6 == 0xE4 walks the whole palette across one row.
        let (_, data) = rgba8(decode_pixels(&i, &block([0xE4, 0x00, 0x00, 0x00])).unwrap());
        assert_eq!(&data[0..4], &[0, 0, 255, 255], "index 0 is c0");
        assert_eq!(&data[4..8], &[255, 0, 0, 255], "index 1 is c1");
        assert_eq!(&data[8..12], &[127, 0, 127, 255], "index 2 is the midpoint");
        assert_eq!(&data[12..16], &[0, 0, 0, 0], "index 3 is transparent");
    }

    #[test]
    fn dxt3_explicit_alpha() {
        let i = info(TextureFormat::Dxt3, 4, 4);
        let mut block = [0u8; 16];
        // Bytes 0..8 are explicit 4-bit alpha: all 0xF means fully opaque.
        block[0..8].copy_from_slice(&[0xFF; 8]);
        // Bytes 8..16 are the colour half: c0 = c1 = red, all indices 0.
        block[8] = 0x00;
        block[9] = 0xF8;
        block[10] = 0x00;
        block[11] = 0xF8;
        block[12..16].copy_from_slice(&[0, 0, 0, 0]);
        let (_, data) = rgba8(decode_pixels(&i, &block).unwrap());
        assert!(
            data.as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [255, 0, 0, 255]),
            "{data:?}"
        );
    }

    #[test]
    fn dxt3_transparent_alpha_nibble() {
        let i = info(TextureFormat::Dxt3, 4, 4);
        let mut block = [0u8; 16];
        // Byte 0 covers texels 0 and 1 (high nibble first), byte 1 covers 2 and 3.
        block[0] = 0x00; // texels 0 and 1 fully transparent
        block[1] = 0xFF; // texels 2 and 3 fully opaque
        block[8] = 0x00;
        block[9] = 0xF8;
        block[10] = 0x00;
        block[11] = 0xF8;
        let (_, data) = rgba8(decode_pixels(&i, &block).unwrap());
        assert_eq!(data[3], 0, "texel 0 alpha");
        assert_eq!(data[7], 0, "texel 1 alpha");
        assert_eq!(data[11], 255, "texel 2 alpha");
        assert_eq!(data[15], 255, "texel 3 alpha");
    }

    #[test]
    fn dxt5_alpha_table() {
        // a0 > a1 branch: a2..a6 are interpolated, a7 repeats a1.
        let t = build_alpha_table(255, 0);
        assert_eq!(t[0], 255);
        assert_eq!(t[1], 0);
        assert_eq!(t[2], 255);
        assert_eq!(t[6], 85);
        assert_eq!(t[7], 0);
        // a0 <= a1 branch: two steps of 1/5 then hard 0 and 255.
        let u = build_alpha_table(0, 255);
        assert_eq!(u[2], 51);
        assert_eq!(u[5], 204);
        assert_eq!(u[6], 0);
        assert_eq!(u[7], 255);
    }

    #[test]
    fn bc7_decodes_a_uniform_block() {
        // Mode 0 with anchor bits pinned: endpoint selection is exercised by the
        // conformance tests against a reference decoder, so this only asserts the
        // format is wired up rather than rejected.
        let i = info(TextureFormat::Bc7, 4, 4);
        let dec = decode_pixels(&i, &[0u8; 16]).unwrap();
        assert_eq!(dec.width(), 4);
        assert_eq!(dec.height(), 4);
        assert!(matches!(dec, Decoded::Rgba8 { .. }));
    }

    #[test]
    fn rgba32float_is_decoded_as_floats() {
        let i = info(TextureFormat::Rgba32Float, 1, 1);
        // Raw little-endian f32 per channel; `Rgba32Float` is not half-float.
        let mut block = Vec::new();
        for v in [1.0f32, -2.5, 0.5, 100.0] {
            block.extend_from_slice(&v.to_le_bytes());
        }
        match decode_pixels(&i, &block).unwrap() {
            Decoded::Rgba32F { data, .. } => assert_eq!(data, vec![1.0, -2.5, 0.5, 100.0]),
            other => panic!("expected Rgba32F, got {other:?}"),
        }
    }

    #[test]
    fn rgba32float_rejects_a_short_payload() {
        let i = info(TextureFormat::Rgba32Float, 2, 2);
        assert!(decode_pixels(&i, &[0u8; 15]).is_err());
    }

    #[test]
    fn decoded_to_rgba8_converts_all_variants() {
        let d8 = Decoded::Rgba8 {
            width: 1,
            height: 1,
            data: vec![10, 20, 30, 40],
        };
        assert_eq!(d8.to_rgba8(), (1, 1, vec![10, 20, 30, 40]));

        let d16 = Decoded::Rgba16 {
            width: 1,
            height: 1,
            // 4 channels * 2 bytes each (big-endian 16-bit)
            data: vec![0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0],
        };
        assert_eq!(d16.to_rgba8(), (1, 1, vec![0x12, 0x56, 0x9A, 0xDE]));

        let df = Decoded::Rgba32F {
            width: 1,
            height: 1,
            data: vec![0.0, 1.0, 0.5, 2.0],
        };
        // 0.0 -> 0, 1.0 -> 255, 0.5 -> 128, 2.0 (clamped) -> 255
        assert_eq!(df.to_rgba8(), (1, 1, vec![0, 255, 128, 255]));
    }

    #[test]
    fn chunk_stripping_uses_restarting_keystream() {
        // Build two chunks whose combined payload is a zlib stream.
        let payload = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let mut raw = Vec::new();
        for c in payload.chunks(4) {
            let mut chunk = c.to_vec();
            Keystream::new(KeyType::Gms).apply(&mut chunk, 0);
            raw.extend_from_slice(&(c.len() as i32).to_le_bytes());
            raw.extend_from_slice(&chunk);
        }
        assert_eq!(strip_chunked_encryption(raw, KeyType::Gms), payload);
    }

    #[test]
    fn inflate_handles_zlib_wrapper() {
        use flate2::write::ZlibEncoder;
        use std::io::Write;
        let mut e = ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(b"hello").unwrap();
        let z = e.finish().unwrap();
        assert_eq!(inflate(&z, 0, None).unwrap(), b"hello");
    }

    #[test]
    fn png_encoding_produces_signature() {
        let dec = Decoded::Rgba8 {
            width: 1,
            height: 1,
            data: vec![1, 2, 3, 4],
        };
        let bytes = encode_png(&dec).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
    }

    #[test]
    fn storage_size_rejects_oversized_canvas_dimensions() {
        let bad_info = PngInfo {
            width: 20000,
            height: 20000,
            data_len: 100,
            format: TextureFormat::Argb8888,
            scale: 0,
            pages: 1,
            unknown1: 0,
            offset: 0,
        };
        assert!(bad_info.storage_size().is_err());
    }
}
