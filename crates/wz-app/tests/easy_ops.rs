//! `archive.easy_compare`(#97)을 합성 WZ 파일로 확인한다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use wz_app::{ArtifactPolicy, Engine, ErrorCode, OpContext, Registry};

fn cx(dir: &Path) -> OpContext {
    OpContext::new(
        Arc::new(AtomicBool::new(false)),
        ArtifactPolicy::new(dir.join("artifacts")),
    )
}

/// 시험이 동시에 돌면 다른 시험의 임시 폴더가 "남은 폴더" 검사에 걸리므로 연산 호출을 한 줄로 세운다.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn call(dir: &Path, input: Value) -> Result<Value, wz_app::AppError> {
    Registry::builtin().dispatch(&Engine::default(), "archive.easy_compare", input, &cx(dir))
}

fn base64_decode(text: &str) -> Vec<u8> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for byte in text.bytes().filter(|b| *b != b'=') {
        acc = (acc << 6) | T.iter().position(|c| *c == byte).unwrap() as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[test]
fn easy_compare_returns_the_report_files_as_artifacts() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old").join("Item_000.wz");
    let new = dir.path().join("new").join("Item_000.wz");
    for (path, bytes) in [
        (&old, corpus_builder::models_pkg1()),
        (&new, corpus_builder::outlink_mob_pkg1().0),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let out = call(dir.path(), json!({ "old": old, "new": new })).unwrap();

    // 같은 함수로 폴더에 쓴 것과 집계·파일 목록이 같다(시각만 다르다).
    let folder = dir.path().join("report");
    std::fs::create_dir_all(&folder).unwrap();
    let summary = wz_app::ops::easy_compare(
        &old,
        &new,
        &folder,
        &wz_diff::FixedClock("2026-01-01 00:00:00.000".into()),
        &wz_app::ops::EasyImageOptions::default(),
        None,
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(out["kind"], summary.kind);
    assert_eq!(out["pages"], serde_json::to_value(&summary.pages).unwrap());
    let page = &summary.pages[0];
    assert!(page.changed + page.added + page.removed > 0, "{page:?}");

    let names: Vec<&str> = out["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["index.html", "style.css", page.file.as_str()]);
    for file in out["files"].as_array().unwrap() {
        let name = file["name"].as_str().unwrap();
        let bytes = base64_decode(file["content"]["location"]["base64"].as_str().unwrap());
        let on_disk = std::fs::read(folder.join(name)).unwrap();
        if name == "style.css" {
            assert_eq!(bytes, on_disk);
        } else {
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.contains("<html"), "{name}");
        }
        assert_eq!(
            file["content"]["mime"],
            if name == "style.css" {
                "text/css"
            } else {
                "text/html"
            }
        );
    }
    // 같은 입력을 다시 비교하면 같은 산출물이 나온다(보고서 시각 = 입력 수정 시각).
    let again = call(dir.path(), json!({ "old": old, "new": new })).unwrap();
    assert_eq!(again["files"], out["files"]);
    let stamp = wz_diff::FixedClock::at(
        [&old, &new]
            .iter()
            .map(|p| std::fs::metadata(p).unwrap().modified().unwrap())
            .max()
            .unwrap(),
    )
    .0;
    let stamped = out["files"].as_array().unwrap().iter().any(|file| {
        let bytes = base64_decode(file["content"]["location"]["base64"].as_str().unwrap());
        String::from_utf8_lossy(&bytes).contains(&stamp)
    });
    assert!(stamped, "{stamp}");

    // 임시 폴더를 남기지 않는다.
    let leftover = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(&format!("wz-easy-{}-", std::process::id()))
        });
    assert!(!leftover);
}

#[test]
fn easy_compare_errors() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Item_000.wz");
    std::fs::write(&wz, corpus_builder::models_pkg1()).unwrap();
    let err = call(
        dir.path(),
        json!({ "old": wz, "new": dir.path().join("missing.wz") }),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");
    let err = call(dir.path(), json!({ "old": wz, "new": dir.path() })).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");
}

/// `Etc_000.wz` 두 버전(`corpus_builder::easy_png_pkg1`)을 `dir/old`·`dir/new` 에 둔다.
fn png_pair(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let old = dir.join("old").join("Etc_000.wz");
    let new = dir.join("new").join("Etc_000.wz");
    for (path, newer) in [(&old, false), (&new, true)] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, corpus_builder::easy_png_pkg1(newer)).unwrap();
    }
    (old, new)
}

/// PNG 헤더(IHDR)의 크기.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let be = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    (be(16), be(20))
}

#[test]
fn easy_compare_outputs_changed_canvases_and_sounds() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = png_pair(dir.path());
    let out = call(
        dir.path(),
        json!({
            "old": old, "new": new,
            "output_png": true, "output_added_img": true, "output_removed_img": true,
        }),
    )
    .unwrap();
    let files: Vec<(&str, Vec<u8>)> = out["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap(),
                base64_decode(f["content"]["location"]["base64"].as_str().unwrap()),
            )
        })
        .collect();
    let names: Vec<&str> = files.iter().map(|(n, _)| *n).collect();
    // 원본 `OutputNodeValue` 이름 규칙: `<파일까지의 경로(FullPathToFile)를 . 로>_<new|old>.png`, `_Canvas` 가 든
    // 이름은 하위 폴더, 펼친 추가·제거 이미지는 열 0(`_new`).
    assert_eq!(
        names,
        [
            "index.html",
            "style.css",
            "Etc.html",
            "Etc_files/Etc_000.a.img.added_new.png",
            "Etc_files/Etc_000.a.img.bgm_new.mp3",
            "Etc_files/Etc_000.a.img.bgm_old.mp3",
            "Etc_files/Etc_000.a.img.change_new.png",
            "Etc_files/Etc_000.a.img.change_old.png",
            "Etc_files/Etc_000.a.img.removed_old.png",
            "Etc_files/Etc_000.fresh.img.y_new.png",
            "Etc_files/Etc_000.gone.img.x_new.png",
            "Etc_files/_Canvas/Etc_000._Canvas.img.c_new.png",
            "Etc_files/_Canvas/Etc_000._Canvas.img.c_old.png",
        ]
    );
    let file = |name: &str| &files.iter().find(|(n, _)| *n == name).unwrap().1;
    assert_eq!(
        png_size(file("Etc_files/Etc_000.a.img.change_new.png")),
        (3, 3)
    );
    assert_eq!(
        png_size(file("Etc_files/Etc_000.a.img.change_old.png")),
        (2, 2)
    );
    assert_eq!(
        png_size(file("Etc_files/_Canvas/Etc_000._Canvas.img.c_new.png")),
        (4, 4)
    );
    // 빠진 이미지(`gone.img`)는 이전 파일에서 푼다.
    assert_eq!(
        png_size(file("Etc_files/Etc_000.gone.img.x_new.png")),
        (2, 2)
    );
    assert!(!file("Etc_files/Etc_000.a.img.bgm_new.mp3").is_empty());
    let page = String::from_utf8(file("Etc.html").clone()).unwrap();
    for link in [
        "<img src=\"Etc_files/Etc_000.a.img.change_new.png\" />",
        "<audio controls src=\"Etc_files/Etc_000.a.img.bgm_old.mp3\"",
    ] {
        assert!(page.contains(link), "{link}");
    }
    assert_eq!(
        out["assets"],
        json!({ "written": 10, "bytes": out["assets"]["bytes"], "skipped": 0, "failed": 0 })
    );
    let total: u64 = files[3..].iter().map(|(_, b)| b.len() as u64).sum();
    assert_eq!(out["assets"]["bytes"], total);

    // 해시 이름: 노드 경로의 MD5.
    let hashed = call(
        dir.path(),
        json!({ "old": old, "new": new, "output_png": true, "hash_png_file_name": true }),
    )
    .unwrap();
    let hashed: Vec<&str> = hashed["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["name"].as_str())
        .filter(|n| n.ends_with(".png"))
        .collect();
    assert!(
        hashed.contains(&"Etc_files/f2edcd4013d8708a0cc7a04b666bf56b_new.png"),
        "{hashed:?}"
    );
}

#[test]
fn easy_compare_limits_asset_files() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = png_pair(dir.path());
    let out = dir.path().join("report");
    std::fs::create_dir_all(&out).unwrap();
    let summary = wz_app::ops::easy_compare(
        &old,
        &new,
        &out,
        &wz_diff::FixedClock("2026-01-01 00:00:00.000".into()),
        &wz_app::ops::EasyImageOptions {
            output_png: true,
            output_added_img: true,
            output_removed_img: true,
            hash_png_file_name: false,
            ..Default::default()
        },
        Some(wz_app::ops::AssetLimits {
            max_files: 3,
            max_bytes: u64::MAX,
        }),
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(summary.assets.written, 3);
    assert_eq!(summary.assets.skipped, 7);
    assert_eq!(summary.assets.failed, 0);

    // 옵션 없이는 이전처럼 HTML 만 쓴다.
    let plain = dir.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let summary = wz_app::ops::easy_compare(
        &old,
        &new,
        &plain,
        &wz_diff::FixedClock("2026-01-01 00:00:00.000".into()),
        &wz_app::ops::EasyImageOptions::default(),
        Some(wz_app::ops::AssetLimits::ARTIFACTS),
        &cx(dir.path()),
    )
    .unwrap();
    assert_eq!(summary.assets, wz_app::ops::EasyAssetCounts::default());
    assert!(!plain.join("Etc_files").exists());
}

/// `tooltips` 를 주면 바뀐 행에서 원본 정규식으로 툴팁 ID 를 모아 `tooltip_ids` 로 돌려준다(#174).
#[test]
fn easy_compare_collects_tooltip_ids() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old").join("String_000.wz");
    let new = dir.path().join("new").join("String_000.wz");
    for (path, bytes) in [
        (&old, corpus_builder::strings_pkg1()),
        (&new, corpus_builder::world_strings_pkg1()),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let run = |extra: Value| {
        let mut input =
            json!({ "old": old, "new": new, "output_added_img": true, "output_removed_img": true });
        for (k, v) in extra.as_object().unwrap() {
            input[k] = v.clone();
        }
        call(dir.path(), input).unwrap()
    };
    let out = run(json!({ "tooltips": ["all"] }));
    // 나눈 파일(`String_000`)도 원본 Base 비교처럼 `String\…` 로 본다. 빠진 `Eqp.img`·바뀐
    // `Mob.img`·더해진 `Map.img`·`Npc.img`·`Skill.img` 의 행에서 모은다.
    let ids = &out["tooltip_ids"];
    assert_eq!(ids["gear"], json!([1302000]), "{out}");
    assert_eq!(ids["mob"], json!([100100, 100101, 8800000]), "{out}");
    assert_eq!(ids["map"], json!([100000000]), "{out}");
    assert_eq!(ids["npc"], json!([1002000]), "{out}");
    assert_eq!(ids["skill"], json!([1001003]), "{out}");
    // 고른 종류만.
    let out = run(json!({ "tooltips": ["npc", "skill"] }));
    let ids = &out["tooltip_ids"];
    assert_eq!(
        (ids["npc"].clone(), ids["skill"].clone(), ids["mob"].clone()),
        (json!([1002000]), json!([1001003]), json!([]))
    );
    // 주지 않으면 없다.
    assert!(run(json!({})).get("tooltip_ids").is_none());
}

/// 하위 폴더 분할 팩(`Map1_000.wz`)은 쪽마다 논리 경로(`Map\Map\Map1\…`)를 찾아 맵 ID 를 모은다.
/// 한쪽 팩은 가운데 `Map/Map` 에 자기 팩이 없고 `Map/Map_000.wz` 만 있는 배치(`map_minimap_cli` 와 같다), 다른 쪽은 따로 떼어
/// 둔 파일이라 논리 경로를 모른다(그 쪽 행은 맵 정규식에 맞지 않는다).
#[test]
fn easy_compare_finds_map_ids_in_nested_split_packs() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("Data/Map/Map/Map1/Map1_000.wz");
    let loose = dir.path().join("loose/Map1_000.wz");
    let helper = dir.path().join("Data/Map/Map_000.wz");
    for (path, bytes) in [
        (&nested, corpus_builder::models_pkg1()),
        (&loose, corpus_builder::minimap_pkg1().map),
        (&helper, corpus_builder::minimap_pkg1().helper),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    // 중첩 팩에만 있는 이미지(`Map\Map\Map1\100.img` …)가 옛 쪽이면 빠진 이미지, 새 쪽이면 더한 이미지.
    for (old, new) in [(&nested, &loose), (&loose, &nested)] {
        let out = call(
            dir.path(),
            json!({ "old": old, "new": new, "tooltips": ["map"],
                    "output_added_img": true, "output_removed_img": true }),
        )
        .unwrap();
        assert_eq!(
            out["tooltip_ids"]["map"],
            json!([100, 200, 1002000, 1302000, 8800000]),
            "{out}"
        );
    }
}

/// 맵 이미지 `100000000.img` 하나. `barrier` 가 다르면 크기도 달라 바뀐 이미지가 된다(합성
/// 팩은 체크섬이 모두 0 이다). 바뀐 `info/barrier` 행은 원본 맵 정규식(`MapInfo`)에 맞는다.
fn one_map_pkg1(barrier: i32) -> Vec<u8> {
    let mut b = corpus_builder::WzBuilder::new();
    let root = b.root_property_begin();
    let info = b.property_begin("info");
    b.value_int("barrier", barrier);
    b.value_string("bgm", &"x".repeat(barrier as usize));
    b.property_end(info, 2);
    b.root_property_end(root, 1);
    corpus_builder::pkg1_with_images(&[("100000000.img", &b.into_vec())])
}

/// 파일 이름이 다른 두 파일(중첩 분할 팩과 이름을 바꾼 파일)의 같은 이미지가 바뀌면, 쪽마다 제
/// 경로로 본다(옛 쪽이 새 쪽 이름을 빌려 맵 ID 를 놓치지 않는다). 소문자 폴더 배치도 같다.
#[test]
fn easy_compare_reads_each_side_path_for_a_changed_image() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("Data/Map/Map/Map1/Map1_000.wz");
    let renamed = dir.path().join("loose/Renamed.wz");
    let lower = dir.path().join("lower/map/map/map1/map1_000.wz");
    for (path, bytes) in [
        (&nested, one_map_pkg1(1)),
        (&dir.path().join("Data/Map/Map_000.wz"), one_map_pkg1(9)),
        (&renamed, one_map_pkg1(2)),
        (&lower, one_map_pkg1(3)),
        (&dir.path().join("lower/map/map_000.wz"), one_map_pkg1(9)),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    for (old, new) in [(&nested, &renamed), (&renamed, &nested), (&renamed, &lower)] {
        let out = call(
            dir.path(),
            json!({ "old": old, "new": new, "tooltips": ["map"] }),
        )
        .unwrap();
        assert_eq!(
            out["tooltip_ids"]["map"],
            json!([100000000]),
            "{old:?} {new:?} {out}"
        );
    }
}

/// 툴팁 시험 데이터 루트(`tooltip_image_ops.rs` 와 같은 팩). `mob` 이 거짓이면 `Mob` 을 뺀다.
fn tooltip_root(dir: &Path, strings: Vec<u8>, mob: bool, font: &[u8]) -> std::path::PathBuf {
    let mut packs = vec![
        ("Npc/Npc_000.wz", corpus_builder::models_pkg1()),
        ("Map/Map/Map1/Map1_000.wz", corpus_builder::models_pkg1()),
        ("String/String_000.wz", strings),
        ("Etc/Etc_000.wz", corpus_builder::mob_location_pkg1()),
        ("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(font)),
        ("Skill/Skill_000.wz", corpus_builder::models_pkg1()),
        (
            "Quest/QuestData/QuestData_000.wz",
            corpus_builder::quests_pkg1(),
        ),
        (
            "Character/Weapon/Weapon_000.wz",
            corpus_builder::models_pkg1(),
        ),
    ];
    if mob {
        packs.push(("Mob/Mob_000.wz", corpus_builder::models_pkg1()));
    }
    for (rel, bytes) in packs {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    dir.to_path_buf()
}

/// 운영체제 기본 TrueType 폰트(Linux DejaVu, macOS·Windows Arial).
fn system_font() -> Option<Vec<u8>> {
    let font = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok());
    // CI 에서는 꼭 있어야 한다(없으면 그림 시험이 조용히 빠진다).
    assert!(
        font.is_some() || std::env::var_os("CI").is_none(),
        "CI 에 시험 폰트가 없다"
    );
    font
}

/// `old_root`·`new_root` 를 주면 모은 ID 의 툴팁을 `<종류> 툴팁/` 그림으로 낸다(원본 `SaveTooltips`).
#[test]
fn easy_compare_draws_tooltips_from_the_data_roots() {
    let Some(font) = system_font() else {
        return;
    };
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let old_root = tooltip_root(
        &dir.path().join("old"),
        corpus_builder::strings_pkg1(),
        false,
        &font,
    );
    let new_root = tooltip_root(
        &dir.path().join("new"),
        corpus_builder::world_strings_pkg1(),
        true,
        &font,
    );
    let out = call(
        dir.path(),
        json!({
            "old": old_root.join("String/String_000.wz"),
            "new": new_root.join("String/String_000.wz"),
            "output_added_img": true,
            "output_removed_img": true,
            "tooltips": ["all"],
            "old_root": old_root,
            "new_root": new_root,
        }),
    )
    .unwrap();
    // 장비·맵·스킬은 두 쪽에, 몬스터 8800000 은 새 쪽에만 있다. 100100·100101 은 어느 쪽에도
    // 이미지가 없고, NPC 는 그릴 렌더러가 없다.
    assert_eq!(
        out["tooltip_images"],
        json!({ "written": 4, "bytes": out["tooltip_images"]["bytes"], "missing": 2,
                "unsupported": 1, "skipped": 0, "failed": 0,
                "folders": ["스킬 툴팁", "장비 툴팁", "맵 툴팁", "몬스터 툴팁"] })
    );
    let pictures: Vec<(&str, (u32, u32))> = out["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["name"].as_str().unwrap().contains(" 툴팁/"))
        .map(|f| {
            let bytes = base64_decode(f["content"]["location"]["base64"].as_str().unwrap());
            let (w, h, _) = wz_image::decode_png_rgba8(&bytes).unwrap();
            (f["name"].as_str().unwrap(), (w, h))
        })
        .collect();
    let names: Vec<&str> = pictures.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        names,
        [
            "맵 툴팁/맵_100000000_변경.png",
            "몬스터 툴팁/몬스터_8800000_추가.png",
            "스킬 툴팁/스킬_1001003[검사]_변경.png",
            "장비 툴팁/장비_1302000[한손검]_변경.png",
        ]
    );
    // `변경` 은 옛·새 그림을 나란히 붙인다(툴팁 한 장은 너비 160 이상).
    for (name, (w, _)) in &pictures {
        if name.ends_with("_변경.png") {
            assert!(*w >= 320, "{name}: {w}");
        } else {
            assert!(*w >= 160, "{name}: {w}");
        }
    }
    // 데이터 루트는 둘 다, 그리고 `tooltips` 와 함께.
    let base = json!({
        "old": old_root.join("String/String_000.wz"),
        "new": new_root.join("String/String_000.wz"),
    });
    for extra in [
        json!({ "tooltips": ["all"], "old_root": old_root }),
        json!({ "old_root": old_root, "new_root": new_root }),
    ] {
        let mut input = base.clone();
        for (k, v) in extra.as_object().unwrap() {
            input[k] = v.clone();
        }
        assert_eq!(
            call(dir.path(), input).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }
}
