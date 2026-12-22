//! `map.minimap`(#114)을 합성 데이터 루트로 확인한다.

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

/// `Map/Map/Map1`·`Map/MapHelper`·`UI`·`Npc`·`Mob`·`String` 분할 팩(폰트는 고를 수 있다).
fn data_root(dir: &Path, with_ui: bool, font: Option<&[u8]>) -> PathBuf {
    let data = dir.join("Data");
    let packs = corpus_builder::minimap_pkg1();
    let mut files = vec![
        ("Map/Map/Map1/Map1_000.wz", packs.map),
        ("Map/Map_000.wz", packs.helper),
        ("Npc/Npc_000.wz", packs.npc),
        ("Mob/Mob_000.wz", packs.mob),
        ("String/String_000.wz", corpus_builder::world_strings_pkg1()),
    ];
    if with_ui {
        files.push(("UI/UI_000.wz", packs.ui));
    }
    if let Some(font) = font {
        files.push(("Etc/Etc_000.wz", corpus_builder::font_etc_pkg1(font)));
    }
    for (rel, bytes) in files {
        let path = data.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    data
}

/// 운영체제 기본 TrueType 폰트(Linux DejaVu, macOS·Windows Arial).
fn system_font() -> Option<Vec<u8>> {
    [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok())
}

fn call(dir: &Path, input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(&Engine::default(), "map.minimap", input, &cx(dir))
}

fn render(dir: &Path, input: Value) -> wz_app::ops::RenderedMinimap {
    let input: wz_app::ops::MinimapRenderInput = serde_json::from_value(input).unwrap();
    wz_app::ops::render_minimap(&Engine::default(), &input, &cx(dir)).unwrap()
}

fn at(img: &wz_app::ops::RenderedMinimap, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.image.width + x) * 4) as usize;
    img.rgba[i..i + 4].try_into().unwrap()
}

const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const GRAY: [u8; 4] = [128, 128, 128, 255];
const MAGENTA: [u8; 4] = [255, 0, 255, 255];
const YELLOW: [u8; 4] = [255, 255, 0, 255];
const ORANGE: [u8; 4] = [255, 128, 0, 255];
const CYAN: [u8; 4] = [0, 255, 255, 255];

#[test]
fn map_minimap_draws_frame_canvas_icons_and_mark() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), true, None);
    let input = json!({ "root": root, "path": "Map/Map/Map1/100000000.img" });
    let out = call(dir.path(), input.clone()).unwrap();
    let img = render(dir.path(), input);

    // 캔버스 20x20 + 여백(위 4·아래 3·왼쪽 2·오른쪽 2). 폰트가 없으니 제목 폭은 0 이다.
    assert_eq!((&out["width"], &out["height"]), (&json!(24), &json!(27)));
    assert_eq!(
        out["area"],
        json!({ "left": 2, "top": 4, "width": 20, "height": 20 })
    );
    assert_eq!(out["canvas"], json!([20, 20]));
    assert_eq!(out["street_name"], "Victoria Road");
    assert_eq!(out["map_name"], "Henesys");
    assert_eq!(out["names_drawn"], false);
    assert_eq!(out["mark"], true);
    // 포탈·NPC·몹 셋은 그리고, 상점 NPC 는 `shop` 텍스처가 없어 건너뛴다.
    assert_eq!(out["icons"], 3);
    assert_eq!(out["missing_icons"], 1);
    assert_eq!(out["png"]["mime"], "image/png");
    assert_eq!(out["png"]["bytes_len"], img.image.bytes.len());

    // 프레임: 마크가 있으니 `nw`(빨강), 위 변 흰색, 왼쪽 초록, 아래 파랑.
    assert_eq!(at(&img, 0, 0), RED);
    assert_eq!(at(&img, 12, 1), WHITE);
    assert_eq!(at(&img, 23, 0), RED);
    assert_eq!(at(&img, 0, 10), GREEN);
    assert_eq!(at(&img, 23, 10), GREEN);
    assert_eq!(at(&img, 0, 26), BLUE);
    assert_eq!(at(&img, 12, 26), BLUE);

    // 맵 영역: 불투명 회색 캔버스(가운데 정렬, 오프셋 0).
    assert_eq!(at(&img, 3, 5), GRAY);
    // 포탈 (0,0) → 캔버스 (10,10) → 영역 (9,4) 3x3.
    assert_eq!(at(&img, 11, 8), MAGENTA);
    assert_eq!(at(&img, 13, 10), MAGENTA);
    // NPC (50,0) → 캔버스 (15,10) → 영역 (14,4) 2x2.
    assert_eq!(at(&img, 16, 8), YELLOW);
    // 몹 (0,30) → 캔버스 (10,16) → 영역 (9,10) 2x2.
    assert_eq!(at(&img, 11, 14), ORANGE);
    // 지도 마크 (7,17) 3x3 은 맵 영역 위에 그린다.
    assert_eq!(at(&img, 8, 18), CYAN);
}

#[test]
fn map_minimap_mirror_and_missing_frame() {
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), true, None);
    let img = render(
        dir.path(),
        json!({ "root": root, "path": "Map/Map/Map1/100000000.img", "mirror": true }),
    );
    assert_eq!(at(&img, 0, 0), YELLOW, "MaxMapMirror/nw");

    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), false, None);
    let err = call(
        dir.path(),
        json!({ "root": root, "path": "Map/Map/Map1/100000000.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    assert!(err.message.contains("MiniMap/MaxMap"), "{}", err.message);

    let err = call(
        dir.path(),
        json!({ "root": root, "path": "Map/Map/Map1/999999999.img" }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn map_minimap_widens_for_the_titles_with_the_game_font() {
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = data_root(dir.path(), true, Some(&font));
    let out = call(
        dir.path(),
        json!({ "root": root, "path": "Map/Map/Map1/100000000.img" }),
    )
    .unwrap();
    assert_eq!(out["names_drawn"], true, "{out}");
    // 제목은 x 48 에서 시작하므로 창이 캔버스보다 넓어진다.
    let width = out["width"].as_u64().unwrap();
    assert!(width > 48 + 30, "{out}");
    assert_eq!(out["area"]["width"].as_u64().unwrap(), width - 4);
}
