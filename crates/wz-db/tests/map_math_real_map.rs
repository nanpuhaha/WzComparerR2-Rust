//! 실제 맵(`Map0_000.wz` / `000010000.img`)으로 카메라 경계 클램프와 배경
//! 타일 계산, [`PatchVisibility`] 기본 상태를 스모크 검증한다.
//!
//! `WZ_DATA_ROOT` 가 없으면 조용히 건너뛴다 (다른 실데이터 테스트와 동일).

use wz_core::WzArchive;
use wz_db::map_background::{
    background_position, effective_tile_size, tile_mode_from_type, tile_range, BackgroundParams,
    SCROLL_HORIZONTAL, SCROLL_VERTICAL, TILE_BOTH,
};
use wz_db::map_camera::MapCamera;
use wz_db::map_ui::RectI;
use wz_db::patch_visibility::{PatchVisibility, RenderObjectType};
use wz_db::MapData;

fn load_map() -> Option<MapData> {
    let root = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from)?;
    let path = root.join("Map/Map/Map0/Map0_000.wz");
    if !path.exists() {
        return None;
    }
    let archive = WzArchive::open(&path).ok()?;
    let tree = archive.read_tree().ok()?;
    let entry = tree
        .root
        .entries
        .iter()
        .find(|e| e.name.as_deref() == Some("000010000.img"))?;
    let node = archive.parse_image_at(entry.offset?).ok()?;
    Some(MapData::parse_from_node(&node))
}

#[test]
fn camera_clamps_to_real_map_vrect() {
    let Some(map) = load_map() else { return };
    let vrect = map.info.vrect.expect("000010000 has info/vr");
    let world = RectI::new(
        vrect.left,
        vrect.top,
        vrect.right - vrect.left,
        vrect.bottom - vrect.top,
    );

    let mut camera = MapCamera::new(800, 600, [0.0, 0.0]);
    camera.world_rect = world;

    // 한참 밖에서 클램프해도 뷰포트가 월드 안에 들어온다.
    camera.center = [-100_000.0, 100_000.0];
    camera.adjust_to_world_rect();
    let clip = camera.clip_rect();
    assert!(
        clip.x >= world.x && clip.y >= world.y,
        "clip {:?} world {:?}",
        clip,
        world
    );
    assert!(
        clip.right() <= world.right() && clip.bottom() <= world.bottom(),
        "clip {:?} world {:?}",
        clip,
        world
    );

    // 줌을 올려도(스케일이 커져도) 월드 사각형이 뷰포트보다 크면 중심은
    // 여전히 경계 안이다.
    camera.zoom_level = 3;
    camera.center = [world.right() as f32 + 500.0, world.bottom() as f32 + 500.0];
    camera.adjust_to_world_rect();
    let scale = camera.scale();
    assert!(camera.center[0] <= world.right() as f32 * scale);
    assert!(camera.center[1] <= world.bottom() as f32 * scale);

    // 월드 중심에 두면 클램프가 중심을 바꾸지 않는다.
    let mut centered = MapCamera::new(
        800,
        600,
        [
            (world.x + world.right()) as f32 / 2.0,
            (world.y + world.bottom()) as f32 / 2.0,
        ],
    );
    centered.world_rect = world;
    let before = centered.center;
    centered.adjust_to_world_rect();
    assert_eq!(centered.center, before);
}

#[test]
fn background_tiling_smoke_on_real_map() {
    let Some(map) = load_map() else { return };
    assert!(!map.backgrounds.is_empty());

    let vrect = map.info.vrect.expect("vrect");
    let world = RectI::new(
        vrect.left,
        vrect.top,
        vrect.right - vrect.left,
        vrect.bottom - vrect.top,
    );
    let mut camera = MapCamera::new(800, 600, [0.0, 0.0]);
    camera.world_rect = world;
    camera.adjust_to_world_rect();
    let camera_rect = camera.scaled_clip_rect();

    let mut tiled = 0;
    let mut scrolling = 0;
    for (i, back) in map.backgrounds.iter().enumerate() {
        let params = BackgroundParams {
            x: back.x,
            y: back.y,
            rx: back.rx,
            ry: back.ry,
            cx: back.cx,
            cy: back.cy,
            w: back.w,
            wx: back.wx,
            wy: back.wy,
            flow_x: back.flow_x,
            flow_y: back.flow_y,
            tile_mode: tile_mode_from_type(back.tile_mode),
            flip: back.flip,
        };
        // 타일 크기를 알 수 없는 실제 맵이므로 100x100 을 가정한다.
        let sprite = [100, 100];
        let (cx, cy) = effective_tile_size(&params, sprite);
        let position = background_position(&params, sprite, camera.center, 1000);
        assert!(
            position[0].is_finite() && position[1].is_finite(),
            "back {i}"
        );

        let (l, t, r, b) = tile_range(&params, position, camera_rect, sprite);
        assert!(l < r && t < b, "back {i}: {:?}", (l, t, r, b));

        if params.tile_mode & TILE_BOTH != 0 {
            tiled += 1;
        }
        if params.tile_mode & (SCROLL_HORIZONTAL | SCROLL_VERTICAL) != 0 {
            scrolling += 1;
        }
        // 스크롤 축은 유효 타일 크기가 있어야 의미가 있다.
        if params.tile_mode & SCROLL_HORIZONTAL != 0 {
            assert!(cx > 0, "back {i} scroll-x without tile size");
        }
        if params.tile_mode & SCROLL_VERTICAL != 0 {
            assert!(cy > 0, "back {i} scroll-y without tile size");
        }
    }
    assert!(tiled > 0, "000010000 에는 타일 배경이 있어야 한다");
    assert!(scrolling > 0, "000010000 에는 스크롤 배경이 있어야 한다");
}

#[test]
fn patch_visibility_defaults_allow_real_map_objects() {
    let Some(map) = load_map() else { return };
    let mut visibility = PatchVisibility::new();
    // 기본값은 전부 표시 — 실제 맵의 오브젝트 종류를 모두 그린다.
    assert!(visibility.is_visible(RenderObjectType::Back));
    assert!(visibility.is_visible(RenderObjectType::Obj));
    assert!(visibility.is_visible(RenderObjectType::Tile));
    if !map.life.is_empty() {
        assert!(visibility.is_visible(RenderObjectType::Npc));
        assert!(visibility.is_visible(RenderObjectType::Mob));
    }
    if !map.portals.is_empty() {
        assert!(visibility.is_visible(RenderObjectType::Portal));
    }

    // 토글은 바로 반영된다.
    visibility.set_visible(RenderObjectType::Obj, false);
    assert!(!visibility.is_visible(RenderObjectType::Obj));
    visibility.set_visible(RenderObjectType::Obj, true);
    assert!(visibility.is_visible(RenderObjectType::Obj));

    // 퀘스트 표시 규칙은 실맵 오브젝트 태그에 쓰인다 (데이터 없음 → 표시).
    assert!(visibility.is_quest_visible(12345, 1));
    assert!(!visibility.is_quest_visible_exact(12345, 1));
    visibility.set_quest_visible(12345, -1);
    assert!(visibility.is_quest_visible(12345, 7));
}
