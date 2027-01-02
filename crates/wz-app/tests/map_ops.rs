//! `map.render`(#101)을 합성 데이터 루트로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx(dir: &Path) -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(dir.to_path_buf()),
    )
}

/// `Map/Map/Map1`·`Map/Tile`·`Map/Obj`·`Map/Back` 분할 팩.
fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    let (map, tile, obj, back) = corpus_builder::map_scene_pkg1();
    for (sub, name, bytes) in [
        ("Map/Map/Map1", "Map1_000.wz", map),
        ("Map/Tile", "Tile_000.wz", tile),
        ("Map/Obj", "Obj_000.wz", obj),
        ("Map/Back", "Back_000.wz", back),
    ] {
        let folder = data.join(sub);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    data
}

fn call(dir: &Path, input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(&Engine::default(), "map.render", input, &cx(dir))
}

/// 같은 함수로 그린 RGBA 와 결과.
fn render(dir: &Path, input: Value) -> Result<wz_app::ops::RenderedMap, wz_app::AppError> {
    let input: wz_app::ops::MapRenderInput = serde_json::from_value(input).unwrap();
    wz_app::ops::render_map(&Engine::default(), &input, &cx(dir))
}

/// 월드 좌표 픽셀(이미지 왼쪽 위 = `rect.left`, `rect.top`).
fn at(map: &wz_app::ops::RenderedMap, x: i32, y: i32) -> [u8; 4] {
    let (ix, iy) = (x - map.rect.left, y - map.rect.top);
    let i = ((iy * map.image.width as i32 + ix) * 4) as usize;
    map.rgba[i..i + 4].try_into().unwrap()
}

const BLUE: [u8; 4] = [0, 0, 255, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const YELLOW: [u8; 4] = [255, 255, 0, 255];
const MAGENTA: [u8; 4] = [255, 0, 255, 255];
const CYAN: [u8; 4] = [0, 255, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];

#[test]
fn map_render_draws_the_scene_in_map_render_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let input = json!({ "root": root, "path": "Map/Map/Map1/100000000.img" });
    let out = call(dir.path(), input.clone()).unwrap();
    let img = render(dir.path(), input).unwrap();

    // 범위는 맵의 VR.
    assert_eq!(
        out["rect"],
        json!({ "left": -10, "top": -10, "right": 30, "bottom": 20 })
    );
    assert_eq!((&out["width"], &out["height"]), (&json!(40), &json!(30)));
    assert_eq!(out["png"]["mime"], "image/png");
    assert_eq!(out["png"]["bytes_len"], img.image.bytes.len());
    assert_eq!(out["counts"]["objects"], 2);
    assert_eq!(out["counts"]["tiles"], 2);
    assert_eq!(out["counts"]["missing"], 1, "없는 오브젝트 세트 `nope`");
    assert!(out["counts"]["backs"].as_u64().unwrap() >= 12, "{out}");

    // 뒤 배경은 타일로 전체를 덮는다.
    assert_eq!(at(&img, -10, -10), BLUE);
    assert_eq!(at(&img, 29, 19), BLUE);
    // 같은 레이어에서 타일은 오브젝트 뒤에 그리고, 타일끼리는 z 순서(z 1 인 tile/0 이 위).
    assert_eq!(at(&img, 1, 1), GREEN, "레이어 0 오브젝트를 타일이 덮는다");
    assert_eq!(at(&img, 6, 2), GREEN);
    assert_eq!(at(&img, 10, 2), YELLOW);
    // 반전 오브젝트: origin (1,4) 가 (6-1, 4) 로 뒤집혀 (15..21, 10..14).
    assert_eq!(at(&img, 15, 10), MAGENTA);
    assert_eq!(at(&img, 20, 13), MAGENTA);
    assert_eq!(at(&img, 20, 10), CYAN);
    assert_eq!(at(&img, 22, 12), BLUE, "반전하지 않으면 19..25 가 된다");
    // 앞 배경은 맨 위.
    assert_eq!(at(&img, 25, 15), RED);
    assert_eq!(at(&img, 26, 16), RED);
}

/// GUI 맵 화면이 쓰는 타일·오브젝트 목록은 `map.render` 와 같은 자리와 순서다.
#[test]
fn map_layers_match_the_rendered_scene() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let (engine, cx) = (Engine::default(), cx(dir.path()));
    let node = wz_app::ops::read_image(&engine, &root, "Map/Map/Map1/100000000.img", &cx).unwrap();
    let map = wz_db::MapData::parse_from_node(&node);
    let layers = wz_app::ops::map_layers(&engine, &root, &map, &cx).unwrap();
    assert!(layers
        .iter()
        .all(|l| l.rgba.len() == (l.width * l.height * 4) as usize));
    let kinds: Vec<bool> = layers.iter().map(|l| l.tile).collect();
    assert_eq!(
        kinds,
        [false, true, true, false],
        "레이어마다 오브젝트, 타일"
    );
    // 반전 오브젝트는 origin 도 뒤집힌다(15..21, 10..14).
    let flipped = &layers[3];
    assert_eq!(
        (flipped.left, flipped.top, flipped.width, flipped.height),
        (15, 10, 6, 4)
    );
    assert_eq!(flipped.rgba[..4], MAGENTA);
    assert_eq!(flipped.rgba[5 * 4..6 * 4], CYAN, "왼쪽 위 점이 오른쪽으로");
    // 타일끼리는 z 순서(z 1 인 tile/0 이 뒤에 와서 위에 그려진다).
    assert_eq!(layers[1].rgba[..4], YELLOW);
    assert_eq!(layers[2].rgba[..4], GREEN);
}

#[test]
fn map_render_takes_a_rect_and_rejects_bad_ones() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path());
    let path = "Map/Map/Map1/100000000.img";
    let img = render(
        dir.path(),
        json!({ "root": root, "path": path,
                "rect": { "left": 0, "top": 0, "right": 12, "bottom": 4 } }),
    )
    .unwrap();
    assert_eq!((img.image.width, img.image.height), (12, 4));
    assert_eq!(at(&img, 0, 0), GREEN);
    assert_eq!(at(&img, 11, 3), YELLOW);

    for rect in [
        json!({ "left": 0, "top": 0, "right": 0, "bottom": 4 }),
        json!({ "left": 0, "top": 0, "right": 20_000, "bottom": 4 }),
        json!({ "left": 0, "top": 0, "right": 10_000, "bottom": 10_000 }),
    ] {
        let err = call(
            dir.path(),
            json!({ "root": root, "path": path, "rect": rect }),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{rect}");
    }
    let err = call(
        dir.path(),
        json!({ "root": root, "path": "Map/Map/Map1/999999999.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}
