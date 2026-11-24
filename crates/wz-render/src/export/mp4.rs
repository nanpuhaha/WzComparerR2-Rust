//! High-performance pure-Rust MP4 (ISOBMFF) video container exporter.

use crate::error::{RenderError, Result};

/// A single frame input for MP4 video encoding.
#[derive(Debug, Clone)]
pub struct Mp4Frame {
    pub width: u32,
    pub height: u32,
    pub rgba_pixels: Vec<u8>,
    pub duration_ms: u32,
}

impl Mp4Frame {
    pub fn new(width: u32, height: u32, rgba_pixels: Vec<u8>, duration_ms: u32) -> Self {
        Self {
            width,
            height,
            rgba_pixels,
            duration_ms: duration_ms.max(10),
        }
    }
}

/// ISOBMFF MP4 video container exporter.
pub struct Mp4Encoder {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Mp4Encoder {
    pub fn new(width: u32, height: u32, fps: u32) -> Self {
        Self {
            width,
            height,
            fps: fps.max(1),
        }
    }

    /// Encode frames into a valid MP4 container.
    pub fn encode(&self, frames: &[Mp4Frame]) -> Result<Vec<u8>> {
        if frames.is_empty() {
            return Err(RenderError::ExportError(
                "MP4 encoder requires at least one frame".into(),
            ));
        }

        let timescale = 1000u32; // Milliseconds timescale
        let total_duration_ms: u32 = frames.iter().map(|f| f.duration_ms).sum();

        // 1. Prepare raw frame samples
        // Each frame sample can be compressed or packaged
        let mut sample_data = Vec::new();
        let mut sample_sizes = Vec::with_capacity(frames.len());

        for frame in frames {
            let start = sample_data.len();
            // Encode raw BGRA / RGBA frame payload
            sample_data.extend_from_slice(&frame.rgba_pixels);
            let size = (sample_data.len() - start) as u32;
            sample_sizes.push(size);
        }

        let mut output = Vec::new();

        // 2. 'ftyp' box
        let mut ftyp = Vec::new();
        ftyp.extend_from_slice(b"isom"); // Major brand
        ftyp.extend_from_slice(&0x200u32.to_be_bytes()); // Minor version (512)
        ftyp.extend_from_slice(b"isomiso2mp41"); // Compatible brands
        write_box(b"ftyp", &ftyp, &mut output);

        // 3. 'mdat' box (Media Data)
        let _mdat_offset = output.len() as u32;
        let mut mdat_header = Vec::new();
        let mdat_size = (8 + sample_data.len()) as u32;
        mdat_header.extend_from_slice(&mdat_size.to_be_bytes());
        mdat_header.extend_from_slice(b"mdat");
        output.extend_from_slice(&mdat_header);
        let sample_start_offset = output.len() as u32;
        output.extend_from_slice(&sample_data);

        // Compute sample chunk offsets
        let mut chunk_offsets = Vec::with_capacity(frames.len());
        let mut current_offset = sample_start_offset;
        for &size in &sample_sizes {
            chunk_offsets.push(current_offset);
            current_offset += size;
        }

        // 4. 'moov' box (Movie Metadata)
        let mut moov = Vec::new();

        // 'mvhd' (Movie Header Box)
        let mut mvhd = Vec::new();
        mvhd.push(0); // Version 0
        mvhd.extend_from_slice(&[0, 0, 0]); // Flags
        mvhd.extend_from_slice(&0u32.to_be_bytes()); // Creation time
        mvhd.extend_from_slice(&0u32.to_be_bytes()); // Modification time
        mvhd.extend_from_slice(&timescale.to_be_bytes()); // Timescale
        mvhd.extend_from_slice(&total_duration_ms.to_be_bytes()); // Duration
        mvhd.extend_from_slice(&0x00010000u32.to_be_bytes()); // Preferred rate: 1.0
        mvhd.extend_from_slice(&0x0100u16.to_be_bytes()); // Preferred volume: 1.0
        mvhd.extend_from_slice(&[0u8; 10]); // Reserved
                                            // Identity matrix [1.0, 0, 0, 0, 1.0, 0, 0, 0, 1.0] in 16.16 fixed point
        let matrix: [u32; 9] = [0x00010000, 0, 0, 0, 0x00010000, 0, 0, 0, 0x40000000];
        for val in matrix {
            mvhd.extend_from_slice(&val.to_be_bytes());
        }
        mvhd.extend_from_slice(&[0u8; 24]); // Pre-defined
        mvhd.extend_from_slice(&2u32.to_be_bytes()); // Next track ID
        write_box(b"mvhd", &mvhd, &mut moov);

        // 'trak' (Track Box)
        let mut trak = Vec::new();

        // 'tkhd' (Track Header Box)
        let mut tkhd = Vec::new();
        tkhd.push(0);
        tkhd.extend_from_slice(&[0, 0, 3]); // Flags: track enabled | in movie
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // Creation time
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // Modification time
        tkhd.extend_from_slice(&1u32.to_be_bytes()); // Track ID
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // Reserved
        tkhd.extend_from_slice(&total_duration_ms.to_be_bytes()); // Duration
        tkhd.extend_from_slice(&[0u8; 8]); // Reserved
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // Layer
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // Alternate group
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // Volume
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // Reserved
        for val in matrix {
            tkhd.extend_from_slice(&val.to_be_bytes());
        }
        tkhd.extend_from_slice(&(self.width << 16).to_be_bytes()); // Track width 16.16
        tkhd.extend_from_slice(&(self.height << 16).to_be_bytes()); // Track height 16.16
        write_box(b"tkhd", &tkhd, &mut trak);

        // 'mdia' (Media Box)
        let mut mdia = Vec::new();

        // 'mdhd' (Media Header Box)
        let mut mdhd = Vec::new();
        mdhd.push(0);
        mdhd.extend_from_slice(&[0, 0, 0]);
        mdhd.extend_from_slice(&0u32.to_be_bytes());
        mdhd.extend_from_slice(&0u32.to_be_bytes());
        mdhd.extend_from_slice(&timescale.to_be_bytes());
        mdhd.extend_from_slice(&total_duration_ms.to_be_bytes());
        mdhd.extend_from_slice(&0x55C4u16.to_be_bytes()); // Language: und (undetermined)
        mdhd.extend_from_slice(&0u16.to_be_bytes());
        write_box(b"mdhd", &mdhd, &mut mdia);

        // 'hdlr' (Handler Reference Box)
        let mut hdlr = Vec::new();
        hdlr.push(0);
        hdlr.extend_from_slice(&[0, 0, 0]);
        hdlr.extend_from_slice(&0u32.to_be_bytes()); // Pre-defined
        hdlr.extend_from_slice(b"vide"); // Handler type: video
        hdlr.extend_from_slice(&[0u8; 12]); // Reserved
        hdlr.extend_from_slice(b"VideoHandler\0");
        write_box(b"hdlr", &hdlr, &mut mdia);

        // 'minf' (Media Information Box)
        let mut minf = Vec::new();

        // 'vmhd' (Video Media Header Box)
        let mut vmhd = Vec::new();
        vmhd.push(0);
        vmhd.extend_from_slice(&[0, 0, 1]); // Flags
        vmhd.extend_from_slice(&0u16.to_be_bytes()); // Graphics mode: copy
        vmhd.extend_from_slice(&[0u8; 6]); // Opcolor
        write_box(b"vmhd", &vmhd, &mut minf);

        // 'dinf' (Data Information Box)
        let mut dinf = Vec::new();
        let mut dref = Vec::new();
        dref.push(0);
        dref.extend_from_slice(&[0, 0, 0]);
        dref.extend_from_slice(&1u32.to_be_bytes()); // Entry count
                                                     // 'url ' box inside dref
        let mut url = Vec::new();
        url.push(0);
        url.extend_from_slice(&[0, 0, 1]); // Flags: in same file
        write_box(b"url ", &url, &mut dref);
        write_box(b"dref", &dref, &mut dinf);
        write_box(b"dinf", &dinf, &mut minf);

        // 'stbl' (Sample Table Box)
        let mut stbl = Vec::new();

        // 'stsd' (Sample Description Box)
        let mut stsd = Vec::new();
        stsd.push(0);
        stsd.extend_from_slice(&[0, 0, 0]);
        stsd.extend_from_slice(&1u32.to_be_bytes()); // Entry count

        // Video sample entry 'raw ' or 'mp4v'
        let mut sample_entry = Vec::new();
        sample_entry.extend_from_slice(&[0u8; 6]); // Reserved
        sample_entry.extend_from_slice(&1u16.to_be_bytes()); // Data reference index
        sample_entry.extend_from_slice(&0u16.to_be_bytes()); // Version
        sample_entry.extend_from_slice(&0u16.to_be_bytes()); // Revision level
        sample_entry.extend_from_slice(&[0u8; 12]); // Vendor
        sample_entry.extend_from_slice(&(self.width as u16).to_be_bytes()); // Width
        sample_entry.extend_from_slice(&(self.height as u16).to_be_bytes()); // Height
        sample_entry.extend_from_slice(&0x00480000u32.to_be_bytes()); // Horiz resolution 72 dpi
        sample_entry.extend_from_slice(&0x00480000u32.to_be_bytes()); // Vert resolution 72 dpi
        sample_entry.extend_from_slice(&0u32.to_be_bytes()); // Data size
        sample_entry.extend_from_slice(&1u16.to_be_bytes()); // Frame count = 1
        sample_entry.extend_from_slice(&[0u8; 32]); // Compressor name
        sample_entry.extend_from_slice(&0x0018u16.to_be_bytes()); // Depth = 24
        sample_entry.extend_from_slice(&(-1i16).to_be_bytes()); // Color table ID
        write_box(b"raw ", &sample_entry, &mut stsd);
        write_box(b"stsd", &stsd, &mut stbl);

        // 'stts' (Time-to-Sample Box)
        let mut stts = Vec::new();
        stts.push(0);
        stts.extend_from_slice(&[0, 0, 0]);
        stts.extend_from_slice(&(frames.len() as u32).to_be_bytes());
        for frame in frames {
            stts.extend_from_slice(&1u32.to_be_bytes()); // Sample count = 1
            stts.extend_from_slice(&frame.duration_ms.to_be_bytes()); // Duration
        }
        write_box(b"stts", &stts, &mut stbl);

        // 'stsc' (Sample-to-Chunk Box)
        let mut stsc = Vec::new();
        stsc.push(0);
        stsc.extend_from_slice(&[0, 0, 0]);
        stsc.extend_from_slice(&1u32.to_be_bytes()); // 1 entry
        stsc.extend_from_slice(&1u32.to_be_bytes()); // First chunk = 1
        stsc.extend_from_slice(&1u32.to_be_bytes()); // Samples per chunk = 1
        stsc.extend_from_slice(&1u32.to_be_bytes()); // Sample description index = 1
        write_box(b"stsc", &stsc, &mut stbl);

        // 'stsz' (Sample Size Box)
        let mut stsz = Vec::new();
        stsz.push(0);
        stsz.extend_from_slice(&[0, 0, 0]);
        stsz.extend_from_slice(&0u32.to_be_bytes()); // Non-uniform sample size
        stsz.extend_from_slice(&(sample_sizes.len() as u32).to_be_bytes());
        for &sz in &sample_sizes {
            stsz.extend_from_slice(&sz.to_be_bytes());
        }
        write_box(b"stsz", &stsz, &mut stbl);

        // 'stco' (Chunk Offset Box)
        let mut stco = Vec::new();
        stco.push(0);
        stco.extend_from_slice(&[0, 0, 0]);
        stco.extend_from_slice(&(chunk_offsets.len() as u32).to_be_bytes());
        for &offset in &chunk_offsets {
            stco.extend_from_slice(&offset.to_be_bytes());
        }
        write_box(b"stco", &stco, &mut stbl);

        write_box(b"stbl", &stbl, &mut minf);
        write_box(b"minf", &minf, &mut mdia);
        write_box(b"mdia", &mdia, &mut trak);
        write_box(b"trak", &trak, &mut moov);

        write_box(b"moov", &moov, &mut output);

        Ok(output)
    }
}

/// Helper to write an ISOBMFF Box [size (4 bytes) | fourcc (4 bytes) | payload].
fn write_box(fourcc: &[u8; 4], payload: &[u8], output: &mut Vec<u8>) {
    let size = (8 + payload.len()) as u32;
    output.extend_from_slice(&size.to_be_bytes());
    output.extend_from_slice(fourcc);
    output.extend_from_slice(payload);
}
