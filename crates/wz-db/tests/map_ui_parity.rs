//! 미니맵/월드맵 UI 기하 계산을 C# 참조 구현(`tools/csharp-worldmap mapui`)과
//! 비교한다.
//!
//! EmptyKeys 컨트롤은 macOS에서 만들 수 없으므로, 하네스는
//! `UIMinimap2.CalcControlSize`/`MapArea.OnDraw`/`UIWorldMap.WorldMapArea.OnDraw`
//! 의 계산 블록을 그대로 옮겨 실제 `Math.Round`/`Math.Min`/`Math.Max`로 실행한다.

use serde::Deserialize;
use wz_db::map_ui::{
    hit_test_topmost, minimap_camera_rect, minimap_canvas_offset, minimap_icon_rect,
    minimap_layout, worldmap_base_origin, worldmap_base_override, worldmap_current_spot,
    worldmap_fog_draw_count, worldmap_item_origin, worldmap_jump_target, worldmap_spot_states,
    QuestLimitRule, RectF, RectI, SpotState, MINIMAP_FRAME_INSETS, MINIMAP_MAX_SIZE,
    MINIMAP_MIN_SIZE,
};

#[derive(Deserialize)]
struct Fixture {
    layouts: Vec<LayoutCase>,
    offsets: Vec<OffsetCase>,
    icons: Vec<IconCase>,
    camera_rects: Vec<CameraRectCase>,
    base_origins: Vec<BaseOriginCase>,
    item_origins: Vec<ItemOriginCase>,
    quests: Vec<QuestCase>,
    fogs: Vec<FogCase>,
    currents: Vec<CurrentCase>,
    jumps: Vec<JumpCase>,
    hits: Vec<HitCase>,
}

#[derive(Deserialize)]
struct LayoutCase {
    canvas: [u32; 2],
    labels: Vec<f32>,
    size: [f32; 2],
    area: [f32; 2],
}

#[derive(Deserialize)]
struct OffsetCase {
    view: [f32; 2],
    canvas: [u32; 2],
    camera: [f32; 4],
    prev: [f32; 2],
    offset: [f32; 2],
}

#[derive(Deserialize)]
struct IconCase {
    offset: [f32; 2],
    canvas_pos: [f32; 2],
    tex: [u32; 2],
    rect: [i32; 4],
}

#[derive(Deserialize)]
struct CameraRectCase {
    region: [f32; 4],
    canvas: [u32; 2],
    camera: [f32; 4],
    rect: [f32; 4],
}

#[derive(Deserialize)]
struct BaseOriginCase {
    area: [f32; 2],
    origin: [f32; 2],
    size: [u32; 2],
    base_origin: [f32; 2],
}

#[derive(Deserialize)]
struct ItemOriginCase {
    spot: [f32; 2],
    tex_origin: [f32; 2],
    prebb: bool,
    base_img_origin: [f32; 2],
    origin: [f32; 2],
    base_origin: [f32; 2],
    pos: [f32; 2],
}

#[derive(Deserialize)]
struct RuleCase {
    open_maps: Vec<usize>,
    close_maps: Vec<usize>,
    is_default: bool,
    close_map_image_type: Option<i32>,
    has_base_img: bool,
}

#[derive(Deserialize)]
struct QuestCase {
    count: usize,
    rules: Vec<RuleCase>,
    selected: Option<usize>,
    states: Vec<StateCase>,
    base_override: Option<usize>,
}

#[derive(Deserialize)]
struct StateCase {
    is_override: bool,
    is_visible: bool,
    is_open: bool,
    img_type: i32,
}

impl From<RuleCase> for QuestLimitRule {
    fn from(value: RuleCase) -> Self {
        QuestLimitRule {
            open_maps: value.open_maps,
            close_maps: value.close_maps,
            is_default: value.is_default,
            close_map_image_type: value.close_map_image_type,
            has_base_img: value.has_base_img,
        }
    }
}

#[derive(Deserialize)]
struct FogCase {
    count: usize,
    selected: i32,
    draw: usize,
}

#[derive(Deserialize)]
struct CurrentCase {
    map_nos: Vec<Vec<i32>>,
    current: i32,
    index: Option<usize>,
}

#[derive(Deserialize)]
struct JumpCase {
    names: Vec<String>,
    #[serde(default)]
    parents: Vec<Option<String>>,
    contains: Vec<bool>,
    index: Option<usize>,
}

#[derive(Deserialize)]
struct HitCase {
    rects: Vec<[f32; 4]>,
    probe: [f32; 2],
    index: Option<usize>,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("fixtures/map_ui_math.json")).unwrap()
}

#[test]
fn minimap_layouts_match_csharp() {
    for c in fixture().layouts {
        let layout = minimap_layout(
            (c.canvas[0], c.canvas[1]),
            &c.labels,
            MINIMAP_FRAME_INSETS,
            MINIMAP_MIN_SIZE,
            MINIMAP_MAX_SIZE,
        );
        assert_eq!(
            [layout.size.0, layout.size.1],
            c.size,
            "canvas {:?}",
            c.canvas
        );
        assert_eq!(
            [layout.area.0, layout.area.1],
            c.area,
            "canvas {:?}",
            c.canvas
        );
    }
}

#[test]
fn minimap_canvas_offsets_match_csharp() {
    for c in fixture().offsets {
        let offset = minimap_canvas_offset(
            (c.view[0], c.view[1]),
            (c.canvas[0], c.canvas[1]),
            RectF::new(c.camera[0], c.camera[1], c.camera[2], c.camera[3]),
            (c.prev[0], c.prev[1]),
        );
        assert_eq!(
            [offset.0, offset.1],
            c.offset,
            "view {:?} camera {:?} prev {:?}",
            c.view,
            c.camera,
            c.prev
        );
    }
}

#[test]
fn minimap_icon_rects_match_csharp() {
    for c in fixture().icons {
        let rect = minimap_icon_rect(
            (c.offset[0], c.offset[1]),
            (c.canvas_pos[0], c.canvas_pos[1]),
            (c.tex[0], c.tex[1]),
        );
        assert_eq!(
            [rect.x, rect.y, rect.width, rect.height],
            c.rect,
            "offset {:?} canvas {:?} tex {:?}",
            c.offset,
            c.canvas_pos,
            c.tex
        );
    }
}

#[test]
fn minimap_camera_rects_match_csharp() {
    for c in fixture().camera_rects {
        let rect = minimap_camera_rect(
            RectF::new(c.camera[0], c.camera[1], c.camera[2], c.camera[3]),
            RectF::new(c.region[0], c.region[1], c.region[2], c.region[3]),
            (c.canvas[0], c.canvas[1]),
        );
        let got = [rect.x, rect.y, rect.width, rect.height];
        for (index, (got, want)) in got.iter().zip(c.rect.iter()).enumerate() {
            assert!(
                (got - want).abs() < 1e-4,
                "axis {index}: got {got} want {want} (region {:?} camera {:?})",
                c.region,
                c.camera
            );
        }
    }
}

#[test]
fn worldmap_base_origins_match_csharp() {
    for c in fixture().base_origins {
        let got = worldmap_base_origin(
            (c.area[0], c.area[1]),
            (c.origin[0], c.origin[1]),
            (c.size[0], c.size[1]),
        );
        assert_eq!(
            [got.0, got.1],
            c.base_origin,
            "area {:?} origin {:?} size {:?}",
            c.area,
            c.origin,
            c.size
        );
    }
}

#[test]
fn worldmap_item_origins_match_csharp() {
    for c in fixture().item_origins {
        let origin = worldmap_item_origin(
            (c.spot[0], c.spot[1]),
            (c.tex_origin[0], c.tex_origin[1]),
            c.prebb,
            (c.base_img_origin[0], c.base_img_origin[1]),
        );
        assert_eq!([origin.0, origin.1], c.origin, "spot {:?}", c.spot);
        let pos = wz_db::map_ui::worldmap_draw_pos((c.base_origin[0], c.base_origin[1]), origin);
        assert_eq!([pos.0, pos.1], c.pos, "spot {:?}", c.spot);
    }
}

#[test]
fn worldmap_quest_states_match_csharp() {
    for c in fixture().quests {
        let rules: Vec<QuestLimitRule> = c.rules.into_iter().map(Into::into).collect();
        let states = worldmap_spot_states(c.count, &rules, c.selected);
        assert_eq!(states.len(), c.states.len(), "count {}", c.count);
        for (index, (got, want)) in states.iter().zip(c.states.iter()).enumerate() {
            let expected = SpotState {
                is_override: want.is_override,
                is_visible: want.is_visible,
                is_open: want.is_open,
                img_type: want.img_type,
            };
            assert_eq!(*got, expected, "spot {index} (selected {:?})", c.selected);
        }
        assert_eq!(
            worldmap_base_override(&rules, c.selected),
            c.base_override,
            "selected {:?}",
            c.selected
        );
    }
}

#[test]
fn worldmap_fog_counts_match_csharp() {
    for c in fixture().fogs {
        assert_eq!(
            worldmap_fog_draw_count(c.count, c.selected),
            c.draw,
            "count {} selected {}",
            c.count,
            c.selected
        );
    }
}

#[test]
fn worldmap_current_spots_match_csharp() {
    for c in fixture().currents {
        assert_eq!(
            worldmap_current_spot(&c.map_nos, c.current),
            c.index,
            "current {}",
            c.current
        );
    }
}

#[test]
fn worldmap_jump_targets_match_csharp() {
    for c in fixture().jumps {
        assert_eq!(
            worldmap_jump_target(&c.names, &c.parents, &c.contains),
            c.index,
            "names {:?} parents {:?}",
            c.names,
            c.parents
        );
    }
}

#[test]
fn worldmap_hit_tests_match_csharp() {
    for c in fixture().hits {
        let rects: Vec<RectF> = c
            .rects
            .iter()
            .map(|r| RectF::new(r[0], r[1], r[2], r[3]))
            .collect();
        assert_eq!(
            hit_test_topmost(&rects, (c.probe[0], c.probe[1])),
            c.index,
            "probe {:?} rects {:?}",
            c.probe,
            c.rects
        );
    }
}

#[test]
fn integer_rect_contains_is_exclusive() {
    let rect = RectI::new(0, 0, 10, 10);
    assert!(rect.contains((0, 0)));
    assert!(rect.contains((9, 9)));
    assert!(!rect.contains((10, 9)));
    assert!(!rect.contains((9, 10)));

    let rect = RectF::new(0.0, 0.0, 10.0, 10.0);
    assert!(rect.contains((10.0, 10.0)));
}
