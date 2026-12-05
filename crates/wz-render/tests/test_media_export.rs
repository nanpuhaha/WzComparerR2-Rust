use wz_render::export::{
    ExportFormat, ExportFrame, ExportOptions, GifEncoder, GifFrame, MediaExporter, Mp4Encoder,
    Mp4Frame, SpritesheetData, SpritesheetInputFrame, SpritesheetPacker, WebpEncoder, WebpFrame,
};

#[test]
fn test_gif_encoding_validity() {
    let w = 64;
    let h = 64;
    let mut pixels1 = vec![0u8; (w * h * 4) as usize];
    let mut pixels2 = vec![0u8; (w * h * 4) as usize];

    // Frame 1: Red circle with transparent background
    for y in 20..44 {
        for x in 20..44 {
            let idx = ((y * w + x) * 4) as usize;
            pixels1[idx] = 255;
            pixels1[idx + 3] = 255;
        }
    }

    // Frame 2: Blue circle with transparent background
    for y in 20..44 {
        for x in 20..44 {
            let idx = ((y * w + x) * 4) as usize;
            pixels2[idx + 2] = 255;
            pixels2[idx + 3] = 255;
        }
    }

    let frames = vec![
        GifFrame::new(w, h, pixels1, 100),
        GifFrame::new(w, h, pixels2, 100),
    ];

    let encoder = GifEncoder::new(w, h, 0);
    let gif_bytes = encoder
        .encode(&frames)
        .expect("GIF encoding should succeed");

    // Header check
    assert!(gif_bytes.len() > 100);
    assert_eq!(&gif_bytes[0..6], b"GIF89a");
    // Trailer check
    assert_eq!(gif_bytes[gif_bytes.len() - 1], 0x3B);
}

#[test]
fn test_webp_encoding_validity() {
    let w = 32;
    let h = 32;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for chunk in pixels.as_chunks_mut::<4>().0 {
        chunk[1] = 200; // Green
        chunk[3] = 255; // Opaque
    }

    let frames = vec![
        WebpFrame::new(w, h, pixels.clone(), 50),
        WebpFrame::new(w, h, pixels, 50),
    ];

    let encoder = WebpEncoder::new(w, h, 0);
    let webp_bytes = encoder
        .encode(&frames)
        .expect("WebP encoding should succeed");

    // RIFF / WEBP container signature check
    assert!(webp_bytes.len() > 30);
    assert_eq!(&webp_bytes[0..4], b"RIFF");
    assert_eq!(&webp_bytes[8..12], b"WEBP");
    assert_eq!(&webp_bytes[12..16], b"VP8X");
}

#[test]
fn test_mp4_encoding_validity() {
    let w = 64;
    let h = 64;
    let pixels = vec![128u8; (w * h * 4) as usize];

    let frames = vec![
        Mp4Frame::new(w, h, pixels.clone(), 33),
        Mp4Frame::new(w, h, pixels.clone(), 33),
        Mp4Frame::new(w, h, pixels, 33),
    ];

    let encoder = Mp4Encoder::new(w, h, 30);
    let mp4_bytes = encoder
        .encode(&frames)
        .expect("MP4 encoding should succeed");

    assert!(mp4_bytes.len() > 100);
    // ftyp box check
    assert_eq!(&mp4_bytes[4..8], b"ftyp");
    // Verify moov box exists in payload
    let contains_moov = mp4_bytes.windows(4).any(|w| w == b"moov");
    assert!(contains_moov, "MP4 must contain 'moov' metadata atom");
    // Verify mdat box exists in payload
    let contains_mdat = mp4_bytes.windows(4).any(|w| w == b"mdat");
    assert!(contains_mdat, "MP4 must contain 'mdat' media data atom");
}

#[test]
fn test_spritesheet_packing_and_metadata() {
    let f1_pixels = vec![255u8; 16 * 16 * 4];
    let f2_pixels = vec![200u8; 32 * 32 * 4];

    let frames = vec![
        SpritesheetInputFrame {
            name: "frame_0".into(),
            width: 16,
            height: 16,
            rgba_pixels: f1_pixels,
            delay_ms: 100,
        },
        SpritesheetInputFrame {
            name: "frame_1".into(),
            width: 32,
            height: 32,
            rgba_pixels: f2_pixels,
            delay_ms: 120,
        },
    ];

    let packer = SpritesheetPacker::new(2, true);
    let result = packer
        .pack(&frames, "test_sheet.png")
        .expect("spritesheet packing should succeed");

    assert!(result.png_bytes.len() > 50);
    assert!(result.atlas_width >= 32);
    assert!(result.atlas_height >= 32);

    let parsed_meta: SpritesheetData =
        serde_json::from_str(&result.json_metadata).expect("valid JSON metadata");
    assert_eq!(parsed_meta.frames.len(), 2);
    assert_eq!(parsed_meta.frames[0].filename, "frame_0");
    assert_eq!(parsed_meta.frames[1].filename, "frame_1");
    assert_eq!(parsed_meta.meta.image, "test_sheet.png");
}

#[test]
fn test_media_exporter_unified_pipeline() {
    let w = 32;
    let h = 32;
    let pixels = vec![255u8; (w * h * 4) as usize];
    let frames = vec![
        ExportFrame::new("f0", w, h, pixels.clone(), 100),
        ExportFrame::new("f1", w, h, pixels, 100),
    ];

    let formats = [
        ExportFormat::Gif,
        ExportFormat::Webp,
        ExportFormat::Mp4,
        ExportFormat::Spritesheet,
    ];

    for fmt in formats {
        let options = ExportOptions {
            format: fmt,
            fps: 30,
            loop_count: 0,
            scale: 1.0,
            trim_transparent: true,
            padding: 2,
        };

        let output = MediaExporter::export(&frames, &options)
            .expect("all formats should export successfully");
        assert!(!output.data.is_empty());
        assert!(!output.mime_type.is_empty());

        if fmt == ExportFormat::Spritesheet {
            assert!(output.metadata.is_some());
        }
    }
}
