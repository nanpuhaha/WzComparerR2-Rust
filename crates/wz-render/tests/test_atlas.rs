use wz_render::atlas::TextureAtlas;
use wz_render::error::RenderError;
use wz_render::pipeline::WgpuContext;

#[test]
fn test_atlas_allocation_and_shelving() {
    let ctx = match WgpuContext::new_headless() {
        Ok(c) => c,
        Err(_) => return, // Skip test if GPU/headless driver is unavailable in build environment
    };

    let mut atlas = TextureAtlas::new(&ctx.device, 128, 1).expect("create atlas");

    // Allocate 32x32 sprite
    let r1 = atlas.allocate(32, 32).expect("alloc r1");
    assert_eq!(r1.x, 1);
    assert_eq!(r1.y, 1);
    assert_eq!(r1.width, 32);
    assert_eq!(r1.height, 32);
    assert_eq!(r1.uv_min, [1.0 / 128.0, 1.0 / 128.0]);
    assert_eq!(r1.uv_max, [33.0 / 128.0, 33.0 / 128.0]);

    // Allocate another 32x32 sprite on the same row
    let r2 = atlas.allocate(32, 32).expect("alloc r2");
    assert_eq!(r2.x, 1 + 32 + 1); // 34
    assert_eq!(r2.y, 1);

    // Fill the remaining row so it wraps
    let r3 = atlas.allocate(60, 32).expect("alloc r3");
    assert_eq!(r3.x, 34 + 32 + 1); // 67

    // Next allocation should wrap to next shelf
    let r4 = atlas.allocate(32, 32).expect("alloc r4 wraps");
    assert_eq!(r4.x, 1);
    assert_eq!(r4.y, 1 + 33 + 1); // row_height (33) + padding (1) = 35
}

#[test]
fn test_atlas_overflow() {
    let ctx = match WgpuContext::new_headless() {
        Ok(c) => c,
        Err(_) => return,
    };

    let mut atlas = TextureAtlas::new(&ctx.device, 64, 1).expect("create atlas");

    // Requesting larger than atlas dimensions must fail with AtlasFull
    let err = atlas.allocate(100, 10).unwrap_err();
    assert!(matches!(err, RenderError::AtlasFull { .. }));

    // Requesting zero dimensions must fail with InvalidDimensions
    let err_zero = atlas.allocate(0, 10).unwrap_err();
    assert!(matches!(err_zero, RenderError::InvalidDimensions { .. }));
}

#[test]
fn test_atlas_upload() {
    let ctx = match WgpuContext::new_headless() {
        Ok(c) => c,
        Err(_) => return,
    };

    let mut atlas = TextureAtlas::new(&ctx.device, 64, 1).expect("create atlas");
    let pixels = vec![255u8; 16 * 16 * 4]; // 16x16 white RGBA

    let region = atlas
        .allocate_and_upload(&ctx.queue, 16, 16, &pixels)
        .expect("allocate and upload");

    assert_eq!(region.width, 16);
    assert_eq!(region.height, 16);
}
