//! Headless offscreen rasterization and PNG compositing integration test.

use wz_charasim::avatar::{AssembledFrame, AssembledLayer, AvatarCompositor, AvatarPartKind};

#[test]
fn test_headless_software_compositing() {
    // Construct synthetic assembled layers
    let layer_back = AssembledLayer {
        layer_name: "body".to_string(),
        z_index: 10,
        part_kind: AvatarPartKind::Body,
        part_id: 2000,
        position: (0, 0),
        origin: (0, 0),
        width: 10,
        height: 10,
        flip_x: false,
        delay: 100,
        canvas_node: None,
        // Solid green [0, 255, 0, 255]
        rgba_data: Some([0, 255, 0, 255].repeat(100)),
    };

    let layer_front = AssembledLayer {
        layer_name: "mail".to_string(),
        z_index: 20,
        part_kind: AvatarPartKind::Coat,
        part_id: 1040000,
        position: (2, 2),
        origin: (0, 0),
        width: 6,
        height: 6,
        flip_x: false,
        delay: 100,
        canvas_node: None,
        // 50% semi-transparent red [255, 0, 0, 128]
        rgba_data: Some([255, 0, 0, 128].repeat(36)),
    };

    let frame = AssembledFrame {
        layers: vec![layer_back, layer_front],
        bounds: (0, 0, 10, 10),
        delay: 100,
    };

    let composited = AvatarCompositor::composite(&frame);
    assert_eq!(composited.width, 10);
    assert_eq!(composited.height, 10);
    assert_eq!(composited.data.len(), 400);

    // Pixel at (0, 0) should remain pure green
    assert_eq!(&composited.data[0..4], &[0, 255, 0, 255]);

    // Pixel at (2, 2) should be blended red over green
    let px_2_2_idx = ((2 * 10 + 2) * 4) as usize;
    let blended_px = &composited.data[px_2_2_idx..px_2_2_idx + 4];
    assert!(blended_px[0] > 0, "Red channel should be present");
    assert!(blended_px[1] > 0, "Green channel should be present");
    assert_eq!(blended_px[3], 255, "Alpha should be fully opaque");

    // Test PNG encoding
    let png_bytes = composited.to_png().unwrap();
    assert!(!png_bytes.is_empty());
    assert_eq!(
        &png_bytes[0..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );
}
