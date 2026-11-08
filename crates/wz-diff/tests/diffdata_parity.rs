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
//! `Pixel` 은 아직 옮기지 않았다. arena 노드의 `PngRef` 는 이미지 기준 상대
//! 오프셋만 갖고 있어 원본 바이트 소스에 접근할 수 없기 때문이다. 대신 fixture
//! 값이 기록되어 있으므로, 나중에 arena 에 이미지 바이트 소스를 붙이면 같은
//! 파일로 바로 검증할 수 있다.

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

        // `Pixel` 은 미이식. fixture 에 값이 있으면 기록만 남긴다.
        let pixel = &results["Pixel"];
        assert!(
            pixel.is_boolean() || pixel.is_null(),
            "{name}/Pixel 은 bool 또는 null 이어야 합니다: {pixel:?}"
        );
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

#[test]
fn fixture_records_pixel_mode_gap() {
    // `Pixel` 결과가 fixture 에 실제로 들어 있는지 확인해, 나중에 구현할 때
    // 같은 파일로 검증할 수 있음을 보장한다.
    let rows = fixture();
    let pixel_cases = rows
        .iter()
        .filter(|r| r["results"]["Pixel"].is_boolean())
        .count();
    assert!(
        pixel_cases > 0,
        "fixture 에 Pixel 모드 결과가 하나도 없습니다"
    );
}
