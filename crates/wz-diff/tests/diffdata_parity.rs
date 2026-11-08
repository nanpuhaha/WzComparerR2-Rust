//! `WzFileComparer.CompareData` 파리티 — C# 실행 결과 fixture 대조.
//!
//! `crates/wz-diff/tests/fixtures/diffdata_cases.json` 은 원본 C#
//! `WzComparerR2.Comparer.WzFileComparer.CompareData` 를
//! `tools/csharp-worldmap` 의 `diffdata` 모드로 실행해 캡처한 결과다.
//! 각 케이스마다 `SizeOnly` / `SizeAndDataLength` / `Pixel` 세 정책의
//! **값 동일 여부**를 기록한다.
//!
//! 원본에서 확인한 규칙:
//! - PNG: `SizeOnly` 는 width/height, `SizeAndDataLength`(기본값)는
//!   width/height/`DataLength` 만 본다 → offset/format/scale/pages 무시
//! - Sound: `Ms` + `DataLength` (offset 무시)
//! - RawData/Video: `Length` 만 (offset 무시)
//! - Convex: 점 개수 + 좌표
//! - null 은 null 과 동일, 타입이 다르면 변경
//!
//! `Pixel` 정책은 `Wz_Png.GetRawData()` 로 zlib 압축을 푼 **원시 픽셀
//! 바이트**를 비교한다. 이 fixture 는 합성 `Wz_Png`(WzImage 없음)라 Pixel
//! 결과가 `null` 이므로, 실제 WZ 캔버스 대조는
//! `diffdata_pixel_cases.json` + `pixel_real_data_matches_csharp` 가 담당한다
//! (`WZ_DATA_ROOT` 가 없으면 skip).

use wz_core::image::{PngRef, SoundRef, Vec2, VideoRef};
use wz_db::{NodeValue, RawDataRef};

fn fixture() -> Vec<serde_json::Value> {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/diffdata_cases.json"
    ))
    .expect("diffdata_cases.json 을 읽을 수 없습니다");
    serde_json::from_str(&raw).expect("diffdata_cases.json 파싱 실패")
}

/// fixture 케이스 이름에 대응하는 (old, new) `NodeValue` 쌍을 만든다.
///
/// `None` 은 arena 의 디렉터리(값 없음)에 해당한다. WZ `Null` 노드는
/// `Some(NodeValue::Null)` 이며 `values_equal` 은 둘을 동일하게 본다.
fn case(name: &str) -> (Option<NodeValue>, Option<NodeValue>) {
    fn png(w: i32, h: i32, len: u32, format: i32, scale: u8, pages: i32, offset: u64) -> NodeValue {
        NodeValue::Canvas(PngRef {
            width: w,
            height: h,
            format,
            scale,
            pages,
            unknown1: 0,
            data_len: len,
            offset,
            sub_property: None,
        })
    }
    fn sound(offset: u64, len: u32, ms: i32) -> NodeValue {
        NodeValue::Sound(std::sync::Arc::new(SoundRef {
            offset,
            data_len: len,
            duration: ms,
            sound_decl: 0,
            major_type: [0; 16],
            sub_type: [0; 16],
            fixed_size_samples: false,
            temporal_compression: false,
            format_type: [0; 16],
            fmt_ex: Vec::new(),
        }))
    }

    match name {
        "png_flags_only" => (
            Some(png(10, 20, 100, 1, 0, 1, 0)),
            Some(png(10, 20, 100, 2, 1, 2, 999)),
        ),
        "png_size_diff" => (
            Some(png(10, 20, 100, 1, 0, 1, 0)),
            Some(png(11, 20, 100, 1, 0, 1, 0)),
        ),
        "png_len_diff" => (
            Some(png(10, 20, 100, 1, 0, 1, 0)),
            Some(png(10, 20, 101, 1, 0, 1, 0)),
        ),
        "png_format_diff" => (
            Some(png(10, 20, 100, 1, 0, 1, 0)),
            Some(png(10, 20, 100, 2, 0, 1, 0)),
        ),
        "png_scale_diff" => (
            Some(png(10, 20, 100, 1, 0, 1, 0)),
            Some(png(10, 20, 100, 1, 1, 1, 0)),
        ),
        "str_same" => (
            Some(NodeValue::Str("abc".into())),
            Some(NodeValue::Str("abc".into())),
        ),
        "str_diff" => (
            Some(NodeValue::Str("abc".into())),
            Some(NodeValue::Str("abd".into())),
        ),
        "int_same" => (Some(NodeValue::Int(7)), Some(NodeValue::Int(7))),
        "int_diff" => (Some(NodeValue::Int(7)), Some(NodeValue::Int(8))),
        "int_vs_str" => (Some(NodeValue::Int(7)), Some(NodeValue::Str("7".into()))),
        "vector_same" => (
            Some(NodeValue::Vector(Vec2 { x: 1, y: 2 })),
            Some(NodeValue::Vector(Vec2 { x: 1, y: 2 })),
        ),
        "vector_diff" => (
            Some(NodeValue::Vector(Vec2 { x: 1, y: 2 })),
            Some(NodeValue::Vector(Vec2 { x: 2, y: 1 })),
        ),
        "uol_same" => (
            Some(NodeValue::Uol("a/b".into())),
            Some(NodeValue::Uol("a/b".into())),
        ),
        "uol_diff" => (
            Some(NodeValue::Uol("a/b".into())),
            Some(NodeValue::Uol("a/c".into())),
        ),
        "sound_same" => (Some(sound(0, 1600, 500)), Some(sound(9999, 1600, 500))),
        "sound_ms_diff" => (Some(sound(0, 1600, 500)), Some(sound(0, 1600, 501))),
        "sound_len_diff" => (Some(sound(0, 1600, 500)), Some(sound(0, 1601, 500))),
        "convex_same" => (
            Some(NodeValue::Convex(
                vec![Vec2 { x: 1, y: 2 }, Vec2 { x: 3, y: 4 }].into(),
            )),
            Some(NodeValue::Convex(
                vec![Vec2 { x: 1, y: 2 }, Vec2 { x: 3, y: 4 }].into(),
            )),
        ),
        "convex_diff" => (
            Some(NodeValue::Convex(
                vec![Vec2 { x: 1, y: 2 }, Vec2 { x: 3, y: 4 }].into(),
            )),
            Some(NodeValue::Convex(
                vec![Vec2 { x: 1, y: 2 }, Vec2 { x: 3, y: 5 }].into(),
            )),
        ),
        "convex_len_diff" => (
            Some(NodeValue::Convex(vec![Vec2 { x: 1, y: 2 }].into())),
            Some(NodeValue::Convex(
                vec![Vec2 { x: 1, y: 2 }, Vec2 { x: 3, y: 4 }].into(),
            )),
        ),
        "raw_same" => (
            Some(NodeValue::RawData(RawDataRef { offset: 0, len: 64 })),
            Some(NodeValue::RawData(RawDataRef {
                offset: 9999,
                len: 64,
            })),
        ),
        "raw_len_diff" => (
            Some(NodeValue::RawData(RawDataRef { offset: 0, len: 64 })),
            Some(NodeValue::RawData(RawDataRef { offset: 0, len: 65 })),
        ),
        "video_same" => (
            Some(NodeValue::Video(VideoRef {
                offset: 0,
                len: 128,
                unknown: 0,
                sub_property: None,
            })),
            Some(NodeValue::Video(VideoRef {
                offset: 9999,
                len: 128,
                unknown: 0,
                sub_property: None,
            })),
        ),
        "video_len_diff" => (
            Some(NodeValue::Video(VideoRef {
                offset: 0,
                len: 128,
                unknown: 0,
                sub_property: None,
            })),
            Some(NodeValue::Video(VideoRef {
                offset: 0,
                len: 129,
                unknown: 0,
                sub_property: None,
            })),
        ),
        "null_null" => (None, None),
        "null_str" => (None, Some(NodeValue::Str("x".into()))),
        other => panic!("fixture 에 대응하는 Rust 케이스가 없습니다: {other}"),
    }
}

#[test]
fn values_equal_matches_csharp_compare_data() {
    use wz_diff::{values_equal, PngComparison};

    let rows = fixture();
    assert!(rows.len() >= 26, "fixture 가 너무 작다: {}", rows.len());

    let mut failures = Vec::new();
    for row in &rows {
        let name = row["name"].as_str().unwrap();
        let results = &row["results"];
        let (old, new) = case(name);

        for (mode, policy) in [
            ("SizeOnly", PngComparison::SizeOnly),
            ("SizeAndDataLength", PngComparison::SizeAndDataLength),
        ] {
            let expected = results[mode]
                .as_bool()
                .unwrap_or_else(|| panic!("{name}/{mode} 가 bool 이 아닙니다"));
            let got = values_equal(old.as_ref(), new.as_ref(), policy);
            if got != expected {
                failures.push(format!("{name}/{mode}: C# {expected} vs Rust {got}"));
            }
        }

        // PNG 가 아닌 케이스는 `Pixel` 정책에서도 동일한 규칙을 쓴다.
        let pixel = &results["Pixel"];
        assert!(
            pixel.is_boolean() || pixel.is_null(),
            "{name}/Pixel 은 bool 또는 null 이어야 합니다: {pixel:?}"
        );
        if let Some(expected) = pixel.as_bool() {
            let got = values_equal(old.as_ref(), new.as_ref(), PngComparison::Pixel);
            if got != expected {
                failures.push(format!("{name}/Pixel: C# {expected} vs Rust {got}"));
            }
        }
    }

    if !failures.is_empty() {
        panic!(
            "CompareData 파리티 실패 {}건:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

#[test]
fn png_offset_and_flags_are_ignored_in_both_modes() {
    use wz_diff::{values_equal, PngComparison};
    let (old, new) = case("png_flags_only");
    for policy in [PngComparison::SizeOnly, PngComparison::SizeAndDataLength] {
        assert!(
            values_equal(old.as_ref(), new.as_ref(), policy),
            "offset/format/scale/pages 만 다른 PNG 는 {policy:?} 에서 동일해야 합니다"
        );
    }
}

/// 합성 `Wz_Png` 는 `WzImage` 가 없어 `GetRawData()` 가 실패한다.
///
/// - width/height/format/scale 이 다르면 원본은 바이트를 읽기 **전에**
///   `false` 를 돌려준다 (fixture 값도 `false`).
/// - 전제 조건이 맞으면 `GetRawData()` 가 실패해 `null` 이 된다
///   (`png_len_diff`). Rust 는 소스가 없으면 `SizeAndDataLength` 로 축소하므로
///   이 경우만 실제 픽셀 비교가 불가능하다. 실제 데이터 대조는
///   `diffdata_pixel_cases.json` 이 담당한다.
#[test]
fn synthetic_png_pixel_preconditions_match_csharp() {
    use wz_diff::{values_equal, PngComparison};

    let rows = fixture();
    let png_rows: Vec<_> = rows
        .iter()
        .filter(|r| r["name"].as_str().unwrap().starts_with("png_"))
        .collect();
    assert!(!png_rows.is_empty(), "png_* 케이스가 없습니다");

    let mut null_cases = 0;
    for row in png_rows {
        let name = row["name"].as_str().unwrap();
        let (old, new) = case(name);
        let pixel = &row["results"]["Pixel"];
        if pixel.is_null() {
            null_cases += 1;
            continue;
        }
        let expected = pixel.as_bool().unwrap();
        assert!(
            !expected,
            "{name}: 합성 캔버스는 픽셀을 읽을 수 없으므로 Pixel=true 가 나올 수 없습니다"
        );
        assert_eq!(
            values_equal(old.as_ref(), new.as_ref(), PngComparison::Pixel),
            expected,
            "{name}/Pixel (전제 조건 불일치)"
        );
    }
    assert!(
        null_cases > 0,
        "픽셀 읽기가 불가능한 케이스(png_len_diff)가 fixture 에 있어야 합니다"
    );
}

fn pixel_fixture() -> serde_json::Value {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/diffdata_pixel_cases.json"
    ))
    .expect("diffdata_pixel_cases.json 을 읽을 수 없습니다");
    serde_json::from_str(&raw).expect("diffdata_pixel_cases.json 파싱 실패")
}

/// 인덱스 경로(`0/7/0/0`)로 캔버스를 찾는다.
///
/// `wz_core::image::Node::object_children` 은 C# `Wz_Node.Nodes` 와 같은
/// 순서(중첩 Property 는 자식으로 펼침)를 보장한다.
fn canvas_at(node: &wz_core::image::Node, index_path: &str) -> wz_core::image::PngRef {
    use wz_core::image::ImageValue;
    let mut cur = node;
    for seg in index_path.split('/') {
        let idx: usize = seg.parse().expect("인덱스 경로");
        cur = &cur.object_children()[idx];
    }
    match &cur.value {
        Some(ImageValue::Png(p)) => p.clone(),
        other => panic!("{index_path} 는 Canvas 가 아닙니다: {other:?}"),
    }
}

/// 실제 WZ 캔버스로 `Pixel` 정책을 C# 결과와 대조한다.
///
/// fixture 는 `tools/csharp-worldmap diffdata-pixel <WZ>` 로 캡처했다.
/// `WZ_DATA_ROOT` 가 없거나 `UI/UI_000.wz` 가 없으면 skip.
#[test]
fn pixel_real_data_matches_csharp() {
    use std::collections::HashMap;
    use wz_core::WzArchive;
    use wz_diff::{values_equal_with_sources, PngByteSources, PngComparison};

    let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let fixture = pixel_fixture();
    let archive_path = root.join(fixture["archive"].as_str().unwrap());
    if !archive_path.exists() {
        eprintln!("skip: {} 없음", archive_path.display());
        return;
    }

    let archive = WzArchive::open(&archive_path).unwrap();
    let mut images: HashMap<u64, wz_core::image::Node> = HashMap::new();
    fn load<'a>(
        archive: &WzArchive,
        images: &'a mut HashMap<u64, wz_core::image::Node>,
        offset: u64,
    ) -> &'a wz_core::image::Node {
        images
            .entry(offset)
            .or_insert_with(|| archive.parse_image_at(offset).expect("이미지 파싱"))
    }

    let cases = fixture["cases"].as_array().expect("cases 배열");
    assert!(cases.len() >= 4, "픽셀 케이스가 너무 적습니다");
    eprintln!(
        "pixel real-data parity: {} cases from {}",
        cases.len(),
        archive_path.display()
    );

    let mut failures = Vec::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let old_desc = &case["old"];
        let new_desc = &case["new"];

        let old_off = old_desc["image_offset"].as_u64().unwrap();
        let new_off = new_desc["image_offset"].as_u64().unwrap();
        // `PngRef` 를 복사해 두어 이미지 캐시의 가변 차용을 즉시 끝낸다.
        let old_png = {
            let node = load(&archive, &mut images, old_off);
            canvas_at(node, old_desc["index_path"].as_str().unwrap())
        };
        let new_png = {
            let node = load(&archive, &mut images, new_off);
            canvas_at(node, new_desc["index_path"].as_str().unwrap())
        };

        // 오프셋/인덱스 경로가 C# 디스크립터와 같은 캔버스를 가리키는지 확인.
        for (label, png, desc) in [("old", &old_png, old_desc), ("new", &new_png, new_desc)] {
            let expected = (
                desc["width"].as_i64().unwrap() as i32,
                desc["height"].as_i64().unwrap() as i32,
                desc["format"].as_i64().unwrap() as i32,
                desc["scale"].as_u64().unwrap() as u8,
                desc["data_len"].as_u64().unwrap() as u32,
            );
            let got = (png.width, png.height, png.format, png.scale, png.data_len);
            if got != expected {
                failures.push(format!(
                    "{name}/{label}: 디스크립터 불일치, C# {expected:?} vs Rust {got:?}"
                ));
            }
        }

        let old_val = NodeValue::Canvas(old_png);
        let new_val = NodeValue::Canvas(new_png);
        let sources = PngByteSources::new(Some(archive.source()), Some(archive.source()));

        for (mode, policy) in [
            ("SizeOnly", PngComparison::SizeOnly),
            ("SizeAndDataLength", PngComparison::SizeAndDataLength),
            ("Pixel", PngComparison::Pixel),
        ] {
            let expected = case["results"][mode]
                .as_bool()
                .unwrap_or_else(|| panic!("{name}/{mode} 가 bool 이 아닙니다"));
            let got = values_equal_with_sources(Some(&old_val), Some(&new_val), policy, sources)
                .unwrap_or_else(|e| panic!("{name}/{mode} 오류: {e}"));
            if got != expected {
                failures.push(format!("{name}/{mode}: C# {expected} vs Rust {got}"));
            }
        }
    }

    if !failures.is_empty() {
        panic!(
            "실제 WZ Pixel 파리티 실패 {}건:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}
