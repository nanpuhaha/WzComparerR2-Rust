//! Windows WinForms `DrawToBitmap` 결합 텍스처 기준값 (#17 검증 항목 04).
//!
//! `tools/csharp-windows controlbitmap` 가 Windows 호스트에서 캡처한
//! fixture다. 공통 프레임 320x240, 6종 컨트롤(panel/button/tabcontrol/
//! listbox/animationview/label) × 4개 조건(opaque_background /
//! transparent_background / double_buffered / highcontrast_proxy).
//!
//! 이 테스트가 고정하는 것:
//! 1. fixture 스키마(`mode/host/cases`), 크기(320x240), SHA-256 회귀
//!    (하네스가 픽셀 바이트 행 단위로 해싱한 값; PNG는 커밋되지 않음).
//! 2. 조건 분리: 불투명 조건은 `a_mean == 255`, 투명 조건은
//!    `transparent_ratio > 0.9` 이고 `a_mean` 이 크게 떨어진다.
//! 3. premultiplied 문서화 assertion: GDI+ 32bppArgb 비트맵은
//!    premultiplied 저장이라 투명 픽셀의 RGB는 0이다. 투명 라벨
//!    케이스(`r_mean == g_mean == b_mean == 0`, `a_mean > 0`)와
//!    투명 패널의 채널 평균 붕괴(불투명 패널의 1/4 미만)로 이를 확인한다.
//!    Rust `sprite_compose` 의 non-premultiplied 입력과 직접 비교하지
//!    않으며 픽셀 동일도 주장하지 않는다.
//! 4. 애니메이션 프레임/FlatStyle 차이는 sha가 서로 다르다.
//! 5. fixture 프레임 크기(320x240)는 `sprite_compose` 캔버스 크기로
//!    그대로 쓸 수 있다(스모크 — 픽셀 동일 주장이 아님).
//!
//! 한계(하네스 측 실측): 폼 `Visible=false` 에서는 자식 컨트롤이
//! 렌더링되지 않으므로 불투명 외 조건은 화면 밖 `Show()` 로 캡처하고,
//! 투명 조건은 `Show()` 시 부모 배경과 합성되어 알파가 사라지므로
//! `Visible=false` + 루트 자체 `OnPaint` 로 캡처한다. HighContrast 는
//! 프로세스 내 테마 토글이 불가해 `SystemColors.HighContrast*` 대리색
//! 케이스다. 자세한 한계는 `tools/csharp-windows/ControlBitmapCapture.cs`
//! 와 `docs/windows-capture.md` 참조.

use serde::Deserialize;
use std::collections::HashSet;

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
    kind: String,
    condition: String,
    width: u32,
    height: u32,
    sha256: String,
    alpha_stats: AlphaStats,
    error: Option<String>,
    note: Option<String>,
}

#[derive(Deserialize, Clone, Copy)]
struct AlphaStats {
    transparent_ratio: f64,
    r_mean: f64,
    g_mean: f64,
    b_mean: f64,
    a_mean: f64,
}

fn load() -> Fixture {
    serde_json::from_str(include_str!("fixtures/controlbitmap_windows.json")).unwrap()
}

/// Windows 호스트(10.0.26200, .NET 8.0.33, DPI 96, ko-KR)에서 캡처한
/// 픽셀 바이트 SHA-256 회귀값. 호스트/폰트가 바뀌면 sha가 바뀔 수
/// 있으므로 재캡처 시 이 표도 함께 갱신한다.
const EXPECTED_SHA: [&str; 12] = [
    "ff69a0271e2aec8fdd0a280ffbe8a17075a3acea4f49346995bf4a0f1dcb71b4",
    "1e0dabf0a675b40d78badcd8e96701bd699b6be3f5a21ad75d53e0c825a04809",
    "cbbe196ef9617ade468ec26e492e0754cbedbc7d17b2b15af7188e81be5eb745",
    "0e71d40b749a7f9dc70b8372c3df3d934c994d7dd0164a890cc50277f7c1a4ac",
    "b62dba2f80406f90b0c51ef853701276fcbeeb64b4b33442f3d2dcca548fd950",
    "cbea24b83d9defce92163ab35188b75d5bf88749ddd6387d1a0d99cbef34d8b7",
    "e09897364ff0d680233f24edcb4d1577c52a655c0002cd113e31d2c7eb2f2a63",
    "299249e8b6d0a3b08ed528eb826fe16e2c7c59330b2fc3c1c7b0624f12567c3b",
    "f3257c255ec8e3d227e4bf7a57916cc721954626d83d64750713b958eebad85b",
    "308b38bb9b834b6fd9bdfcbef997a52ca6ac6f5dd8a4be02d959377d384a842e",
    "ca5e946d48ce325f7bc5cd578f4d6a772e5329427cdd7f0f23c3d0ec3cdb3af4",
    "bbffeb89215b5e5dd4ffc7caa35d4a20b60691b8bd62b0165b8d336d5d7dd4c6",
];

#[test]
fn controlbitmap_fixture_schema_and_sha() {
    let fx = load();
    assert_eq!(fx.mode, "controlbitmap");
    assert!(fx.host.os.contains("Windows"), "os: {}", fx.host.os);
    assert!(
        fx.host.framework.starts_with(".NET"),
        "framework: {}",
        fx.host.framework
    );
    assert!(fx.host.dap_x > 0.0 && fx.host.dpi_y > 0.0);
    assert!(!fx.host.fonts_present.is_empty());
    assert!(!fx.host.culture.is_empty());
    assert_eq!(fx.cases.len(), 12, "case count");

    // id 유일성 0..12.
    let mut ids: Vec<usize> = fx.cases.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, (0..12).collect::<Vec<_>>());

    // 6종 컨트롤 이상.
    let kinds: HashSet<&str> = fx.cases.iter().map(|c| c.kind.as_str()).collect();
    assert!(kinds.len() >= 5, "kinds: {kinds:?}");
    for kind in ["panel", "button", "tabcontrol", "listbox", "animationview"] {
        assert!(kinds.contains(kind), "missing kind {kind}");
    }

    for case in &fx.cases {
        assert!(
            case.error.is_none(),
            "case {} error: {:?}",
            case.id,
            case.error
        );
        assert_eq!(case.width, 320, "width id={}", case.id);
        assert_eq!(case.height, 240, "height id={}", case.id);
        assert_eq!(case.sha256.len(), 64, "sha len id={}", case.id);
        assert_eq!(
            case.sha256, EXPECTED_SHA[case.id],
            "sha regression id={}",
            case.id
        );
        let s = &case.alpha_stats;
        assert!(
            (0.0..=1.0).contains(&s.transparent_ratio),
            "tr id={}",
            case.id
        );
        for (label, v) in [
            ("r", s.r_mean),
            ("g", s.g_mean),
            ("b", s.b_mean),
            ("a", s.a_mean),
        ] {
            assert!(
                (0.0..=255.0).contains(&v),
                "{label}_mean id={} v={v}",
                case.id
            );
        }
    }

    // 전 케이스 sha 유일: 자식이 실제로 그려졌다는 증거
    // (Visible=false 캡처였다면 1~4번이 배경색 하나로 동일해진다).
    let shas: HashSet<&str> = fx.cases.iter().map(|c| c.sha256.as_str()).collect();
    assert_eq!(shas.len(), fx.cases.len(), "all case shas distinct");
}

#[test]
fn controlbitmap_conditions_separated() {
    let fx = load();
    let conditions: HashSet<&str> = fx.cases.iter().map(|c| c.condition.as_str()).collect();
    for cond in [
        "opaque_background",
        "transparent_background",
        "double_buffered",
        "highcontrast_proxy",
    ] {
        assert!(conditions.contains(cond), "missing condition {cond}");
    }

    for case in &fx.cases {
        let s = &case.alpha_stats;
        match case.condition.as_str() {
            "opaque_background" | "double_buffered" | "highcontrast_proxy" => {
                assert_eq!(s.transparent_ratio, 0.0, "tr id={}", case.id);
                assert_eq!(s.a_mean, 255.0, "a_mean id={}", case.id);
            }
            "transparent_background" => {
                assert!(s.transparent_ratio > 0.9, "tr id={}", case.id);
                assert!(s.a_mean < 255.0 / 4.0, "a_mean id={}", case.id);
            }
            other => panic!("unknown condition {other}"),
        }
    }

    // HighContrast 는 대리색 케이스임을 note 로 명시한다.
    let hc = fx
        .cases
        .iter()
        .find(|c| c.condition == "highcontrast_proxy")
        .expect("highcontrast case");
    assert!(
        hc.note
            .as_deref()
            .unwrap_or("")
            .contains("highcontrast_proxy"),
        "highcontrast note missing"
    );
}

#[test]
fn controlbitmap_premultiplied_channel_means() {
    let fx = load();
    let by_id = |id: usize| fx.cases.iter().find(|c| c.id == id).expect("case id");

    // 투명 라벨: 검정 텍스트만 그려지므로 premultiplied RGB 는 전부 0이고
    // 알파 평균만 양수다. (투명 픽셀 RGB=0 이 premultiplied 저장의 증거.)
    let label = by_id(8);
    assert_eq!(label.kind, "label");
    assert_eq!(label.alpha_stats.r_mean, 0.0);
    assert_eq!(label.alpha_stats.g_mean, 0.0);
    assert_eq!(label.alpha_stats.b_mean, 0.0);
    assert!(label.alpha_stats.a_mean > 0.0);

    // 투명 패널: 회색 버튼을 그렸는데도 채널 평균은 불투명 패널의
    // 1/4 미만으로 붕괴한다 — 투명 영역의 RGB=0 이 평균을 끌어내리는
    // premultiplied(알파 가중) 통계다. non-premultiplied 로
    // unpremultiply 하면 이 값이 복원되지 않는다.
    let opaque_panel = by_id(0);
    let transparent_panel = by_id(7);
    assert_eq!(opaque_panel.kind, "panel");
    assert_eq!(transparent_panel.kind, "panel");
    assert!(
        transparent_panel.alpha_stats.r_mean < opaque_panel.alpha_stats.r_mean / 4.0,
        "transparent r {} vs opaque r {}",
        transparent_panel.alpha_stats.r_mean,
        opaque_panel.alpha_stats.r_mean
    );

    // 알파 평균의 정합성: a_mean ≈ (1 - transparent_ratio) * 255
    // (반투명 안티앨리어싱 픽셀로 인한 작은 오차 허용).
    for case in &fx.cases {
        let s = &case.alpha_stats;
        let expected_a = (1.0 - s.transparent_ratio) * 255.0;
        assert!(
            (s.a_mean - expected_a).abs() < 2.0,
            "a_mean/tr id={} a={} tr={}",
            case.id,
            s.a_mean,
            s.transparent_ratio
        );
    }
}

#[test]
fn controlbitmap_animation_and_flatstyle_differ() {
    let fx = load();
    let by_id = |id: usize| fx.cases.iter().find(|c| c.id == id).expect("case id");

    // 애니메이션 프레임 0 vs 3: 결정적 Paint 라 sha가 달라야 한다.
    assert_ne!(by_id(5).sha256, by_id(6).sha256, "animation frames");
    assert_eq!(by_id(5).kind, "animationview");
    assert_eq!(by_id(6).kind, "animationview");

    // Button FlatStyle Standard vs Flat: 렌더링이 다르다.
    assert_ne!(by_id(1).sha256, by_id(2).sha256, "button flat styles");
    assert_eq!(by_id(1).kind, "button");
    assert_eq!(by_id(2).kind, "button");
}

#[test]
fn controlbitmap_frame_is_sprite_compose_canvas() {
    // fixture 프레임 크기(320x240)를 그대로 sprite_compose 캔버스로
    // 쓸 수 있는지 스모크한다. 픽셀 동일 주장이 아니다.
    use wz_db::draw_math::opaque_blend;
    use wz_db::sprite_compose::compose_sprite;

    let fx = load();
    let (w, h) = (fx.cases[0].width, fx.cases[0].height);
    assert_eq!((w, h), (320, 240));

    let sprite = vec![255u8; (4 * 4 * 4) as usize];
    let mut canvas = vec![0u8; (w * h * 4) as usize];
    compose_sprite(
        &mut canvas,
        w,
        h,
        &sprite,
        4,
        4,
        (0, 0, 4, 4),
        false,
        false,
        255,
        &opaque_blend(),
    )
    .unwrap();
    assert_eq!(canvas.len(), (w * h * 4) as usize);
    // 원점 픽셀이 합성됐다 (RGBA 순서, a=255).
    assert_eq!(&canvas[0..4], &[255, 255, 255, 255]);
}
