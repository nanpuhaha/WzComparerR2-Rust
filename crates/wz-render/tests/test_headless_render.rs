use wz_render::atlas::TextureAtlas;
use wz_render::batch::SpriteBatch;
use wz_render::camera::Camera2D;
use wz_render::headless::OffscreenTarget;
use wz_render::origin::QuadBounds;
use wz_render::pipeline::{SpritePipeline, WgpuContext};

#[test]
fn test_headless_offscreen_render_and_readback() {
    let ctx = match WgpuContext::new_headless() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Skipping headless render test (GPU/adapter unavailable): {e}");
            return;
        }
    };

    let target_format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = OffscreenTarget::new(&ctx.device, 64, 64).expect("create offscreen target");
    let pipeline = SpritePipeline::new(&ctx.device, &ctx.queue, target_format);

    // Create atlas and upload a 16x16 pure green square [0, 255, 0, 255]
    let mut atlas = TextureAtlas::new(&ctx.device, 128, 1).expect("create atlas");
    let green_pixels = [0, 255, 0, 255].repeat(16 * 16);
    let region = atlas
        .allocate_and_upload(&ctx.queue, 16, 16, &green_pixels)
        .expect("upload sprite");

    // Camera matching 64x64 viewport
    let camera = Camera2D::top_left(64.0, 64.0);
    pipeline.update_camera(&ctx.queue, camera.build_projection_matrix());

    // Batch a sprite at (16, 16) with dimensions 16x16
    let mut batch = SpriteBatch::new();
    batch.draw_sprite(
        QuadBounds::new(16.0, 16.0, 32.0, 32.0),
        region.uv_min,
        region.uv_max,
        false,
        false,
        [1.0, 1.0, 1.0, 1.0],
    );
    batch.prepare(&ctx.device, &ctx.queue);

    let texture_bind_group = pipeline.create_texture_bind_group(&ctx.device, atlas.view());

    // Execute render pass
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("test_encoder"),
        });

    {
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test_rpass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        batch.render(&mut rpass, &pipeline, &texture_bind_group);
    }

    ctx.queue.submit(std::iter::once(encoder.finish()));

    // Read back pixel buffer from GPU
    let pixels = target
        .readback_pixels(&ctx.device, &ctx.queue)
        .expect("readback pixels");

    assert_eq!(pixels.len(), 64 * 64 * 4);

    // Verify background pixel (0, 0) is transparent black [0, 0, 0, 0]
    let bg_idx = 0;
    assert_eq!(&pixels[bg_idx..bg_idx + 4], &[0, 0, 0, 0]);

    // Verify drawn pixel inside the quad at (20, 20) is green [0, 255, 0, 255]
    let drawn_idx = ((20 * 64 + 20) * 4) as usize;
    assert_eq!(
        &pixels[drawn_idx..drawn_idx + 4],
        &[0, 255, 0, 255],
        "pixel at (20,20) should be rendered green"
    );

    // Test PNG encoding
    let png_bytes = OffscreenTarget::encode_to_png(64, 64, &pixels).expect("encode png");
    assert!(png_bytes.len() > 8);
    // PNG magic signature: 0x89 'P' 'N' 'G' 0x0D 0x0A 0x1A 0x0A
    assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
}
