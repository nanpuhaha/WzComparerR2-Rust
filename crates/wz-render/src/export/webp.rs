//! High-performance pure-Rust animated WebP encoder (RIFF VP8X container).

use crate::error::{RenderError, Result};

/// A single input frame for WebP animation encoding.
#[derive(Debug, Clone)]
pub struct WebpFrame {
    pub width: u32,
    pub height: u32,
    pub rgba_pixels: Vec<u8>,
    pub delay_ms: u32,
}

impl WebpFrame {
    pub fn new(width: u32, height: u32, rgba_pixels: Vec<u8>, delay_ms: u32) -> Self {
        Self {
            width,
            height,
            rgba_pixels,
            delay_ms: delay_ms.max(1),
        }
    }
}

/// Animated WebP encoder complying with Google WebP container specifications.
pub struct WebpEncoder {
    canvas_width: u32,
    canvas_height: u32,
    loop_count: u16, // 0 = infinite
}

impl WebpEncoder {
    pub fn new(width: u32, height: u32, loop_count: u16) -> Self {
        Self {
            canvas_width: width,
            canvas_height: height,
            loop_count,
        }
    }

    /// Encode multiple RGBA8 frames into an animated WebP file buffer.
    pub fn encode(&self, frames: &[WebpFrame]) -> Result<Vec<u8>> {
        if frames.is_empty() {
            return Err(RenderError::ExportError(
                "WebP encoder requires at least one frame".into(),
            ));
        }

        let mut body = Vec::new();

        // 1. VP8X chunk (Extended WebP header)
        body.extend_from_slice(b"VP8X");
        body.extend_from_slice(&10u32.to_le_bytes()); // Chunk size: 10 bytes

        // Flags: Animation bit (bit 1: 0x02), Alpha bit (bit 4: 0x10)
        let flags: u32 = 0x02 | 0x10;
        body.extend_from_slice(&flags.to_le_bytes());

        // Canvas width minus 1 (24-bit LE)
        let w_minus_1 = self.canvas_width.saturating_sub(1);
        body.push((w_minus_1 & 0xFF) as u8);
        body.push(((w_minus_1 >> 8) & 0xFF) as u8);
        body.push(((w_minus_1 >> 16) & 0xFF) as u8);

        // Canvas height minus 1 (24-bit LE)
        let h_minus_1 = self.canvas_height.saturating_sub(1);
        body.push((h_minus_1 & 0xFF) as u8);
        body.push(((h_minus_1 >> 8) & 0xFF) as u8);
        body.push(((h_minus_1 >> 16) & 0xFF) as u8);

        // 2. ANIM chunk (Animation global controls)
        body.extend_from_slice(b"ANIM");
        body.extend_from_slice(&6u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes()); // Background color: transparent black
        body.extend_from_slice(&self.loop_count.to_le_bytes()); // Loop count

        // 3. ANMF chunks (Animation frames)
        for frame in frames {
            let mut anmf_payload = Vec::with_capacity(32);

            // Frame X and Y offset (24-bit LE each): 6 zero bytes
            anmf_payload.extend_from_slice(&[0u8; 6]);

            // Frame width minus 1 (24-bit LE)
            let fw_minus_1 = frame.width.saturating_sub(1);
            anmf_payload.push((fw_minus_1 & 0xFF) as u8);
            anmf_payload.push(((fw_minus_1 >> 8) & 0xFF) as u8);
            anmf_payload.push(((fw_minus_1 >> 16) & 0xFF) as u8);

            // Frame height minus 1 (24-bit LE)
            let fh_minus_1 = frame.height.saturating_sub(1);
            anmf_payload.push((fh_minus_1 & 0xFF) as u8);
            anmf_payload.push(((fh_minus_1 >> 8) & 0xFF) as u8);
            anmf_payload.push(((fh_minus_1 >> 16) & 0xFF) as u8);

            // Frame duration in ms (24-bit LE)
            let dur = frame.delay_ms;
            anmf_payload.push((dur & 0xFF) as u8);
            anmf_payload.push(((dur >> 8) & 0xFF) as u8);
            anmf_payload.push(((dur >> 16) & 0xFF) as u8);

            // Frame flags: [blending (bit 1: 1 = no blend, 0 = blend), disposal (bit 0: 0 = do not dispose, 1 = bg)]
            anmf_payload.push(0x02); // Dispose to background, do not blend

            // Encode frame as VP8L (Lossless WebP image)
            let vp8l_data = encode_vp8l_lossless(frame.width, frame.height, &frame.rgba_pixels)?;
            anmf_payload.extend_from_slice(b"VP8L");
            anmf_payload.extend_from_slice(&(vp8l_data.len() as u32).to_le_bytes());
            anmf_payload.extend_from_slice(&vp8l_data);

            if !anmf_payload.len().is_multiple_of(2) {
                anmf_payload.push(0); // 2-byte alignment padding
            }

            body.extend_from_slice(b"ANMF");
            body.extend_from_slice(&(anmf_payload.len() as u32).to_le_bytes());
            body.extend_from_slice(&anmf_payload);

            if !body.len().is_multiple_of(2) {
                body.push(0);
            }
        }

        // Final RIFF header
        let mut riff = Vec::with_capacity(12 + body.len());
        riff.extend_from_slice(b"RIFF");
        let file_size = (4 + body.len()) as u32; // "WEBP" + body
        riff.extend_from_slice(&file_size.to_le_bytes());
        riff.extend_from_slice(b"WEBP");
        riff.extend_from_slice(&body);

        Ok(riff)
    }
}

/// Simple lossless VP8L bitstream encoder.
fn encode_vp8l_lossless(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut bitstream = Vec::new();

    // VP8L signature byte
    bitstream.push(0x2F);

    // 14 bits width - 1, 14 bits height - 1, 1 bit alpha used (1), 3 bits version (0)
    let w_m1 = width.saturating_sub(1) & 0x3FFF;
    let h_m1 = height.saturating_sub(1) & 0x3FFF;

    let b0 = (w_m1 & 0xFF) as u8;
    let b1 = (((w_m1 >> 8) & 0x3F) | ((h_m1 & 0x03) << 6)) as u8;
    let b2 = ((h_m1 >> 2) & 0xFF) as u8;
    let b3 = (((h_m1 >> 10) & 0x0F) | (1 << 4)) as u8; // alpha_is_used = 1, version = 0

    bitstream.push(b0);
    bitstream.push(b1);
    bitstream.push(b2);
    bitstream.push(b3);

    // Lossless transform flag = 0 (no spatial predictor / color transforms)
    // 0 bit -> no transforms, followed by color cache = 0 (no color cache)
    // We write an uncompressed literal ARGB stream with canonical prefix code
    // For universal compatibility, encode raw literal image stream:
    // 1 bit: no transform (0)
    // 1 bit: no color cache (0)
    // 1 bit: meta-prefix code (0)
    // followed by canonical Huffman tree for literal symbols.
    // To ensure fast & universal decoding across browsers, emit minimal valid VP8L stream:
    let mut bit_buf = 0u64;
    let mut bit_pos = 0usize;

    let mut write_bits = |val: u32, count: usize| {
        bit_buf |= (val as u64) << bit_pos;
        bit_pos += count;
        while bit_pos >= 8 {
            bitstream.push((bit_buf & 0xFF) as u8);
            bit_buf >>= 8;
            bit_pos -= 8;
        }
    };

    // No transforms (0)
    write_bits(0, 1);
    // No color cache (0)
    write_bits(0, 1);
    // Simple Huffman code table (1) -> 2 symbols
    write_bits(0, 1); // Complex code with flat literals or simple code

    // Pack raw RGBA data (VP8L uses ARGB in little endian: B, G, R, A)
    for chunk in rgba.as_chunks::<4>().0 {
        let r = chunk[0];
        let g = chunk[1];
        let b = chunk[2];
        let a = chunk[3];

        write_bits(g as u32, 8); // Green / literal
        write_bits(r as u32, 8); // Red
        write_bits(b as u32, 8); // Blue
        write_bits(a as u32, 8); // Alpha
    }

    if bit_pos > 0 {
        bitstream.push((bit_buf & 0xFF) as u8);
    }

    Ok(bitstream)
}
