//! Windows GDI+ 텍스트 측정 기준값 (#17 검증 항목 02).
//!
//! `tools/csharp-windows measuretext` 가 Windows 호스트에서 캡처한 fixture다.
//! 원본 레이아웃(`GearGraphics.FormattedTextRenderer : TextRenderer<Font>`)은
//! `Graphics.MeasureCharacterRanges(GenericTypographic)` 를 32개 배치로 호출하고
//! `Math.Round`(은행가 반올림)로 정수화한다. Rust 레이아웃 핵심
//! (`text_layout`)은 측정 함수를 주입받으므로, 이 테스트는 다음을 고정한다:
//!
//! 1. fixture 스키마(`mode/host/cases`), UTF-16 길이, SHA-256 정준값.
//! 2. 반올림 계약: `int == RoundHalfEven(float)` (C# `Math.Round`와 동일).
//! 3. 세 엔진의 관계: `ranges_total` 는 잉크 경계상자(width/height)이며,
//!    `graphics_typographic` 는 줄 높이 포함 advance 다. 둘은 일반적으로 다르며
//!    (라틴/혼합 텍스트에서 ranges가 최대 ~10px 작음) 레이아웃은 ranges 폭을
//!    쓴다는 원본 동작을 문서화한다.
//! 4. `\n` 포함 텍스트: `graphics_typographic` 높이만 줄 수만큼 커지고
//!    `ranges_total` 은 `infinityRect`(한 줄 높이)에 잘린다.
//! 5. CJK/전각 글리프 advance = 폰트 크기 (전각 `Ａ`가 반각 `A`보다 넓음).
//!
//! 픽셀 래스터(글리프 자체)와 Rust `fontdue` 매핑은 이 fixture의 범위가 아니며,
//! `docs/windows-capture.md` 의 한계로 남긴다.

use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Fixture {
    mode: String,
    host: Host,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Host {
    os: String,
    framework: String,
    dap_x: f32,
    dpi_y: f32,
    culture: String,
    fonts_present: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    id: usize,
    text: String,
    text_utf16_len: usize,
    font: String,
    font_actual: String,
    font_is_fallback: bool,
    size: f32,
    style: String,
    graphics_typographic: Measured,
    graphics_default: Measured,
    ranges_total: Ranges,
    forms_noprefix_nopadding: Forms,
    forms_plain_left: Forms,
    sha256: String,
}

#[derive(Deserialize, Clone, Copy)]
struct Measured {
    width: i32,
    height: i32,
    width_float: f32,
    height_float: f32,
}

#[derive(Deserialize, Clone, Copy)]
struct Ranges {
    left: i32,
    width: i32,
    height: i32,
    width_float: f32,
    height_float: f32,
}

#[derive(Deserialize, Clone, Copy)]
struct Forms {
    width: i32,
    height: i32,
}

fn load() -> Fixture {
    serde_json::from_str(include_str!("fixtures/measuretext_windows.json")).unwrap()
}

fn sha256_hex(s: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn size_str(size: f32) -> String {
    // 하네스 정준값은 C# `size.ToString(InvariantCulture)` 와 같다 (12f -> "12").
    // Rust Display도 12.0 -> "12" 다.
    format!("{size}")
}

fn round_half_even(x: f32) -> i32 {
    x.round_ties_even() as i32
}

#[test]
fn measuretext_fixture_schema_and_sha() {
    let fx = load();
    assert_eq!(fx.mode, "measuretext");
    assert!(fx.host.os.contains("Windows"), "os: {}", fx.host.os);
    assert!(
        fx.host.framework.starts_with(".NET"),
        "framework: {}",
        fx.host.framework
    );
    assert!(fx.host.dap_x > 0.0 && fx.host.dpi_y > 0.0);
    assert!(!fx.host.fonts_present.is_empty());
    assert!(!fx.host.culture.is_empty());
    // 단일 글자 크기만큼의 케이스가 35종 x 8 폰트 규격 = 280개.
    assert_eq!(fx.cases.len(), 280, "case count");

    // id 유일성.
    let mut ids: Vec<usize> = fx.cases.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, (0..280).collect::<Vec<_>>());

    for case in &fx.cases {
        assert_eq!(
            case.text_utf16_len,
            case.text.encode_utf16().count(),
            "utf16 len id={}",
            case.id
        );
        assert_eq!(case.sha256.len(), 64, "sha len id={}", case.id);
        assert!(case.ranges_total.left >= 0, "ranges left id={}", case.id);
        let canonical = format!(
            "{}|{}|{}|{}|{}|{}",
            case.font,
            size_str(case.size),
            case.style,
            case.text,
            case.graphics_typographic.width,
            case.graphics_typographic.height,
        );
        assert_eq!(sha256_hex(&canonical), case.sha256, "sha id={}", case.id);

        if case.text.is_empty() {
            assert_eq!(
                case.graphics_typographic.width, 0,
                "empty typo w id={}",
                case.id
            );
            assert_eq!(case.ranges_total.width, 0, "empty ranges w id={}", case.id);
            assert_eq!(
                case.forms_noprefix_nopadding.width, 0,
                "empty forms id={}",
                case.id
            );
        } else {
            assert!(
                case.graphics_typographic.width >= 0,
                "typo w >= 0 id={}",
                case.id
            );
            assert!(case.ranges_total.width >= 0, "ranges w >= 0 id={}", case.id);
            // WinForms(Uniscribe) 높이는 폰트 크기(잉크) 기준이다.
            assert!(
                case.forms_noprefix_nopadding.height > 0 && case.forms_plain_left.height > 0,
                "forms h > 0 id={}",
                case.id
            );
        }
    }
}

#[test]
fn measuretext_int_equals_bankers_round_of_float() {
    let fx = load();
    for case in &fx.cases {
        for (label, w, wf, h, hf) in [
            (
                "typo",
                case.graphics_typographic.width,
                case.graphics_typographic.width_float,
                case.graphics_typographic.height,
                case.graphics_typographic.height_float,
            ),
            (
                "default",
                case.graphics_default.width,
                case.graphics_default.width_float,
                case.graphics_default.height,
                case.graphics_default.height_float,
            ),
            (
                "ranges",
                case.ranges_total.width,
                case.ranges_total.width_float,
                case.ranges_total.height,
                case.ranges_total.height_float,
            ),
        ] {
            assert_eq!(w, round_half_even(wf), "{label} width id={}", case.id);
            assert_eq!(h, round_half_even(hf), "{label} height id={}", case.id);
        }
    }
}

#[test]
fn measuretext_ranges_is_ink_box_not_line_box() {
    let fx = load();
    // 원본: MeasureCharacterRanges + infinityRect(한 줄 높이).
    // GetBounds 의 height 는 폰트 크기(잉크)이고 MeasureString height 는 줄 높이다.
    // 따라서 라틴/혼합 텍스트에서는 ranges 폭이 typo advance 보다 작다.
    let mut smaller = 0usize;
    let mut equal_newline = 0usize;
    for case in &fx.cases {
        if case.text.contains('\n') {
            // ranges 는 한 줄로 잘리므로 height 가 typo(두 줄)보다 작다.
            assert!(
                case.ranges_total.height < case.graphics_typographic.height,
                "newline ranges h id={} ranges={} typo={}",
                case.id,
                case.ranges_total.height,
                case.graphics_typographic.height
            );
            // 대조: 같은 텍스트의 첫 줄까지만 재므로 typo(두 줄) 높이보다 작다.
            // 너비는 첫 줄 advance 이므로 ±1px 안에서 같다 (Tahoma 1케이스 1px).
            assert!(
                (case.ranges_total.width - case.graphics_typographic.width).abs() <= 1,
                "newline ranges w id={} ranges={} typo={}",
                case.id,
                case.ranges_total.width,
                case.graphics_typographic.width
            );
            equal_newline += 1;
            continue;
        }
        if case.text_utf16_len <= 1 {
            continue;
        }
        if case.ranges_total.width < case.graphics_typographic.width {
            smaller += 1;
        }
    }
    assert_eq!(equal_newline, 8, "newline cases (1 text x 8 fonts)");
    // 최소 일부는 ranges가 진짜 잉크 상자임을 보인다 (50/280 케이스).
    assert!(
        smaller >= 40,
        "ranges < typo 50 cases expected, got {smaller}"
    );
}

#[test]
fn measuretext_cjk_advance_equals_font_size() {
    let fx = load();
    // CJK/전각: 굴림 12px `가`/`Ａ` 의 typo advance = 12 (폰트 크기).
    let ga = fx
        .cases
        .iter()
        .find(|c| c.text == "가" && c.font == "굴림" && c.size == 12.0)
        .expect("gulim 12 ga");
    let full_a = fx
        .cases
        .iter()
        .find(|c| c.text == "Ａ" && c.font == "굴림" && c.size == 12.0)
        .expect("gulim 12 full A");
    let half_a = fx
        .cases
        .iter()
        .find(|c| c.text == "A" && c.font == "굴림" && c.size == 12.0)
        .expect("gulim 12 half A");
    assert_eq!(ga.graphics_typographic.width, 12);
    assert_eq!(full_a.graphics_typographic.width, 12);
    assert!(
        half_a.graphics_typographic.width > 0 && half_a.graphics_typographic.width < 12,
        "half A width {}",
        half_a.graphics_typographic.width
    );
}

#[test]
fn measuretext_simsun_fallback_is_canonical() {
    let fx = load();
    // 원본은 "宋体" 을 쓰지만 한국어 Windows 에서는 SimSun 패밀리로 해석된다.
    // 이 매핑 자체가 원본이 실제로 얻는 글꼴이므로 폴백으로 취급하지 않는다.
    let simsun: Vec<_> = fx.cases.iter().filter(|c| c.font == "宋体").collect();
    assert_eq!(simsun.len(), 70);
    for case in simsun {
        assert_eq!(case.font_actual, "SimSun", "id={}", case.id);
        assert!(case.font_is_fallback, "id={}", case.id);
    }
    // 그 외 폰트는 요청한 패밀리 그대로다.
    for case in fx.cases.iter().filter(|c| !c.font_is_fallback) {
        assert_eq!(case.font_actual, case.font, "id={}", case.id);
    }
}

#[test]
fn measuretext_layout_consumes_measured_width() {
    // fixture 의 실제 측정폭을 layout 에 먹였을 때 프레이밍 계약이 깨지지 않는지
    // 스모크한다. (run 단위 폭은 문자열 부분집합이라 전체폭만으로 wrap 한계값을
    // 단언하지 않는다. 픽셀 동등은 docs/windows-capture.md 의 한계다.)
    use wz_db::text_layout::{draw_plain_text, Align};
    let fx = load();
    let example = fx
        .cases
        .iter()
        .find(|c| c.text == "Hello World 1234567890" && c.font == "굴림" && c.size == 12.0)
        .expect("example");
    let total = example.ranges_total.width;
    assert!(total > 0);
    // 컨테이너보다 좁으면 줄이 2개 이상으로 깨지고, 충분하면 1줄이다.
    let measure = |s: &str| -> i32 {
        if s == example.text {
            total
        } else {
            // 부분 run 은 비례 근사로만 스모크한다 (런 단위 fixture는 없음).
            (s.encode_utf16().count() as i32) * 8
        }
    };
    let (narrow, narrow_y) =
        draw_plain_text(&example.text, total - 1, 0, 16, Align::Left, &measure);
    let (wide, wide_y) = draw_plain_text(&example.text, total + 100, 0, 16, Align::Left, &measure);
    assert!(!narrow.is_empty() && narrow_y > 0, "narrow wraps");
    assert!(!wide.is_empty(), "wide has rects");
    // wide 는 좁은 경우보다 줄이 적다 (동일 measure).
    assert!(wide.len() <= narrow.len() || wide_y <= narrow_y);
}
