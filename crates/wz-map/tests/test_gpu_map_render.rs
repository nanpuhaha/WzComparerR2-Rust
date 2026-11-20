use wz_core::Structure;
use wz_map::{
    BackItem, BackType, Foothold, LadderRopeItem, LifeItem, LifeType, MapAssetLoader, MapData,
    MapGpuRenderer, MapRenderOptions, PortalItem, PortalType, Rect,
};

#[test]
fn test_gpu_map_renderer_headless_pipeline() {
    let mut renderer =
        MapGpuRenderer::new_headless().expect("headless GPU map renderer should init");

    let mut map = MapData::new("100000000");
    map.info.vr_rect = Some(Rect::new(-400, -300, 400, 300));

    // Sample foothold
    map.footholds.push(Foothold {
        id: 1,
        layer: 0,
        group: 0,
        x1: -200,
        y1: 100,
        x2: 200,
        y2: 100,
        prev: 0,
        next: 0,
    });

    // Sample portal
    map.portals.push(PortalItem {
        id: 0,
        pn: "sp".to_string(),
        pt: PortalType::StartPoint,
        x: 0,
        y: 80,
        tm: 999999999,
        tn: "".to_string(),
        script: None,
    });

    // Sample ladder
    map.ladder_ropes.push(LadderRopeItem {
        id: 0,
        x: 50,
        y1: 0,
        y2: 100,
        is_rope: false,
        uf: false,
    });

    // Sample life
    map.life.push(LifeItem {
        id: "1012000".to_string(),
        life_type: LifeType::Npc,
        x: -50,
        y: 100,
        flip: false,
        rx0: -100,
        rx1: 0,
        cy: 100,
        hide: false,
    });

    // Parallax background (multi-level tiling and scroll)
    map.backs.push(BackItem {
        id: 0,
        no: 0,
        x: 0,
        y: -100,
        rx: -100,
        ry: -100,
        back_type: BackType::HTiledHScroll,
        cx: 128,
        cy: 0,
        alpha: 255,
        front: false,
        ani: false,
        flip: false,
        b_s: "grassySoil".to_string(),
    });

    let mut st = Structure::empty();
    let mut loader = MapAssetLoader::new();

    let opts = MapRenderOptions {
        viewport_width: 320,
        viewport_height: 240,
        show_background: true,
        show_tiles: true,
        show_objects: true,
        show_footholds: true,
        show_portals: true,
        show_ladders: true,
        show_life: true,
        show_vr_bound: true,
        camera_x: 0,
        camera_y: 0,
        zoom: 1.0,
    };

    // 1. Render RGBA through GPU offscreen pipeline
    let pixels = renderer
        .render_rgba(&map, &mut st, &mut loader, &opts)
        .expect("GPU map render should succeed");

    assert_eq!(pixels.len(), 320 * 240 * 4);

    // Verify background clear color (dark slate: 24, 28, 36)
    // Corners without objects should contain the clear color
    assert_eq!(pixels[0], 24);
    assert_eq!(pixels[1], 28);
    assert_eq!(pixels[2], 36);
    assert_eq!(pixels[3], 255);

    // 2. Test 60fps+ camera panning and zooming
    let zoom_opts = MapRenderOptions {
        camera_x: 50,
        camera_y: 20,
        zoom: 1.5,
        ..opts
    };
    renderer.update_time(0.016); // 1 frame at 60fps
    let zoomed_pixels = renderer
        .render_rgba(&map, &mut st, &mut loader, &zoom_opts)
        .expect("GPU zoomed map render should succeed");
    assert_eq!(zoomed_pixels.len(), 320 * 240 * 4);
}
