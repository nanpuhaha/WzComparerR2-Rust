//! Windows GDI+ ItemTooltip raster ground truth (#17 item 01).
//!
//! `tools/csharp-windows gdiptooltip` captures a 300x235 GDI+ canvas per case
//! on a Windows host (`Format32bppArgb`, `AntiAliasGridFit`, `DrawString`
//! with `GenericTypographic`/`GenericDefault`, Gulim/SimSun 12px/14px).
//! The harness does NOT write PNGs: the fixture commits only hashes.
//!
//! What this test locks:
//! 1. Fixture schema (`mode/host/cases`), canvas size (300x235), id
//!    uniqueness, SHA-256 hex shape, and `alpha_stats` internal sums
//!    (`transparent + semi + opaque == total == 300*235`).
//! 2. `layout_sha256` recomputation from the canonical layout string
//!    (`title|attr|desc|expire|req|font_title|font_body|icon_kind|300|235`),
//!    mirroring the measuretext canonical-hash regression.
//! 3. Pixel SHA regression: `sha256` values are distinct across cases with
//!    distinct layouts (a layout change cannot collide silently).
//! 4. Semi-transparent cases exist (`icon_kind == semi_shadow` with
//!    `semi_transparent > 0`), and for those cases the GDI+ premultiplied
//!    hash differs from the straight-alpha hash.
//!
//! What this test does NOT claim: Rust `fontdue` output (straight-alpha,
//! see `wz-avatar/src/item_tooltip_canvas.rs` `blit_text`) is pixel-identical
//! to GDI+ premultiplied+gamma raster. The `straight_alpha_sha256` field is
//! the same GDI+ pixels demultiplied (`C*255/A`) — the alpha model fontdue
//! uses — so the `sha256 != straight_alpha_sha256` assertion on semi cases
//! documents the premultiplied-vs-straight difference, not a parity claim.
//! This file deliberately does not import or reuse the
//! `wz-avatar/item_tooltip_canvas.rs` straight-alpha pipeline; it is a
//! Windows-fixture regression + difference note only.
//!
//! Original sources: `GearGraphics.cs` (fonts/colors/`EnlargeBitmap`/
//! `FormattedTextRenderer` flush via `DrawString` + `GenericTypographic`)
//! and `ItemTooltipRender2.cs` `RenderItem` geometry (the task-referenced
//! `ItemTooltipRender22.cs` does not exist in the source repo).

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
    name: String,
    title: String,
    attr: String,
    desc: String,
    expire: String,
    req_level: String,
    font_title: String,
    font_title_actual: String,
    font_body: String,
    font_body_actual: String,
    icon_kind: String,
    width: u32,
    height: u32,
    sha256: String,
    straight_alpha_sha256: String,
    layout_sha256: String,
    canonical: String,
    alpha_stats: AlphaStats,
    notes: String,
}

#[derive(Deserialize)]
struct AlphaStats {
    total: u64,
    transparent: u64,
    semi_transparent: u64,
    opaque: u64,
    avg_alpha: f64,
    avg_r: f64,
    avg_g: f64,
    avg_b: f64,
    semi_sample_rgba_premultiplied: [i32; 4],
    semi_sample_rgba_straight: [i32; 4],
}

fn load() -> Fixture {
    serde_json::from_str(include_str!("fixtures/gditooltip_windows.json")).unwrap()
}

fn sha256_hex(s: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn canonical_of(case: &Case) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        case.title,
        case.attr,
        case.desc,
        case.expire,
        case.req_level,
        case.font_title,
        case.font_body,
        case.icon_kind,
        case.width,
        case.height
    )
}

#[test]
fn gditooltip_fixture_schema_and_sha() {
    let fx = load();
    assert_eq!(fx.mode, "gdiptooltip");
    assert!(fx.host.os.contains("Windows"), "os: {}", fx.host.os);
    assert!(
        fx.host.framework.starts_with(".NET"),
        "framework: {}",
        fx.host.framework
    );
    assert!(fx.host.dap_x > 0.0 && fx.host.dpi_y > 0.0);
    assert!(!fx.host.fonts_present.is_empty());
    assert!(!fx.host.culture.is_empty());

    // 7 cases: title, attr, desc(+rich), expire, semi icon/shadow, req+trade, rich full.
    assert_eq!(fx.cases.len(), 7, "case count");
    let mut ids: Vec<usize> = fx.cases.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, (0..7).collect::<Vec<_>>());

    let mut seen_shas = std::collections::HashSet::new();
    for case in &fx.cases {
        assert!(!case.name.is_empty(), "name id={}", case.id);
        assert_eq!(case.width, 300, "width id={}", case.id);
        assert_eq!(case.height, 235, "height id={}", case.id);
        assert!(!case.notes.is_empty(), "notes id={}", case.id);
        assert!(is_hex64(&case.sha256), "sha id={}", case.id);
        assert!(
            is_hex64(&case.straight_alpha_sha256),
            "straight sha id={}",
            case.id
        );
        assert!(is_hex64(&case.layout_sha256), "layout sha id={}", case.id);

        let stats = &case.alpha_stats;
        assert_eq!(
            stats.total,
            (case.width * case.height) as u64,
            "total id={}",
            case.id
        );
        assert_eq!(
            stats.transparent + stats.semi_transparent + stats.opaque,
            stats.total,
            "alpha sum id={}",
            case.id
        );
        assert!(
            (0.0..=255.0).contains(&stats.avg_alpha),
            "avg_alpha id={}",
            case.id
        );
        for avg in [stats.avg_r, stats.avg_g, stats.avg_b] {
            assert!((0.0..=255.0).contains(&avg), "avg channel id={}", case.id);
        }

        // Canonical layout recomputation (measuretext-style regression).
        assert_eq!(
            canonical_of(case),
            case.canonical,
            "canonical id={}",
            case.id
        );
        assert_eq!(
            sha256_hex(&case.canonical),
            case.layout_sha256,
            "layout sha id={}",
            case.id
        );

        assert!(
            seen_shas.insert(case.sha256.clone()),
            "sha dup id={}",
            case.id
        );
    }

    // Coverage: title/attr/desc/expire/req + rich + semi icon.
    assert!(
        fx.cases.iter().any(|c| !c.title.is_empty()),
        "title coverage"
    );
    assert!(fx.cases.iter().any(|c| !c.attr.is_empty()), "attr coverage");
    assert!(fx.cases.iter().any(|c| !c.desc.is_empty()), "desc coverage");
    assert!(
        fx.cases.iter().any(|c| c.desc.contains("#c")),
        "rich #c coverage"
    );
    assert!(
        fx.cases.iter().any(|c| !c.expire.is_empty()),
        "expire coverage"
    );
    assert!(
        fx.cases.iter().any(|c| !c.req_level.is_empty()),
        "req coverage"
    );
    assert!(
        fx.cases.iter().any(|c| c.icon_kind == "semi_shadow"),
        "semi icon coverage"
    );

    // Gulim / SimSun font resolution (宋体 -> SimSun is canonical on ko-KR Windows).
    for case in &fx.cases {
        if case.font_title == "굴림" {
            assert_eq!(case.font_title_actual, "굴림", "gulim title id={}", case.id);
        }
        if case.font_title == "宋体" {
            assert_eq!(
                case.font_title_actual, "SimSun",
                "simsun title id={}",
                case.id
            );
        }
        if case.font_body == "굴림" {
            assert_eq!(case.font_body_actual, "굴림", "gulim body id={}", case.id);
        }
        if case.font_body == "宋体" {
            assert_eq!(
                case.font_body_actual, "SimSun",
                "simsun body id={}",
                case.id
            );
        }
    }
}

#[test]
fn gditooltip_semi_transparent_cases_exist() {
    let fx = load();
    let semi_cases: Vec<&Case> = fx
        .cases
        .iter()
        .filter(|c| c.alpha_stats.semi_transparent > 0)
        .collect();
    assert!(
        !semi_cases.is_empty(),
        "at least one semi-transparent case (icon/shadow with 0<A<255)"
    );
    for case in &semi_cases {
        assert_eq!(case.icon_kind, "semi_shadow", "semi id={}", case.id);
        assert!(case.alpha_stats.transparent > 0, "transp id={}", case.id);
        let prem = case.alpha_stats.semi_sample_rgba_premultiplied;
        let raw = case.alpha_stats.semi_sample_rgba_straight;
        assert!(
            (0..=255).contains(&prem[3]) && prem[3] > 0 && prem[3] < 255,
            "semi alpha id={}",
            case.id
        );
        // Demultiplication inflates stored premultiplied RGB toward 255.
        assert!(
            prem[0] as f64 <= raw[0] as f64
                && prem[1] as f64 <= raw[1] as f64
                && prem[2] as f64 <= raw[2] as f64,
            "prem <= straight id={}",
            case.id
        );
    }

    // Opaque baseline: all pixels A=255, so premultiplied == straight.
    for case in fx
        .cases
        .iter()
        .filter(|c| c.alpha_stats.semi_transparent == 0 && c.alpha_stats.transparent == 0)
    {
        assert_eq!(case.alpha_stats.opaque, 300 * 235, "opaque id={}", case.id);
        assert_eq!(
            case.sha256, case.straight_alpha_sha256,
            "opaque eq id={}",
            case.id
        );
    }
}

#[test]
fn gditooltip_premultiplied_differs_from_straight_alpha() {
    // Rust fontdue compositing (wz-avatar/item_tooltip_canvas.rs `blit_text`)
    // is straight-alpha source-over; GDI+ Format32bppArgb is premultiplied.
    // `straight_alpha_sha256` is the same canvas demultiplied — the
    // fontdue alpha model — so equality must NOT hold where semi pixels
    // exist. This is an intentional difference witness: no pixel-identical
    // claim is made between the Rust canvas and this Windows fixture.
    let fx = load();
    for case in fx
        .cases
        .iter()
        .filter(|c| c.alpha_stats.semi_transparent > 0)
    {
        let fontdue_straight_alpha_sha = case.straight_alpha_sha256.clone();
        assert_ne!(
            case.sha256, fontdue_straight_alpha_sha,
            "premultiplied GDI+ vs straight-alpha must differ id={}",
            case.id
        );
        assert_ne!(
            case.alpha_stats.semi_sample_rgba_premultiplied,
            case.alpha_stats.semi_sample_rgba_straight,
            "sample channels id={}",
            case.id
        );
    }
}
