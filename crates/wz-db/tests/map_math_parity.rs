//! `Camera.cs` / `MathHelper2.cs` / `PatchVisibility.cs` / `RenderAnimate.cs` /
//! `TileMode.cs`(+`GetMeshBack` 좌표/타일) 를 C# 참조 구현과 대조한다.
//!
//! 원본 `WzComparerR2.MapRender` 타입은 `GraphicsDeviceManager`/XNA 때문에
//! macOS 에서 그대로 로드할 수 없다. 그래서 하네스 `tools/csharp-worldmap` 의
//! `mapmath` 모드가 `MapMathHarness.cs` 에 **원본 본문을 옮긴 참조 구현**을
//! 실행하고, 그 결과(`crates/wz-db/tests/fixtures/map_math.json`)와 여기서
//! `wz-db` 구현을 비교한다. float 결과는 JSON 숫자가 아니라 **비트 패턴**
//! (`*_bits`)으로 비교해 반올림 오차를 배제한다.

use serde_json::Value;
use wz_db::map_background::{
    background_position, effective_tile_size, tile_mode_from_type, tile_range, BackgroundParams,
};
use wz_db::map_camera::MapCamera;
use wz_db::map_math::{hsv_to_color, lerp_color, max, min, round, transform_rect, Matrix2D, Rgba8};
use wz_db::map_ui::RectI;
use wz_db::patch_visibility::{PatchVisibility, RenderObjectType};
use wz_db::render_animate::{build_timeline, update_current_frame_index};

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/map_math.json");
    let text = std::fs::read_to_string(path).expect("map_math.json");
    serde_json::from_str(&text).expect("valid json")
}

fn rows<'a>(root: &'a Value, key: &str) -> &'a Vec<Value> {
    root[key].as_array().unwrap_or_else(|| panic!("{key} rows"))
}

fn bits_of(v: &Value) -> u32 {
    v.as_i64().expect("bits") as u32
}

fn bits_array(v: &Value) -> [u32; 2] {
    let a = v.as_array().expect("bits array");
    [bits_of(&a[0]), bits_of(&a[1])]
}

fn ints2(v: &Value) -> [i32; 2] {
    let a = v.as_array().expect("ints");
    [a[0].as_i64().unwrap() as i32, a[1].as_i64().unwrap() as i32]
}

fn ints4(v: &Value) -> RectI {
    let a = v.as_array().expect("ints4");
    RectI::new(
        a[0].as_i64().unwrap() as i32,
        a[1].as_i64().unwrap() as i32,
        a[2].as_i64().unwrap() as i32,
        a[3].as_i64().unwrap() as i32,
    )
}

fn f32s2(v: &Value) -> [f32; 2] {
    let a = v.as_array().expect("floats");
    [a[0].as_f64().unwrap() as f32, a[1].as_f64().unwrap() as f32]
}

fn f32s(v: &Value) -> Vec<f32> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap() as f32)
        .collect()
}

#[test]
fn math_helper2_round_matches() {
    let root = fixture();
    let mut cases = 0;
    for row in rows(&root, "round") {
        let v = f32s(&row["v"]);
        let out = round([v[0], v[1]]);
        assert_eq!(
            bits_array(&row["out_bits"]),
            [out[0].to_bits(), out[1].to_bits()]
        );
        cases += 1;
    }
    assert!(cases >= 30, "{cases}");
}

#[test]
fn math_helper2_transform_matches() {
    let root = fixture();
    let mut cases = 0;
    for row in rows(&root, "transform") {
        let m = f32s(&row["matrix"]);
        let matrix = Matrix2D::new(m[0], m[1], m[2], m[3], m[4], m[5]);
        let rect = ints4(&row["rect"]);
        assert_eq!(
            transform_rect(rect, &matrix),
            ints4(&row["out_rect"]),
            "{}",
            row["name"]
        );
        cases += 1;
    }
    assert!(cases >= 15, "{cases}");
}

#[test]
fn math_helper2_max_min_match() {
    let root = fixture();
    for (key, is_max) in [("max", true), ("min", false)] {
        for row in rows(&root, key) {
            let values = f32s(&row["values"]);
            let out = if is_max { max(&values) } else { min(&values) };
            assert_eq!(bits_of(&row["out_bits"]), out.to_bits(), "{key} {values:?}");
        }
    }
}

#[test]
fn math_helper2_lerp_color_matches() {
    let root = fixture();
    let mut cases = 0;
    for row in rows(&root, "lerp_color") {
        let palette: Vec<Rgba8> = row["colors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                let v = c.as_array().unwrap();
                Rgba8::new(
                    v[0].as_u64().unwrap() as u8,
                    v[1].as_u64().unwrap() as u8,
                    v[2].as_u64().unwrap() as u8,
                    v[3].as_u64().unwrap() as u8,
                )
            })
            .collect();
        let amount = row["amount"].as_f64().unwrap() as f32;
        let out = lerp_color(&palette, amount);
        let expected: Vec<u8> = row["out_rgba"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u8)
            .collect();
        assert_eq!(out.as_array().to_vec(), expected, "amount {amount}");
        cases += 1;
    }
    assert!(cases >= 30, "{cases}");
}

#[test]
fn math_helper2_hsv_matches() {
    let root = fixture();
    let mut cases = 0;
    for row in rows(&root, "hsv") {
        let hue = row["hue"].as_f64().unwrap() as f32;
        let saturation = row["saturation"].as_f64().unwrap() as f32;
        let value = row["value"].as_f64().unwrap() as f32;
        let out = hsv_to_color(hue, saturation, value);
        let expected: Vec<u8> = row["out_rgba"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u8)
            .collect();
        assert_eq!(
            out.as_array().to_vec(),
            expected,
            "h={hue} s={saturation} v={value}"
        );
        cases += 1;
    }
    assert!(cases >= 200, "{cases}");
}

#[test]
fn camera_matches_reference() {
    let root = fixture();
    let mut cases = 0;
    for row in rows(&root, "camera") {
        let mut cam = MapCamera::new(
            row["width"].as_i64().unwrap() as i32,
            row["height"].as_i64().unwrap() as i32,
            f32s2(&row["center"]),
        );
        cam.zoom_level = row["zoom_level"].as_i64().unwrap() as i32;
        cam.use_world_rect = row["use_world_rect"].as_bool().unwrap();
        cam.world_rect = ints4(&row["world_rect"]);
        cam.adjust_rect_enabled = row["adjust_rect_enabled"].as_bool().unwrap();

        assert_eq!(bits_of(&row["scale_bits"]), cam.scale().to_bits(), "scale");
        assert_eq!(cam.clip_rect(), ints4(&row["clip_rect"]), "clip_rect");
        assert_eq!(
            cam.scaled_clip_rect(),
            ints4(&row["scaled_clip_rect"]),
            "scaled_clip_rect"
        );
        let origin = cam.origin();
        assert_eq!(
            bits_array(&row["origin_bits"]),
            [origin[0].to_bits(), origin[1].to_bits()],
            "origin"
        );

        cam.adjust_to_world_rect();
        assert_eq!(
            bits_array(&row["center_after_bits"]),
            [cam.center[0].to_bits(), cam.center[1].to_bits()],
            "adjust center"
        );

        for sprite in row["sprites"].as_array().unwrap() {
            let w = sprite["w"].as_i64().unwrap() as i32;
            let h = sprite["h"].as_i64().unwrap() as i32;
            let position = f32s2(&sprite["position"]);
            let origin = f32s2(&sprite["origin"]);
            let flip = sprite["flip"].as_bool().unwrap();
            let (visible, rect) = cam.sprite_visible_rect([w, h], position, origin, flip);
            assert_eq!(visible, sprite["visible"].as_bool().unwrap(), "visible");
            assert_eq!(rect, ints4(&sprite["drawing_rect"]), "drawing_rect");
        }

        for point in row["points"].as_array().unwrap() {
            let p = ints2(&point["point"]);
            assert_eq!(
                cam.camera_to_world(p),
                ints2(&point["to_world"]),
                "to_world"
            );
            assert_eq!(
                cam.divide_by_scale(p),
                ints2(&point["divided"]),
                "divide_by_scale"
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 7);
}

#[test]
fn render_animate_matches_reference() {
    let root = fixture();
    let mut cases = 0;
    for row in rows(&root, "anim") {
        let delays: Vec<i32> = row["delays"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d.as_i64().unwrap() as i32)
            .collect();
        let expected_timeline: Vec<i32> = row["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d.as_i64().unwrap() as i32)
            .collect();
        let timeline = build_timeline(&delays);
        assert_eq!(timeline, expected_timeline, "timeline");

        let repeat = row["repeat"].as_i64().unwrap() as i32;
        let total = row["total_ms"].as_f64().unwrap();
        let offset = row["play_state_changed_ms"].as_f64().unwrap();
        let (index, played) =
            update_current_frame_index(&timeline, repeat, delays.len(), total, offset);
        assert_eq!(
            index,
            row["index"].as_i64().unwrap() as i32,
            "{delays:?} r{repeat} t{total} o{offset}"
        );
        assert_eq!(
            bits_of(&row["played_bits"]),
            played.to_bits(),
            "{delays:?} r{repeat} t{total} o{offset}"
        );
        cases += 1;
    }
    assert!(cases >= 500, "{cases}");
}

/// 하네스 `VisibilityCases` 의 op 시퀀스를 같은 순서로 재현한다.
fn visibility_for(name: &str) -> PatchVisibility {
    let mut v = PatchVisibility::new();
    match name {
        "default" => {}
        "hide_types" => {
            v.set_visible(RenderObjectType::Obj, false);
            v.set_visible(RenderObjectType::Effect, false);
        }
        "tags" => {
            v.set_tag_visible("quest", true);
            v.set_tag_visible("aaa", false);
            v.set_tag_visible("zzz", true);
        }
        "tags_reset" => {
            v.set_tag_visible("quest", true);
            v.set_tag_visible("other", false);
            v.reset_tag_visible();
        }
        "tags_reset_some" => {
            v.set_tag_visible("a", true);
            v.set_tag_visible("b", false);
            v.set_tag_visible("c", true);
            v.reset_tag_visible_for(&["b", "missing"]);
        }
        "default_tag_false" => {
            v.default_tag_visible = false;
            v.set_tag_visible("x", true);
        }
        "quests" => {
            v.set_quest_visible(100, -1);
            v.set_quest_visible(200, 3);
            v.set_quest_visible(300, 0);
        }
        "questex" => {
            v.set_quest_ex_visible(100, "a", -1);
            v.set_quest_ex_visible(100, "b", 7);
            v.set_quest_ex_visible(200, "a", 5);
        }
        "flags" => {
            v.portal_in_edit_mode = true;
            v.illuminant_cluster_visible = false;
            v.spring_portal_path_visible = false;
            v.portal_range_visible = false;
            v.obstacle_area_visible = false;
            v.mob_hitbox_visible = false;
            v.capture_rect_visible = false;
            v.sky_whale_visible = true;
            v.illuminant_cluster_path_visible = true;
        }
        "all_hidden" => {
            for ty in RenderObjectType::ALL {
                v.set_visible(ty, false);
            }
        }
        other => panic!("unknown visibility case {other}"),
    }
    v
}

#[test]
fn patch_visibility_matches_reference() {
    let root = fixture();
    assert_eq!(rows(&root, "visibility").len(), 10);
    for row in rows(&root, "visibility") {
        let name = row["name"].as_str().unwrap();
        let v = visibility_for(name);

        for ty in row["types"].as_array().unwrap() {
            let value = ty["value"].as_i64().unwrap() as i32;
            let expected = RenderObjectType::from_value(value).expect("enum value");
            assert_eq!(expected.name(), ty["name"].as_str().unwrap(), "{name}");
            assert_eq!(
                v.is_visible(expected),
                ty["visible"].as_bool().unwrap(),
                "{name} {value}"
            );
        }

        let tags: Vec<(String, bool)> = row["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                (
                    t["key"].as_str().unwrap().to_owned(),
                    t["value"].as_bool().unwrap(),
                )
            })
            .collect();
        let ours: Vec<(String, bool)> = v
            .tags_visible()
            .iter()
            .map(|(k, val)| (k.clone(), *val))
            .collect();
        assert_eq!(ours, tags, "{name} tags");

        for probe in row["tag_probes"].as_array().unwrap() {
            let tag = probe["tag"].as_str().unwrap();
            assert_eq!(
                v.is_tag_visible(tag),
                probe["visible"].as_bool().unwrap(),
                "{name} tag {tag}"
            );
        }

        for probe in row["quest_probes"].as_array().unwrap() {
            let id = probe["id"].as_i64().unwrap() as i32;
            let state = probe["state"].as_i64().unwrap() as i32;
            assert_eq!(
                v.is_quest_visible(id, state),
                probe["visible"].as_bool().unwrap(),
                "{name} quest {id}/{state}"
            );
            assert_eq!(
                v.is_quest_visible_exact(id, state),
                probe["exact"].as_bool().unwrap(),
                "{name} quest-exact {id}/{state}"
            );
        }

        for probe in row["quest_ex_probes"].as_array().unwrap() {
            let id = probe["id"].as_i64().unwrap() as i32;
            let key = probe["qkey"].as_str().unwrap();
            let state = probe["state"].as_i64().unwrap() as i32;
            assert_eq!(
                v.is_quest_ex_visible(id, key, state),
                probe["visible"].as_bool().unwrap(),
                "{name} questex {id}/{key}/{state}"
            );
            assert_eq!(
                v.is_quest_ex_visible_exact(id, key, state),
                probe["exact"].as_bool().unwrap(),
                "{name} questex-exact {id}/{key}/{state}"
            );
        }

        let flags = &row["flags"];
        assert_eq!(
            v.portal_in_edit_mode,
            flags["portal_in_edit_mode"].as_bool().unwrap()
        );
        assert_eq!(
            v.default_tag_visible,
            flags["default_tag_visible"].as_bool().unwrap()
        );
        assert_eq!(
            v.illuminant_cluster_visible,
            flags["illuminant_cluster_visible"].as_bool().unwrap()
        );
        assert_eq!(
            v.spring_portal_path_visible,
            flags["spring_portal_path_visible"].as_bool().unwrap()
        );
        assert_eq!(
            v.portal_range_visible,
            flags["portal_range_visible"].as_bool().unwrap()
        );
        assert_eq!(
            v.obstacle_area_visible,
            flags["obstacle_area_visible"].as_bool().unwrap()
        );
        assert_eq!(
            v.mob_hitbox_visible,
            flags["mob_hitbox_visible"].as_bool().unwrap()
        );
        assert_eq!(
            v.capture_rect_visible,
            flags["capture_rect_visible"].as_bool().unwrap()
        );
        assert_eq!(
            v.sky_whale_visible,
            flags["sky_whale_visible"].as_bool().unwrap()
        );
        assert_eq!(
            v.illuminant_cluster_path_visible,
            flags["illuminant_cluster_path_visible"].as_bool().unwrap()
        );
    }
}

#[test]
fn background_tile_mode_and_mesh_math_match() {
    let root = fixture();
    let mut cases = 0;
    for row in rows(&root, "background") {
        let ty = row["type"].as_i64().unwrap() as i32;
        let mut p = BackgroundParams {
            x: row["pos_x"].as_i64().unwrap() as i32,
            y: row["pos_y"].as_i64().unwrap() as i32,
            rx: row["rx"].as_i64().unwrap() as i32,
            ry: row["ry"].as_i64().unwrap() as i32,
            cx: row["cx"].as_i64().unwrap() as i32,
            cy: row["cy"].as_i64().unwrap() as i32,
            w: row["w"].as_bool().unwrap(),
            wx: row["wx"].as_i64().unwrap() as i32,
            wy: row["wy"].as_i64().unwrap() as i32,
            flow_x: None,
            flow_y: None,
            tile_mode: tile_mode_from_type(ty),
            flip: row["flip"].as_bool().unwrap(),
        };
        assert_eq!(
            p.tile_mode as i64,
            row["tile_mode"].as_i64().unwrap(),
            "tile_mode type {ty}"
        );
        if let Some(flow) = row.get("flow") {
            let f = ints2(flow);
            p.flow_x = Some(f[0]);
            p.flow_y = Some(f[1]);
        }

        let sprite = ints2(&row["sprite"]);
        let center = f32s2(&row["camera_center"]);
        let camera_rect = ints4(&row["camera_rect"]);
        let time = row["time"].as_i64().unwrap() as i32;

        assert_eq!(
            effective_tile_size(&p, sprite),
            (
                row["effective_cx"].as_i64().unwrap() as i32,
                row["effective_cy"].as_i64().unwrap() as i32
            ),
            "effective size type {ty}"
        );

        let position = background_position(&p, sprite, center, time);
        assert_eq!(
            bits_array(&row["position_bits"]),
            [position[0].to_bits(), position[1].to_bits()],
            "position type {ty} rect {camera_rect:?}"
        );

        if let Some(tile_rect) = row.get("tile_rect").filter(|v| !v.is_null()) {
            let (l, t, r, b) = tile_range(&p, position, camera_rect, sprite);
            let expected = ints4(tile_rect);
            assert_eq!(
                (l, t, r, b),
                (expected.x, expected.y, expected.right(), expected.bottom()),
                "tile range type {ty} rect {camera_rect:?} flip {}",
                p.flip
            );
        }
        cases += 1;
    }
    assert!(cases >= 3900, "{cases}");
}
