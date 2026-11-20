use wz_core::Structure;
use wz_map::{
    BackItem, BackType, MapAssetLoader, MapData, MapGpuRenderer, MapRenderOptions,
};

#[test]
fn test_parallax_background_multilevel_scrolling() {
    let mut renderer =
        MapGpuRenderer::new_headless().expect("headless GPU renderer should init");

    let mut map = MapData::new("100000000");

    // 1. Far background: rx = -20 (moves very slowly with camera)
    map.backs.push(BackItem {
        id: 1,
        b_s: "far_mountains".to_string(),
        no: 0,
        x: 0,
        y: -150,
        rx: -20,
        ry: -20,
        back_type: BackType::HTiled,
        cx: 256,
        cy: 0,
        alpha: 255,
        front: false,
        ani: false,
        flip: false,
    });

    // 2. Mid background: rx = -60 (intermediate speed)
    map.backs.push(BackItem {
        id: 2,
        b_s: "mid_clouds".to_string(),
        no: 0,
        x: 0,
        y: -100,
        rx: -60,
        ry: -60,
        back_type: BackType::HTiledHScroll,
        cx: 256,
        cy: 0,
        alpha: 200,
        front: false,
        ani: false,
        flip: false,
    });

    // 3. Near foreground overlay: front = true, rx = -120
    map.backs.push(BackItem {
        id: 3,
        b_s: "near_fog".to_string(),
        no: 0,
        x: 0,
        y: 0,
        rx: -120,
        ry: -120,
        back_type: BackType::HVTiled,
        cx: 256,
        cy: 256,
        alpha: 120,
        front: true,
        ani: false,
        flip: false,
    });

    let mut st = Structure::empty();
    let mut loader = MapAssetLoader::new();

    let opts = MapRenderOptions {
        viewport_width: 640,
        viewport_height: 480,
        camera_x: 200,
        camera_y: -50,
        zoom: 1.0,
        show_background: true,
        show_tiles: false,
        show_objects: false,
        ..Default::default()
    };

    // Prepare batch at t = 0.0
    renderer.set_time(0.0);
    renderer
        .prepare_batch(&map, &mut st, &mut loader, &opts)
        .expect("prepare batch at t=0 should succeed");

    // Advance time by 2.0 seconds (testing animated auto-scroll)
    renderer.update_time(2.0);
    renderer
        .prepare_batch(&map, &mut st, &mut loader, &opts)
        .expect("prepare batch at t=2 should succeed");

    // Render offscreen to verify pipeline stability
    let pixels = renderer
        .render_rgba(&map, &mut st, &mut loader, &opts)
        .expect("render_rgba should succeed");
    assert_eq!(pixels.len(), 640 * 480 * 4);
}
