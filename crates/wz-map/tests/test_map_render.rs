use wz_core::Structure;
use wz_map::{
    Foothold, LadderRopeItem, LifeItem, LifeType, MapAssetLoader, MapData, MapRenderOptions,
    MapSoftwareRenderer, PortalItem, PortalType, Rect,
};

#[test]
fn test_world_screen_coordinate_roundtrip() {
    let cam_x = 100;
    let cam_y = -200;
    let vw = 800;
    let vh = 600;
    let zoom = 1.5;

    let world_x = 250;
    let world_y = -120;

    let (sx, sy) =
        MapSoftwareRenderer::world_to_screen(world_x, world_y, cam_x, cam_y, vw, vh, zoom);
    let (back_wx, back_wy) =
        MapSoftwareRenderer::screen_to_world(sx, sy, cam_x, cam_y, vw, vh, zoom);

    assert!((world_x - back_wx).abs() <= 1);
    assert!((world_y - back_wy).abs() <= 1);
}

#[test]
fn test_render_and_png_export() {
    let mut map = MapData::new("100000000");
    map.info.vr_rect = Some(Rect::new(-400, -300, 400, 300));

    // Add sample foothold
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

    // Add sample portal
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

    // Add sample ladder
    map.ladder_ropes.push(LadderRopeItem {
        id: 0,
        x: 50,
        y1: 0,
        y2: 100,
        is_rope: false,
        uf: false,
    });

    // Add sample life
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

    let mut st = Structure::empty();
    let mut loader = MapAssetLoader::new();
    let mut renderer = MapSoftwareRenderer::new();

    let opts = MapRenderOptions {
        viewport_width: 400,
        viewport_height: 300,
        show_footholds: true,
        show_vr_bound: true,
        ..Default::default()
    };

    // 1. Render RGBA
    let rgba = renderer.render_rgba(&map, &mut st, &mut loader, &opts);
    assert_eq!(rgba.len(), 400 * 300 * 4);

    // Verify background slate color
    assert_eq!(rgba[0], 24);
    assert_eq!(rgba[1], 28);
    assert_eq!(rgba[2], 36);
    assert_eq!(rgba[3], 255);

    // 2. Render PNG
    let png_bytes = renderer
        .render_png(&map, &mut st, &mut loader, &opts)
        .expect("render_png should succeed");

    assert!(!png_bytes.is_empty());
    // Verify PNG magic signature: \x89PNG\r\n\x1a\n
    assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
}
