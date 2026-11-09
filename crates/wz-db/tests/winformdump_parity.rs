//! Windows WinForms 덤프 기준값 (#17 검증 항목 03).
//!
//! `tools/csharp-windows winformdump` 가 Windows 호스트에서 캡처한 fixture다.
//! 픽셀 동일(래스터)은 주장하지 않는다. 이 테스트는 다음 불변식만 고정한다:
//!
//! 1. fixture 스키마(`mode/host/cases`), id 유일성, kind 분포.
//! 2. 트리 덤프 순서 계약: `panel_child_order` 가 추가 순서 그대로이며
//!    각 노드의 `children`/`index_in_parent`/`parent` 가 서로 모순되지 않는다.
//!    컨트롤 종류 6종 이상(표준 WinForms).
//! 3. SuspendLayout/ResumeLayout: suspend 중 Dock.Fill 레이아웃 연기,
//!    resume 후 적용.
//! 4. Dock/Anchor: Dock.Fill 패널은 폼 리사이즈를 따라가고,
//!    Top|Right 앵커는 +dx, Bottom|Left 는 +dy 만 움직인다.
//! 5. AutoSize 라벨은 텍스트가 길수록 너비가 단조 증가한다.
//! 6. Invalidate(rect)/Invalidate() 모두 Paint 1회 이상, 클립 영역이 비어 있지 않다.
//!    (클립이 무효 영역과 정확히 같다는 주장은 하지 않는다 —
//!    WinForms가 Update/Show 시 무효 영역을 합치기 때문이다.)
//! 7. Load < Shown 순서, Resize/Layout/Paint 존재 (핸들러 기록 순서).
//! 8. DPI: 96 DPI 기준이라고 명시되어 있으며, Inherit vs Font 의 레이아웃
//!    키(패널/버튼 크기, 간격)가 양수다. 픽셀 동일 주장은 넣지 않는다.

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
    #[allow(dead_code)]
    fonts_present: Vec<String>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct Case {
    id: usize,
    kind: String,
    #[serde(default)]
    title: String,
    // tree
    #[serde(default)]
    control_types: Vec<String>,
    #[serde(default)]
    control_type_count: usize,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    panel_child_order: Vec<String>,
    #[serde(default)]
    form_child_order: Vec<String>,
    #[serde(default)]
    tab_page_order: Vec<String>,
    // layout suspend
    #[serde(default)]
    outer_before: Option<Size>,
    #[serde(default)]
    inner_before: Option<Size>,
    #[serde(default)]
    inner_during_suspend: Option<Size>,
    #[serde(default)]
    inner_after_resume: Option<Size>,
    #[serde(default)]
    layout_count_during_suspend: Option<u32>,
    #[serde(default)]
    layout_count_after_resume: Option<u32>,
    #[serde(default)]
    suspend_defers_layout: Option<bool>,
    #[serde(default)]
    resume_applies_layout: Option<bool>,
    // layout dock/anchor
    #[serde(default)]
    panel_before: Option<Size>,
    #[serde(default)]
    panel_after: Option<Size>,
    #[serde(default)]
    button_before: Option<Point>,
    #[serde(default)]
    button_after: Option<Point>,
    #[serde(default)]
    button_dx: Option<i32>,
    #[serde(default)]
    button_dy: Option<i32>,
    #[serde(default)]
    label_before: Option<Point>,
    #[serde(default)]
    label_after: Option<Point>,
    #[serde(default)]
    label_dx: Option<i32>,
    #[serde(default)]
    label_dy: Option<i32>,
    #[serde(default)]
    dock_fill_follows_form: Option<bool>,
    // layout autosize
    #[serde(default)]
    auto_size: Option<bool>,
    #[serde(default)]
    short_size: Option<Size>,
    #[serde(default)]
    mid_size: Option<Size>,
    #[serde(default)]
    long_size: Option<Size>,
    #[serde(default)]
    width_grows: Option<bool>,
    // invalidate
    #[serde(default)]
    paint_count: Option<u32>,
    #[serde(default)]
    clip_rects: Vec<Rect>,
    #[serde(default)]
    paint_fired: Option<bool>,
    // order
    #[serde(default)]
    order: Vec<String>,
    #[serde(default)]
    has_load: Option<bool>,
    #[serde(default)]
    has_shown: Option<bool>,
    #[serde(default)]
    has_resize: Option<bool>,
    #[serde(default)]
    has_layout: Option<bool>,
    #[serde(default)]
    has_paint: Option<bool>,
    // dpi
    #[serde(default)]
    auto_scale_mode: Option<String>,
    #[serde(default)]
    device_dpi: Option<i32>,
    #[serde(default)]
    dpi_x: Option<f32>,
    #[serde(default)]
    dpi_y: Option<f32>,
    #[serde(default)]
    dpi_note: Option<String>,
    #[serde(default)]
    panel_size: Option<Size>,
    #[serde(default)]
    button_size: Option<Size>,
    #[serde(default)]
    gap_button_left: Option<i32>,
    #[serde(default)]
    gap_button_top: Option<i32>,
    #[serde(default)]
    gap_label_top: Option<i32>,
}

#[derive(Deserialize, Clone, Copy)]
struct Size {
    width: i32,
    height: i32,
}

#[derive(Deserialize, Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[derive(Deserialize, Clone, Copy)]
struct Rect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct Node {
    #[serde(rename = "type")]
    type_name: String,
    name: String,
    parent: Option<String>,
    children: Vec<String>,
    index_in_parent: i32,
    location_set: Point,
    location_current: Point,
    size_set: Size,
    size_current: Size,
    dock: String,
    anchor: String,
    auto_scale_mode: Option<String>,
    text: String,
}

fn load() -> Fixture {
    serde_json::from_str(include_str!("fixtures/winformdump_windows.json"))
        .expect("winformdump fixture parses")
}

fn by_kind<'a>(fx: &'a Fixture, kind: &str) -> Vec<&'a Case> {
    fx.cases.iter().filter(|c| c.kind == kind).collect()
}

fn pos(order: &[String], needle: &str) -> usize {
    order
        .iter()
        .position(|s| s == needle)
        .expect("order contains needle")
}

#[test]
fn winformdump_fixture_schema_and_id_uniqueness() {
    let fx = load();
    assert_eq!(fx.mode, "winformdump");
    assert!(fx.host.os.contains("Windows"), "os: {}", fx.host.os);
    assert!(
        fx.host.framework.starts_with(".NET"),
        "framework: {}",
        fx.host.framework
    );
    assert!(fx.host.dap_x > 0.0 && fx.host.dpi_y > 0.0);
    assert!(!fx.host.culture.is_empty());
    // tree 1 + layout 3 + invalidate 2 + order 1 + dpi 2 = 9
    assert_eq!(fx.cases.len(), 9, "case count");

    let mut ids: Vec<usize> = fx.cases.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, (0..9).collect::<Vec<_>>());

    let kinds: HashSet<&str> = fx.cases.iter().map(|c| c.kind.as_str()).collect();
    for k in ["tree", "layout", "invalidate", "order", "dpi"] {
        assert!(kinds.contains(k), "kind present: {k}");
    }
    // 너비/높이 양수 (픽셀 동일 주장이 아닌 불변식).
    for case in &fx.cases {
        for node in &case.nodes {
            assert!(
                node.size_current.width > 0 && node.size_current.height > 0,
                "tree node {} {} size positive",
                node.type_name,
                node.name
            );
            assert!(
                node.size_set.width > 0 && node.size_set.height > 0,
                "tree node {} {} set size positive",
                node.type_name,
                node.name
            );
            assert!(!node.dock.is_empty() && !node.anchor.is_empty());
        }
    }
}

#[test]
fn winformdump_tree_child_order_preserved() {
    let fx = load();
    let trees = by_kind(&fx, "tree");
    assert_eq!(trees.len(), 1);
    let tree = trees[0];

    // 최소 6종 이상의 표준 컨트롤 종류.
    assert!(
        tree.control_type_count >= 6,
        "control types: {:?}",
        tree.control_types
    );
    for want in [
        "Form",
        "Panel",
        "Button",
        "Label",
        "TextBox",
        "TabControl",
        "ListBox",
    ] {
        assert!(
            tree.control_types.contains(&want.to_string()),
            "type {want}"
        );
    }
    assert!(tree.control_types.contains(&"TabPage".to_string()));

    // Panel 자식 순서: 추가 순서 그대로 Button, Label, TextBox, TabControl, ListBox.
    assert_eq!(
        tree.panel_child_order,
        vec!["btnOk", "lblTitle", "txtName", "tabMain", "lstItems"]
    );
    assert_eq!(tree.form_child_order, vec!["panelMain"]);
    assert_eq!(tree.tab_page_order, vec!["pageOne"]);

    // 각 노드의 children/index_in_parent/parent 가 순서 계약과 모순되지 않는다.
    let by_name = |n: &str| tree.nodes.iter().find(|x| x.name == n).expect(n);
    let panel = by_name("panelMain");
    assert_eq!(panel.parent.as_deref(), Some("dumpForm"));
    assert_eq!(panel.children, tree.panel_child_order);
    for (i, child) in tree.panel_child_order.iter().enumerate() {
        let node = by_name(child);
        assert_eq!(
            node.parent.as_deref(),
            Some("panelMain"),
            "parent of {child}"
        );
        assert_eq!(node.index_in_parent, i as i32, "index of {child}");
    }
    let form = by_name("dumpForm");
    assert!(form.parent.is_none());
    assert_eq!(form.index_in_parent, -1);
    assert_eq!(form.children, tree.form_child_order);

    // Panel 은 지정된 200x150, @10,10 이 레이아웃 후에도 그대로다 (Dock None).
    assert_eq!(panel.size_current.width, 200);
    assert_eq!(panel.size_current.height, 150);
    assert_eq!(panel.location_current.x, 10);
    assert_eq!(panel.location_current.y, 10);
    assert_eq!(panel.dock, "None");
    // Form 은 AutoScaleMode 를 기록한다.
    assert!(form.auto_scale_mode.is_some());
    // 모든 노드의 set/current 위치·크기가 일치한다 (Dock/Anchor 없는 기본 트리).
    for node in &tree.nodes {
        assert_eq!(
            (node.location_set.x, node.location_set.y),
            (node.location_current.x, node.location_current.y),
            "location {}",
            node.name
        );
        assert_eq!(
            (node.size_set.width, node.size_set.height),
            (node.size_current.width, node.size_current.height),
            "size {}",
            node.name
        );
    }
}

#[test]
fn winformdump_suspend_layout_defers_then_applies() {
    let fx = load();
    let suspend = by_kind(&fx, "layout")
        .into_iter()
        .find(|c| c.title.contains("SuspendLayout"))
        .expect("suspend case");
    assert_eq!(suspend.suspend_defers_layout, Some(true));
    assert_eq!(suspend.resume_applies_layout, Some(true));
    let before = suspend.inner_before.unwrap();
    let during = suspend.inner_during_suspend.unwrap();
    let after = suspend.inner_after_resume.unwrap();
    // suspend 중에는 inner 크기가 변하지 않고, resume 후에는 outer(300x200)와 같아진다.
    assert_eq!((during.width, during.height), (before.width, before.height));
    assert_eq!((after.width, after.height), (300, 200));
    assert_eq!(suspend.layout_count_during_suspend, Some(0));
    assert!(suspend.layout_count_after_resume.unwrap() > 0);
    assert!(before.width > 0 && before.height > 0);
}

#[test]
fn winformdump_dock_anchor_on_resize() {
    let fx = load();
    let dock = by_kind(&fx, "layout")
        .into_iter()
        .find(|c| c.title.contains("Dock.Fill panel"))
        .expect("dock case");
    assert_eq!(dock.dock_fill_follows_form, Some(true));
    let pb = dock.panel_before.unwrap();
    let pa = dock.panel_after.unwrap();
    assert_eq!(pa.width - pb.width, 100);
    assert_eq!(pa.height - pb.height, 50);

    // Top|Right: x만 +100, y 그대로. Bottom|Left: y만 +50, x 그대로.
    assert_eq!(dock.button_dx, Some(100));
    assert_eq!(dock.button_dy, Some(0));
    assert_eq!(dock.label_dx, Some(0));
    assert_eq!(dock.label_dy, Some(50));
    let bb = dock.button_before.unwrap();
    let lb = dock.label_before.unwrap();
    let ba = dock.button_after.unwrap();
    let la = dock.label_after.unwrap();
    assert_eq!((bb.x, bb.y), (300, 10));
    assert_eq!((ba.x, ba.y), (400, 10));
    assert_eq!((lb.x, lb.y), (10, 250));
    assert_eq!((la.x, la.y), (10, 300));
}

#[test]
fn winformdump_autosize_label_grows() {
    let fx = load();
    let auto = by_kind(&fx, "layout")
        .into_iter()
        .find(|c| c.title.contains("AutoSize"))
        .expect("autosize case");
    assert_eq!(auto.auto_size, Some(true));
    assert_eq!(auto.width_grows, Some(true));
    let s = auto.short_size.unwrap();
    let m = auto.mid_size.unwrap();
    let l = auto.long_size.unwrap();
    assert!(
        s.width > 0 && s.width < m.width && m.width < l.width,
        "monotone width"
    );
    assert!(s.height > 0 && m.height > 0 && l.height > 0);
    // 호스트 의존(폰트/라벨 텍스트 폭) 값임을 host 와 함께 기록한다 — 값 자체를 고정하지 않는다.
    assert!(fx.host.dap_x > 0.0);
}

#[test]
fn winformdump_invalidate_fires_paint() {
    let fx = load();
    let invs = by_kind(&fx, "invalidate");
    assert_eq!(invs.len(), 2, "rect + full invalidate cases");
    for case in &invs {
        assert_eq!(case.paint_fired, Some(true), "{}", case.title);
        let count = case.paint_count.unwrap();
        assert!(
            count >= 1,
            "Invalidate->Paint >=1: {} got {count}",
            case.title
        );
        // 클립 영역이 비어 있지 않다 (픽셀 동일 주장은 넣지 않는다).
        assert_eq!(
            clip_len(case),
            count as usize,
            "clip per paint {}",
            case.title
        );
        for r in &case.clip_rects {
            assert!(r.width > 0 && r.height > 0, "clip positive {}", case.title);
            assert!(r.x >= 0 && r.y >= 0, "clip origin {}", case.title);
        }
    }
    // rect 케이스와 full 케이스가 둘 다 있다.
    let titles: Vec<&str> = invs.iter().map(|c| c.title.as_str()).collect();
    assert!(titles.iter().any(|t| t.contains("rect")));
    assert!(titles.iter().any(|t| t.contains("full")));
}

fn clip_len(case: &Case) -> usize {
    case.clip_rects.len()
}

#[test]
fn winformdump_lifecycle_order_load_before_shown() {
    let fx = load();
    let orders = by_kind(&fx, "order");
    assert_eq!(orders.len(), 1);
    let c = orders[0];
    assert_eq!(c.has_load, Some(true));
    assert_eq!(c.has_shown, Some(true));
    assert_eq!(c.has_resize, Some(true));
    assert_eq!(c.has_layout, Some(true));
    assert_eq!(c.has_paint, Some(true));

    // Load < Shown : 로드 후 표시.
    assert!(
        pos(&c.order, "Load") < pos(&c.order, "Shown"),
        "Load<Shown: {:?}",
        c.order
    );
    // Resize 는 Shown 이후에 나타난다 (보여진 폼을 키운 경우).
    assert!(
        pos(&c.order, "Shown") < pos(&c.order, "Resize"),
        "Shown<Resize: {:?}",
        c.order
    );
    // Paint 는 Shown 이후, Load 이후에 발생한다.
    assert!(pos(&c.order, "Load") < pos(&c.order, "Paint"));
    assert!(pos(&c.order, "Shown") < pos(&c.order, "Paint"));
    assert!(!c.order.is_empty());
}

#[test]
fn winformdump_dpi_baseline_and_layout_keys() {
    let fx = load();
    let dpis = by_kind(&fx, "dpi");
    assert_eq!(dpis.len(), 2, "Inherit vs Font");

    let modes: HashSet<&str> = dpis
        .iter()
        .map(|c| c.auto_scale_mode.as_deref().unwrap())
        .collect();
    assert!(modes.contains("Inherit"));
    assert!(modes.contains("Font"));

    for c in dpis {
        // 96 DPI 기준이라고 명시.
        assert_eq!(c.device_dpi, Some(96), "{}", c.title);
        assert_eq!(c.dpi_x, Some(96.0), "{}", c.title);
        assert_eq!(c.dpi_y, Some(96.0), "{}", c.title);
        assert!(
            c.dpi_note.as_deref().unwrap_or("").contains("96 DPI"),
            "dpi note"
        );
        // 레이아웃 키 폭/간격 양수 (픽셀 동일 주장은 넣지 않는다; 96 DPI 에서
        // Inherit/Font 가 일치하는지는 호스트에 맡긴다).
        let panel = c.panel_size.unwrap();
        let button = c.button_size.unwrap();
        assert!(panel.width > 0 && panel.height > 0, "panel {}", c.title);
        assert!(button.width > 0 && button.height > 0, "button {}", c.title);
        assert!(c.gap_button_left.unwrap() >= 0, "gap left {}", c.title);
        assert!(c.gap_button_top.unwrap() >= 0, "gap top {}", c.title);
        assert!(c.gap_label_top.unwrap() >= 0, "gap label {}", c.title);
    }
    // 96 DPI에서는 두 모드의 키가 양수이며, 고정값 대조는 하지 않는다.
    // (플랫폼/DPI에 따라 달라질 수 있다 — 픽셀 동일 주장을 넣지 않는다.)
}
