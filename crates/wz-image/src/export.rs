//! Export helpers for WZ images, animations (APNG / GIF), and WZ XML trees.

use std::io::Write;
use std::sync::Arc;

use crc32fast::Hasher as Crc32;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use wz_core::image::{ImageValue, Node, PngRef, Vec2};
use wz_pool::ByteSource;

use crate::decoder::{decode_png_ref_to_rgba, encode_png_rgba8};

/// One RGBA8 frame in an animation sequence.
#[derive(Debug, Clone, Copy)]
pub struct AnimFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
    pub delay_ms: u32,
}

/// Delay used when a frame has none or `0`, as in WzComparerR2 `Frame.CreateFromNode`.
pub const DEFAULT_FRAME_DELAY_MS: u32 = 120;

/// The properties of `node` in WzComparerR2 order: Canvas mini properties first, then
/// ordinary children.
pub fn node_properties(node: &Node) -> Vec<&Node> {
    let mut out = Vec::new();
    if let Some(ImageValue::Png(p)) = &node.value {
        if let Some(sub) = &p.sub_property {
            out.extend(sub.children.iter());
        }
    }
    out.extend(node.object_children().iter());
    out
}

/// `Wz_Node.Nodes[name]`: the last property named `name`, ordinary children taking
/// precedence over Canvas mini properties.
pub fn node_property<'a>(node: &'a Node, name: &str) -> Option<&'a ImageValue> {
    node_properties(node)
        .into_iter()
        .rev()
        .filter(|c| c.name.as_ref() == name)
        .find_map(|c| c.value.as_ref())
}

fn value_i32(value: &ImageValue) -> Option<i32> {
    match value {
        ImageValue::Short(v) => Some(i32::from(*v)),
        ImageValue::Int(v) => Some(*v),
        ImageValue::Uint(v) => i32::try_from(*v).ok(),
        ImageValue::Long(v) => i32::try_from(*v).ok(),
        ImageValue::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// One decoded animation frame with its placement metadata.
#[derive(Debug, Clone)]
pub struct ExportFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub origin: Vec2,
    pub delay_ms: u32,
}

/// The node holding [`Node::first_canvas`]: `node` itself when it is a Canvas, otherwise the
/// first Canvas found in the same order.
pub fn first_canvas_node(node: &Node) -> Option<&Node> {
    if matches!(node.value, Some(ImageValue::Png(_))) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(first_canvas_node)
        .or_else(|| match &node.value {
            Some(ImageValue::Property(p)) => p.children.iter().find_map(first_canvas_node),
            _ => None,
        })
}

fn decode_frame(
    frame: &Node,
    pixels: &mut dyn FnMut(&Node, &PngRef) -> Option<Pixels>,
) -> Option<ExportFrame> {
    let canvas = first_canvas_node(frame)?;
    let Some(ImageValue::Png(png)) = &canvas.value else {
        return None;
    };
    let (width, height, rgba) = pixels(canvas, png)?;
    let mini = |name: &str| {
        png.sub_property.as_ref().and_then(|sub| {
            sub.children
                .iter()
                .rev()
                .filter(|c| c.name.as_ref() == name)
                .find_map(|c| c.value.as_ref())
        })
    };
    let prop = |name: &str| node_property(frame, name).or_else(|| mini(name));
    let origin = match prop("origin") {
        Some(ImageValue::Vector(v)) => *v,
        _ => Vec2::default(),
    };
    let delay_ms = match prop("delay").and_then(value_i32).map(i32::unsigned_abs) {
        Some(0) | None => DEFAULT_FRAME_DELAY_MS,
        Some(d) => d,
    };
    Some(ExportFrame {
        width,
        height,
        rgba,
        origin,
        delay_ms,
    })
}

/// Decoded pixels: width, height and RGBA8 bytes.
pub type Pixels = (u32, u32, Vec<u8>);

/// Decodes the numbered frames under `node` in numeric order. A node without numbered
/// frames yields its own first Canvas as a single frame.
pub fn collect_anim_frames(node: &Node, source: &Arc<dyn ByteSource>) -> Vec<ExportFrame> {
    collect_anim_frames_with(node, &mut |_, png| decode_png_ref_to_rgba(png, source).ok())
}

/// [`collect_anim_frames`] with the pixels supplied by `pixels(canvas_node, canvas)`.
///
/// `canvas_node` is the frame's first Canvas node ([`first_canvas_node`]) and `canvas` its
/// descriptor. Origin and delay are still read from the frame, so a caller that follows a
/// canvas link (`_inlink`/`_outlink`) to another node keeps the original frame's placement.
/// A frame whose pixels are `None` is skipped.
pub fn collect_anim_frames_with(
    node: &Node,
    pixels: &mut dyn FnMut(&Node, &PngRef) -> Option<Pixels>,
) -> Vec<ExportFrame> {
    let mut numbered: Vec<(u32, &Node)> = node
        .object_children()
        .iter()
        .filter_map(|c| c.name.parse::<u32>().ok().map(|n| (n, c)))
        .collect();
    numbered.sort_by_key(|(n, _)| *n);
    let frames: Vec<ExportFrame> = numbered
        .into_iter()
        .filter_map(|(_, frame)| decode_frame(frame, pixels))
        .collect();
    if frames.is_empty() {
        decode_frame(node, pixels).into_iter().collect()
    } else {
        frames
    }
}

/// Places every frame on one canvas so that all origins share the same anchor.
///
/// Returns the canvas size and one RGBA8 buffer per frame. The canvas is the union of the
/// origin-relative frame bounds, so no frame is clipped.
pub fn compose_anim_frames(frames: &[ExportFrame]) -> (u32, u32, Vec<Vec<u8>>) {
    let left = |f: &ExportFrame| -i64::from(f.origin.x);
    let top = |f: &ExportFrame| -i64::from(f.origin.y);
    let min_l = frames.iter().map(left).min().unwrap_or(0);
    let min_t = frames.iter().map(top).min().unwrap_or(0);
    let max_r = frames
        .iter()
        .map(|f| left(f) + i64::from(f.width))
        .max()
        .unwrap_or(1);
    let max_b = frames
        .iter()
        .map(|f| top(f) + i64::from(f.height))
        .max()
        .unwrap_or(1);
    let width = (max_r - min_l).max(1) as u32;
    let height = (max_b - min_t).max(1) as u32;
    let stride = width as usize * 4;
    let buffers = frames
        .iter()
        .map(|f| {
            let mut canvas = vec![0u8; stride * height as usize];
            let dx = (left(f) - min_l) as usize;
            let dy = (top(f) - min_t) as usize;
            let row = f.width as usize * 4;
            for y in 0..f.height as usize {
                let dst = (dy + y) * stride + dx * 4;
                canvas[dst..dst + row].copy_from_slice(&f.rgba[y * row..(y + 1) * row]);
            }
            canvas
        })
        .collect();
    (width, height, buffers)
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc = Crc32::new();
    crc.update(chunk_type);
    crc.update(data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
}

fn compress_rgba_scanlines(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "image dimensions overflow".to_string())?;
    if rgba.len() != expected {
        return Err(format!(
            "RGBA length mismatch: expected {expected}, got {}",
            rgba.len()
        ));
    }
    let stride = width as usize * 4;
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    for y in 0..height as usize {
        enc.write_all(&[0u8]).map_err(|e| e.to_string())?;
        let row = &rgba[y * stride..(y + 1) * stride];
        enc.write_all(row).map_err(|e| e.to_string())?;
    }
    enc.finish().map_err(|e| e.to_string())
}

/// Encodes an animation as an APNG byte stream (`num_plays = 0` means infinite loop).
pub fn encode_apng_rgba8(
    width: u32,
    height: u32,
    frames: &[AnimFrame<'_>],
    num_plays: u32,
) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("cannot encode APNG with 0 frames".into());
    }
    if width == 0 || height == 0 {
        return Err("APNG dimensions must be non-zero".into());
    }
    if frames.len() == 1 && frames[0].width == width && frames[0].height == height {
        return Ok(encode_png_rgba8(width, height, frames[0].rgba));
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    push_png_chunk(&mut out, b"IHDR", &ihdr);

    let mut actl = Vec::with_capacity(8);
    actl.extend_from_slice(&(frames.len() as u32).to_be_bytes());
    actl.extend_from_slice(&num_plays.to_be_bytes());
    push_png_chunk(&mut out, b"acTL", &actl);

    let mut seq = 0u32;
    for (idx, frame) in frames.iter().enumerate() {
        if frame.width == 0 || frame.height == 0 || frame.width > width || frame.height > height {
            return Err(format!(
                "invalid frame {idx} dimensions {}x{} for canvas {}x{}",
                frame.width, frame.height, width, height
            ));
        }
        let delay_num = frame.delay_ms.clamp(1, u16::MAX as u32) as u16;
        let delay_den = 1000u16;

        let mut fctl = Vec::with_capacity(26);
        fctl.extend_from_slice(&seq.to_be_bytes());
        seq += 1;
        fctl.extend_from_slice(&frame.width.to_be_bytes());
        fctl.extend_from_slice(&frame.height.to_be_bytes());
        fctl.extend_from_slice(&0u32.to_be_bytes()); // x_offset
        fctl.extend_from_slice(&0u32.to_be_bytes()); // y_offset
        fctl.extend_from_slice(&delay_num.to_be_bytes());
        fctl.extend_from_slice(&delay_den.to_be_bytes());
        fctl.push(1); // dispose_op: APNG_DISPOSE_OP_BACKGROUND
        fctl.push(0); // blend_op: APNG_BLEND_OP_SOURCE
        push_png_chunk(&mut out, b"fcTL", &fctl);

        let zlib = compress_rgba_scanlines(frame.width, frame.height, frame.rgba)?;
        if idx == 0 {
            push_png_chunk(&mut out, b"IDAT", &zlib);
        } else {
            let mut fdat = Vec::with_capacity(4 + zlib.len());
            fdat.extend_from_slice(&seq.to_be_bytes());
            seq += 1;
            fdat.extend_from_slice(&zlib);
            push_png_chunk(&mut out, b"fdAT", &fdat);
        }
    }

    push_png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// Builds a fixed 256-entry RGB global palette (6x6x6 color cube + 39 grays + slot 255 transparent).
fn build_gif_palette() -> [u8; 256 * 3] {
    let mut pal = [0u8; 256 * 3];
    let mut idx = 0usize;
    for r in 0..6u8 {
        for g in 0..6u8 {
            for b in 0..6u8 {
                pal[idx * 3] = r * 51;
                pal[idx * 3 + 1] = g * 51;
                pal[idx * 3 + 2] = b * 51;
                idx += 1;
            }
        }
    }
    for i in 0..39u8 {
        let v = ((i as u32 * 255) / 38) as u8;
        pal[idx * 3] = v;
        pal[idx * 3 + 1] = v;
        pal[idx * 3 + 2] = v;
        idx += 1;
    }
    pal
}

#[inline]
fn quantize_rgba_to_gif_index(r: u8, g: u8, b: u8, a: u8) -> u8 {
    if a < 128 {
        return 255;
    }
    let rq = ((r as u16 * 5 + 127) / 255) as u8;
    let gq = ((g as u16 * 5 + 127) / 255) as u8;
    let bq = ((b as u16 * 5 + 127) / 255) as u8;
    rq * 36 + gq * 6 + bq
}

struct LzwBitWriter {
    bytes: Vec<u8>,
    acc: u32,
    bits: u8,
}

impl LzwBitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            acc: 0,
            bits: 0,
        }
    }

    fn write_code(&mut self, code: u16, width: u8) {
        self.acc |= (code as u32) << self.bits;
        self.bits += width;
        while self.bits >= 8 {
            self.bytes.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.bytes.push((self.acc & 0xFF) as u8);
        }
        self.bytes
    }
}

pub(crate) fn lzw_encode_indices(indices: &[u8]) -> Vec<u8> {
    const MIN_CODE_SIZE: u8 = 8;
    const CLEAR: u16 = 256;
    const EOI: u16 = 257;

    let mut bw = LzwBitWriter::new();
    let mut code_size = MIN_CODE_SIZE + 1;
    let mut next_code: u16 = 258;
    // Flat open-addressed table: (prev_code << 8) | byte -> code
    let mut table = vec![u16::MAX; 4096 * 256];

    bw.write_code(CLEAR, code_size);
    if indices.is_empty() {
        bw.write_code(EOI, code_size);
        return bw.finish();
    }

    let mut prefix = indices[0] as u16;
    for &b in &indices[1..] {
        let key = ((prefix as usize) << 8) | (b as usize);
        let found = table[key];
        if found != u16::MAX {
            prefix = found;
        } else {
            bw.write_code(prefix, code_size);
            if next_code < 4096 {
                table[key] = next_code;
                next_code += 1;
                if next_code > (1u16 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            } else {
                bw.write_code(CLEAR, code_size);
                table.fill(u16::MAX);
                code_size = MIN_CODE_SIZE + 1;
                next_code = 258;
            }
            prefix = b as u16;
        }
    }
    bw.write_code(prefix, code_size);
    bw.write_code(EOI, code_size);
    bw.finish()
}

/// Encodes an animation as a GIF89a byte stream (`loop_count = 0` means infinite loop).
pub fn encode_gif_rgba8(
    width: u32,
    height: u32,
    frames: &[AnimFrame<'_>],
    loop_count: u16,
) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("cannot encode GIF with 0 frames".into());
    }
    if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err(format!("invalid GIF dimensions {width}x{height}"));
    }

    let w16 = width as u16;
    let h16 = height as u16;
    let palette = build_gif_palette();

    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&w16.to_le_bytes());
    out.extend_from_slice(&h16.to_le_bytes());
    out.push(0xF7); // Global Color Table flag=1, color res=7, sort=0, size=7 (256 entries)
    out.push(255); // background color index (transparent)
    out.push(0); // pixel aspect ratio
    out.extend_from_slice(&palette);

    // Netscape 2.0 Application Extension for looping
    out.extend_from_slice(&[0x21, 0xFF, 0x0B]);
    out.extend_from_slice(b"NETSCAPE2.0");
    out.extend_from_slice(&[0x03, 0x01]);
    out.extend_from_slice(&loop_count.to_le_bytes());
    out.push(0x00);

    for (idx, frame) in frames.iter().enumerate() {
        let expected = (frame.width as usize)
            .checked_mul(frame.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| "frame dimensions overflow".to_string())?;
        if frame.rgba.len() != expected
            || frame.width == 0
            || frame.height == 0
            || frame.width > width
            || frame.height > height
        {
            return Err(format!(
                "invalid GIF frame {idx} ({}x{}, {} bytes)",
                frame.width,
                frame.height,
                frame.rgba.len()
            ));
        }

        let delay_cs = ((frame.delay_ms + 5) / 10).clamp(1, u16::MAX as u32) as u16;
        // Graphic Control Extension
        out.extend_from_slice(&[0x21, 0xF9, 0x04]);
        out.push(0x09); // disposal=2 (restore to background), transparent color flag=1
        out.extend_from_slice(&delay_cs.to_le_bytes());
        out.push(255); // transparent color index
        out.push(0x00);

        // Image Descriptor
        out.push(0x2C);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(frame.width as u16).to_le_bytes());
        out.extend_from_slice(&(frame.height as u16).to_le_bytes());
        out.push(0x00); // no local color table

        let mut indices = Vec::with_capacity((frame.width * frame.height) as usize);
        for px in frame.rgba.as_chunks::<4>().0 {
            indices.push(quantize_rgba_to_gif_index(px[0], px[1], px[2], px[3]));
        }
        let lzw = lzw_encode_indices(&indices);
        out.push(8); // LZW minimum code size
        for chunk in lzw.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0x00);
    }

    out.push(0x3B); // GIF Trailer
    Ok(out)
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn encode_base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn write_xml_node(
    node: &Node,
    source: Option<&Arc<dyn ByteSource>>,
    indent: usize,
    out: &mut String,
) {
    let pad = "  ".repeat(indent);
    let name = xml_escape(&node.name);

    let (tag, attrs, children): (&str, String, &[Node]) = match &node.value {
        None => ("dir", format!("name=\"{name}\""), &node.children),
        Some(ImageValue::Property(p)) => ("dir", format!("name=\"{name}\""), &p.children),
        Some(ImageValue::Null) => ("null", format!("name=\"{name}\""), &node.children),
        Some(ImageValue::Short(v)) => (
            "int16",
            format!("name=\"{name}\" value=\"{v}\""),
            &node.children,
        ),
        Some(ImageValue::Int(v)) => (
            "int32",
            format!("name=\"{name}\" value=\"{v}\""),
            &node.children,
        ),
        Some(ImageValue::Uint(v)) => (
            "int32",
            format!("name=\"{name}\" value=\"{v}\""),
            &node.children,
        ),
        Some(ImageValue::Long(v)) => (
            "int64",
            format!("name=\"{name}\" value=\"{v}\""),
            &node.children,
        ),
        Some(ImageValue::Float(v)) => (
            "single",
            format!("name=\"{name}\" value=\"{v}\""),
            &node.children,
        ),
        Some(ImageValue::Double(v)) => (
            "double",
            format!("name=\"{name}\" value=\"{v}\""),
            &node.children,
        ),
        Some(ImageValue::Bool(v)) => (
            "int32",
            format!("name=\"{name}\" value=\"{}\"", if *v { 1 } else { 0 }),
            &node.children,
        ),
        Some(ImageValue::Str(s)) => (
            "string",
            format!("name=\"{name}\" value=\"{}\"", xml_escape(s)),
            &node.children,
        ),
        Some(ImageValue::Vector(v)) => (
            "vector",
            format!("name=\"{name}\" x=\"{}\" y=\"{}\"", v.x, v.y),
            &node.children,
        ),
        Some(ImageValue::Uol(u)) => (
            "uol",
            format!("name=\"{name}\" value=\"{}\"", xml_escape(u)),
            &node.children,
        ),
        Some(ImageValue::Png(p)) => {
            let mut extra = String::new();
            if let Some(src) = source {
                if let Ok((w, h, rgba)) = decode_png_ref_to_rgba(p, src) {
                    let png = encode_png_rgba8(w, h, &rgba);
                    extra = format!(" basedata=\"{}\"", encode_base64(&png));
                }
            }
            (
                "canvas",
                format!(
                    "name=\"{name}\" width=\"{}\" height=\"{}\"{extra}",
                    p.width, p.height
                ),
                &node.children,
            )
        }
        Some(ImageValue::Sound(s)) => (
            "sound",
            format!(
                "name=\"{name}\" length=\"{}\" ms=\"{}\"",
                s.data_len, s.duration
            ),
            &node.children,
        ),
        Some(ImageValue::RawData(r)) => (
            "rawdata",
            format!("name=\"{name}\" length=\"{}\"", r.len),
            &node.children,
        ),
        Some(ImageValue::Video(v)) => (
            "video",
            format!("name=\"{name}\" length=\"{}\"", v.len),
            &node.children,
        ),
        Some(ImageValue::Convex(_)) => ("convex", format!("name=\"{name}\""), &node.children),
    };

    // A Canvas keeps `origin`, `delay` and links as mini properties; WzComparerR2
    // serializes them as the canvas's first children.
    let mut children: Vec<&Node> = children.iter().collect();
    if let Some(ImageValue::Png(p)) = &node.value {
        if let Some(sub) = &p.sub_property {
            children.splice(0..0, sub.children.iter());
        }
    }

    if children.is_empty() {
        out.push_str(&format!("{pad}<{tag} {attrs} />\n"));
    } else {
        out.push_str(&format!("{pad}<{tag} {attrs}>\n"));
        for ch in children {
            write_xml_node(ch, source, indent + 1, out);
        }
        out.push_str(&format!("{pad}</{tag}>\n"));
    }
}

/// Serializes a WZ `Node` tree into WzComparerR2-compatible XML.
pub fn export_node_to_xml(node: &Node, source: Option<&Arc<dyn ByteSource>>) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n");
    write_xml_node(node, source, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wz_core::image::Vec2;

    #[test]
    fn encodes_apng_with_actl_fctl_fdat() {
        let f1 = vec![
            255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let f2 = vec![
            0u8, 0, 255, 255, 255, 0, 0, 255, 255, 255, 0, 255, 0, 0, 0, 0,
        ];
        let frames = [
            AnimFrame {
                width: 2,
                height: 2,
                rgba: &f1,
                delay_ms: 120,
            },
            AnimFrame {
                width: 2,
                height: 2,
                rgba: &f2,
                delay_ms: 180,
            },
        ];
        let bytes = encode_apng_rgba8(2, 2, &frames, 0).expect("apng");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(bytes.windows(4).any(|w| w == b"acTL"));
        assert!(bytes.windows(4).any(|w| w == b"fcTL"));
        assert!(bytes.windows(4).any(|w| w == b"IDAT"));
        assert!(bytes.windows(4).any(|w| w == b"fdAT"));
        assert!(bytes.windows(4).any(|w| w == b"IEND"));
    }

    #[test]
    fn encodes_gif89a_with_netscape_loop() {
        let f1 = vec![255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0];
        let f2 = vec![
            0u8, 0, 0, 0, 255, 255, 255, 255, 0, 0, 255, 255, 255, 0, 0, 255,
        ];
        let frames = [
            AnimFrame {
                width: 2,
                height: 2,
                rgba: &f1,
                delay_ms: 100,
            },
            AnimFrame {
                width: 2,
                height: 2,
                rgba: &f2,
                delay_ms: 150,
            },
        ];
        let bytes = encode_gif_rgba8(2, 2, &frames, 0).expect("gif");
        assert!(bytes.starts_with(b"GIF89a"));
        assert!(bytes.windows(11).any(|w| w == b"NETSCAPE2.0"));
        assert_eq!(bytes.last(), Some(&0x3B));
    }

    #[test]
    fn exports_node_to_xml_with_escaped_attrs() {
        let root = Node {
            name: Arc::from("0100000.img"),
            value: None,
            children: vec![Node {
                name: Arc::from("info"),
                value: None,
                children: vec![
                    Node {
                        name: Arc::from("level"),
                        value: Some(ImageValue::Int(10)),
                        children: vec![],
                    },
                    Node {
                        name: Arc::from("tag"),
                        value: Some(ImageValue::Str(Arc::from("A&B<1>"))),
                        children: vec![],
                    },
                    Node {
                        name: Arc::from("origin"),
                        value: Some(ImageValue::Vector(Vec2 { x: 12, y: -34 })),
                        children: vec![],
                    },
                ],
            }],
        };
        let xml = export_node_to_xml(&root, None);
        assert!(xml.contains("<dir name=\"0100000.img\">"));
        assert!(xml.contains("<int32 name=\"level\" value=\"10\" />"));
        assert!(xml.contains("<string name=\"tag\" value=\"A&amp;B&lt;1&gt;\" />"));
        assert!(xml.contains("<vector name=\"origin\" x=\"12\" y=\"-34\" />"));
        assert!(xml.contains("</dir>"));
    }
    fn leaf(name: &str, value: ImageValue) -> Node {
        Node {
            name: Arc::from(name),
            value: Some(value),
            children: vec![],
        }
    }

    fn canvas(name: &str, mini: Vec<Node>, children: Vec<Node>) -> Node {
        Node {
            name: Arc::from(name),
            value: Some(ImageValue::Png(wz_core::image::PngRef {
                width: 2,
                height: 1,
                format: 2,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 0,
                offset: 0,
                sub_property: Some(Arc::new(Node {
                    name: Arc::from(""),
                    value: None,
                    children: mini,
                })),
            })),
            children,
        }
    }

    #[test]
    fn node_property_reads_canvas_mini_properties() {
        let node = canvas(
            "0",
            vec![
                leaf("delay", ImageValue::Int(90)),
                leaf("origin", ImageValue::Vector(Vec2 { x: 3, y: 4 })),
            ],
            vec![],
        );
        assert_eq!(node_property(&node, "delay"), Some(&ImageValue::Int(90)));
        assert_eq!(
            node_property(&node, "origin"),
            Some(&ImageValue::Vector(Vec2 { x: 3, y: 4 }))
        );
        assert_eq!(node_property(&node, "z"), None);
    }

    #[test]
    fn node_property_prefers_ordinary_children_over_mini() {
        let node = canvas(
            "0",
            vec![leaf("delay", ImageValue::Int(90))],
            vec![leaf("delay", ImageValue::Int(150))],
        );
        assert_eq!(node_property(&node, "delay"), Some(&ImageValue::Int(150)));
    }

    #[test]
    fn compose_aligns_frames_on_their_origins() {
        // Same size, different origins: the second frame sits one pixel to the right.
        let a = ExportFrame {
            width: 1,
            height: 1,
            rgba: vec![255, 0, 0, 255],
            origin: Vec2 { x: 1, y: 0 },
            delay_ms: 100,
        };
        let b = ExportFrame {
            width: 1,
            height: 1,
            rgba: vec![0, 255, 0, 255],
            origin: Vec2 { x: 0, y: 0 },
            delay_ms: 100,
        };
        let (w, h, out) = compose_anim_frames(&[a, b]);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out[0], vec![255, 0, 0, 255, 0, 0, 0, 0]);
        assert_eq!(out[1], vec![0, 0, 0, 0, 0, 255, 0, 255]);
    }

    #[test]
    fn compose_covers_union_of_frame_bounds() {
        let a = ExportFrame {
            width: 2,
            height: 2,
            rgba: vec![1; 16],
            origin: Vec2 { x: 0, y: 0 },
            delay_ms: 100,
        };
        let b = ExportFrame {
            width: 2,
            height: 2,
            rgba: vec![2; 16],
            origin: Vec2 { x: 1, y: 1 },
            delay_ms: 100,
        };
        let (w, h, out) = compose_anim_frames(&[a, b]);
        assert_eq!((w, h), (3, 3));
        assert!(out.iter().all(|buf| buf.len() == 3 * 3 * 4));
    }

    #[test]
    fn xml_export_keeps_canvas_mini_properties() {
        let node = canvas(
            "0",
            vec![
                leaf("origin", ImageValue::Vector(Vec2 { x: 5, y: 6 })),
                leaf("delay", ImageValue::Int(120)),
            ],
            vec![leaf("z", ImageValue::Int(1))],
        );
        let xml = export_node_to_xml(&node, None);
        let origin = xml
            .find("<vector name=\"origin\" x=\"5\" y=\"6\" />")
            .unwrap();
        let delay = xml.find("<int32 name=\"delay\" value=\"120\" />").unwrap();
        let z = xml.find("<int32 name=\"z\" value=\"1\" />").unwrap();
        assert!(origin < delay && delay < z);
        assert!(xml.contains("</canvas>"));
    }
}
