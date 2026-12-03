//! High-performance pure-Rust animated GIF encoder with transparency support and palette quantization.

use crate::error::{RenderError, Result};

/// A single input frame for GIF encoding.
#[derive(Debug, Clone)]
pub struct GifFrame {
    pub width: u32,
    pub height: u32,
    pub rgba_pixels: Vec<u8>,
    /// Frame duration in milliseconds.
    pub delay_ms: u32,
}

impl GifFrame {
    pub fn new(width: u32, height: u32, rgba_pixels: Vec<u8>, delay_ms: u32) -> Self {
        Self {
            width,
            height,
            rgba_pixels,
            delay_ms: delay_ms.max(10), // GIF minimum resolution is ~10ms
        }
    }
}

/// GIF89a multi-frame animation encoder.
pub struct GifEncoder {
    width: u32,
    height: u32,
    repeat_count: u16, // 0 = infinite loop
}

impl GifEncoder {
    pub fn new(width: u32, height: u32, repeat_count: u16) -> Self {
        Self {
            width,
            height,
            repeat_count,
        }
    }

    /// Encode a sequence of frames into GIF89a bytes.
    pub fn encode(&self, frames: &[GifFrame]) -> Result<Vec<u8>> {
        if frames.is_empty() {
            return Err(RenderError::ExportError(
                "GIF encoder requires at least one frame".into(),
            ));
        }

        let mut output = Vec::new();

        // 1. Header "GIF89a"
        output.extend_from_slice(b"GIF89a");

        // 2. Logical Screen Descriptor
        output.extend_from_slice(&(self.width as u16).to_le_bytes());
        output.extend_from_slice(&(self.height as u16).to_le_bytes());
        // Packed byte: No global color table, 8 bits resolution, no sort, 0 size
        output.push(0x70);
        output.push(0x00); // Background color index
        output.push(0x00); // Pixel aspect ratio

        // 3. Netscape 2.0 Application Extension for looping
        output.push(0x21); // Extension Introducer
        output.push(0xFF); // Application Extension Label
        output.push(11); // Block Size
        output.extend_from_slice(b"NETSCAPE2.0");
        output.push(3); // Sub-block Length
        output.push(1); // Sub-block ID
        output.extend_from_slice(&self.repeat_count.to_le_bytes());
        output.push(0); // Block Terminator

        // 4. Frames
        for frame in frames {
            self.encode_frame(frame, &mut output)?;
        }

        // 5. Trailer
        output.push(0x3B);

        Ok(output)
    }

    fn encode_frame(&self, frame: &GifFrame, output: &mut Vec<u8>) -> Result<()> {
        let (palette, indexed_pixels, transparent_idx) = quantize_frame(&frame.rgba_pixels);

        // Graphic Control Extension
        output.push(0x21); // Extension Introducer
        output.push(0xF9); // Graphic Control Label
        output.push(0x04); // Block Size

        let delay_centisecs = ((frame.delay_ms + 5) / 10).max(1) as u16;
        let mut packed = 0x04; // Disposal method: 1 (do not dispose / restore to bg)
        if transparent_idx.is_some() {
            packed |= 0x01; // Transparent color flag
        }
        output.push(packed);
        output.extend_from_slice(&delay_centisecs.to_le_bytes());
        output.push(transparent_idx.unwrap_or(0));
        output.push(0x00); // Block Terminator

        // Image Descriptor
        output.push(0x2C); // Image Separator
        output.extend_from_slice(&0u16.to_le_bytes()); // Left
        output.extend_from_slice(&0u16.to_le_bytes()); // Top
        output.extend_from_slice(&(frame.width as u16).to_le_bytes());
        output.extend_from_slice(&(frame.height as u16).to_le_bytes());

        // Packed field: Local Color Table Flag (1), Interlace (0), Sort (0), Size of Table (256 entries = 7)
        output.push(0x87);

        // Local Color Table (256 * 3 bytes)
        for rgb in &palette {
            output.extend_from_slice(rgb);
        }

        // Image Data: LZW Minimum Code Size = 8
        output.push(0x08);
        encode_lzw(&indexed_pixels, 8, output);

        Ok(())
    }
}

/// Simple fast color quantizer generating up to 256 colors with transparency index.
fn quantize_frame(rgba: &[u8]) -> (Vec<[u8; 3]>, Vec<u8>, Option<u8>) {
    let mut palette: Vec<[u8; 3]> = Vec::with_capacity(256);
    let mut color_map: std::collections::HashMap<[u8; 3], u8> = std::collections::HashMap::new();

    // Index 0 reserved for transparency if any pixel is transparent
    palette.push([0, 0, 0]);
    let transparent_idx: Option<u8> = Some(0);

    let pixel_count = rgba.len() / 4;
    let mut indexed = Vec::with_capacity(pixel_count);

    for chunk in rgba.as_chunks::<4>().0 {
        let a = chunk[3];
        if a < 128 {
            indexed.push(0);
        } else {
            // Quantize 5 bits per channel (32 levels) to limit unique colors to ~32768
            let r = chunk[0] & 0xF8;
            let g = chunk[1] & 0xF8;
            let b = chunk[2] & 0xF8;
            let key = [r, g, b];

            if let Some(&idx) = color_map.get(&key) {
                indexed.push(idx);
            } else if palette.len() < 256 {
                let idx = palette.len() as u8;
                palette.push([chunk[0], chunk[1], chunk[2]]);
                color_map.insert(key, idx);
                indexed.push(idx);
            } else {
                // Find closest match in palette
                let mut best_idx = 1;
                let mut best_dist = u32::MAX;
                for (p_idx, color) in palette.iter().enumerate().skip(1) {
                    let dr = (color[0] as i32) - (chunk[0] as i32);
                    let dg = (color[1] as i32) - (chunk[1] as i32);
                    let db = (color[2] as i32) - (chunk[2] as i32);
                    let dist = (dr * dr + dg * dg + db * db) as u32;
                    if dist < best_dist {
                        best_dist = dist;
                        best_idx = p_idx as u8;
                    }
                }
                indexed.push(best_idx);
            }
        }
    }

    // Pad palette to 256 entries
    while palette.len() < 256 {
        palette.push([0, 0, 0]);
    }

    (palette, indexed, transparent_idx)
}

/// LZW encoder for GIF image data stream.
fn encode_lzw(data: &[u8], min_code_size: u8, output: &mut Vec<u8>) {
    let clear_code = 1 << min_code_size;
    let eoi_code = clear_code + 1;

    let mut code_size = min_code_size + 1;
    let mut next_code = eoi_code + 1;
    let max_code = 1 << code_size;

    let mut dict: std::collections::HashMap<(u16, u8), u16> = std::collections::HashMap::new();

    let mut bit_buf = 0u32;
    let mut bit_count = 0u8;
    let mut sub_block: Vec<u8> = Vec::with_capacity(255);

    let mut emit_code = |code: u16, bit_size: u8, sub: &mut Vec<u8>, out: &mut Vec<u8>| {
        bit_buf |= (code as u32) << bit_count;
        bit_count += bit_size;

        while bit_count >= 8 {
            sub.push((bit_buf & 0xFF) as u8);
            bit_buf >>= 8;
            bit_count -= 8;

            if sub.len() == 255 {
                out.push(255);
                out.extend_from_slice(sub);
                sub.clear();
            }
        }
    };

    // Emit initial Clear code
    emit_code(clear_code, code_size, &mut sub_block, output);

    if !data.is_empty() {
        let mut prefix = data[0] as u16;

        for &byte in &data[1..] {
            let key = (prefix, byte);
            if let Some(&code) = dict.get(&key) {
                prefix = code;
            } else {
                emit_code(prefix, code_size, &mut sub_block, output);

                if next_code < 4096 {
                    dict.insert(key, next_code);
                    next_code += 1;
                    if next_code > max_code && code_size < 12 {
                        code_size += 1;
                    }
                } else {
                    // Reset dictionary
                    emit_code(clear_code, code_size, &mut sub_block, output);
                    dict.clear();
                    code_size = min_code_size + 1;
                    next_code = eoi_code + 1;
                }

                prefix = byte as u16;
            }
        }

        emit_code(prefix, code_size, &mut sub_block, output);
    }

    // Emit End Of Information code
    emit_code(eoi_code, code_size, &mut sub_block, output);

    // Flush remaining bits
    if bit_count > 0 {
        sub_block.push((bit_buf & 0xFF) as u8);
    }

    if !sub_block.is_empty() {
        output.push(sub_block.len() as u8);
        output.extend_from_slice(&sub_block);
    }

    // Block Terminator
    output.push(0x00);
}
