//! 실제 DevComponents RibbonBar + `PluginContext.AddRibbonBar` 주입 기준값
//! (`pluginribbonlive` 모드, #17 검증 항목 05)을 Rust 모델과 비교한다.
//!
//! 하네스(`tools/csharp-windows/PluginRibbonLiveCapture.cs`)는 Windows STA에서
//! 실제 `DevComponents.DotNetBar2` 컨트롤과 실제 `WzComparerR2.PluginBase`의
//! `PluginContext`를 사용한다(`PluginContext` 내부 생성자 + internal
//! `PluginContextProvider`는 `InternalsVisibleTo("WzComparerR2")` 이름으로
//! 만든 Emit 프로바이더로 우회). 따라서 이 fixture 는 모델의 추정이 아니라
//! 원본 코드 경로의 실측이다.
//!
//! 계약은 순서/관계뿐이다: 탭·패널 순서, 패널 내 바 순서(최신 = 인덱스 0),
//! `x = last.X + last.Width` 체이닝, 대소문자 무시 탭 조회, 성공/실패
//! 구분, 클릭→`PluginContext` 이벤트→`Invalidate` 순서, `OnLoad` 예외 시
//! 부분 주입 잔류. 픽셀 동등 주장은 어디에도 없다.

use serde::Deserialize;
use std::collections::BTreeSet;
use wz_db::plugin_ribbon::{RibbonBar, RibbonModel, RibbonPanel};

const FIXTURE: &str = include_str!("fixtures/pluginribbonlive_windows.json");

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
}

#[derive(Deserialize)]
struct Case {
    id: i32,
    kind: String,
    #[serde(default)]
    default_new_bar_size: Option<Size>,
    #[serde(default)]
    tabs: Vec<TabIn>,
    #[serde(default)]
    panels_in_ribbon: Vec<ControlIn>,
    #[serde(default)]
    panels: Vec<PanelIn>,
    #[serde(default)]
    calls: Vec<CallIn>,
    #[serde(default)]
    form_controls: Vec<ControlIn>,
    #[serde(default)]
    ribbon: Option<RibbonIn>,
    #[serde(default)]
    order: Vec<String>,
    #[serde(default)]
    button: Option<ButtonIn>,
    #[serde(default)]
    paint_observed: Option<bool>,
    #[serde(default)]
    discovered: Vec<PluginIn>,
    #[serde(default)]
    invocations: Vec<InvocationIn>,
    #[serde(default)]
    log: Vec<String>,
    #[serde(default)]
    panels_after: Vec<PanelIn>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Deserialize)]
struct Size {
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
struct TabIn {
    tag: String,
    text: String,
    panel_name: String,
}

#[derive(Deserialize)]
struct ControlIn {
    name: String,
    #[serde(rename = "type")]
    type_name: String,
    #[serde(default)]
    parent_name: Option<String>,
    #[serde(default)]
    dock: Option<String>,
    #[serde(default)]
    visible: Option<bool>,
    #[serde(default)]
    controls_count: Option<i32>,
}

#[derive(Deserialize)]
struct PanelIn {
    tab: String,
    name: String,
    controls_count: i32,
    dock: String,
    #[allow(dead_code)]
    visible: bool,
    bars: Vec<BarIn>,
}

#[derive(Deserialize)]
struct BarIn {
    text: String,
    name: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent_type: String,
    parent_name: String,
    dock: String,
    #[allow(dead_code)]
    visible: bool,
    #[serde(default)]
    items: Option<Vec<ItemIn>>,
}

#[derive(Deserialize)]
struct ItemIn {
    #[serde(rename = "type")]
    type_name: String,
    text: String,
    name: String,
    visible: bool,
    enabled: bool,
    container_name: String,
}

#[derive(Deserialize)]
struct CallIn {
    tab: String,
    text: String,
    ok: bool,
    error_type: Option<String>,
    error_message: Option<String>,
    bar: Option<CallBarIn>,
}

#[derive(Deserialize)]
struct CallBarIn {
    parent_type: String,
    parent_name: String,
    index_in_panel_controls: i32,
    panel_controls_count: i32,
    dock: String,
    #[allow(dead_code)]
    visible: bool,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
struct RibbonIn {
    name: String,
    dock: String,
    size: Size,
    expanded: bool,
    controls_count: i32,
}

#[derive(Deserialize)]
struct ButtonIn {
    text: String,
    container_name: String,
}

#[derive(Deserialize)]
struct PluginIn {
    #[serde(rename = "type")]
    type_name: String,
    #[allow(dead_code)]
    name: String,
}

#[derive(Deserialize)]
struct InvocationIn {
    #[serde(rename = "type")]
    type_name: String,
    #[allow(dead_code)]
    name: String,
    status: String,
    error_message: Option<String>,
}

fn by_kind<'a>(cases: &'a [Case], kind: &str) -> &'a Case {
    cases
        .iter()
        .find(|c| c.kind == kind)
        .unwrap_or_else(|| panic!("case kind {kind} missing"))
}

#[test]
fn ribbon_collections_order_and_placement() {
    let fx: Fixture = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(fx.mode, "pluginribbonlive");
    assert!(!fx.host.os.is_empty());
    assert!(!fx.host.framework.is_empty());

    // 케이스 5개, id 0..4 유일
    assert_eq!(fx.cases.len(), 5);
    let kinds: Vec<_> = fx.cases.iter().map(|c| c.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "ribbon_collections",
            "ui_reflection",
            "control_dump",
            "click_event_order",
            "onload_partial"
        ]
    );
    let ids: BTreeSet<i32> = fx.cases.iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), 5);

    let coll = by_kind(&fx.cases, "ribbon_collections");
    let size = coll.default_new_bar_size.as_ref().expect("probe size");
    // 새 RibbonBar 기본 크기는 0x0 — 주입 바 너비는 max(1, 0) = 1 이 된다
    // (원본 `Math.Max(1, ribbonBar.Width)`). Rust 모델은 width 를 파라미터로
    // 받으므로 이 값과 수치가 다르다. 계약은 체이닝 규칙이다.
    assert_eq!((size.width, size.height), (0, 0));
    let injected = size.width.max(1);

    // 탭 순서(콘트롤 Items 순서)와 패널 연결
    let tags: Vec<_> = coll.tabs.iter().map(|t| t.tag.as_str()).collect();
    assert_eq!(tags, ["Plugin", "Tools", "Empty"]);
    for t in &coll.tabs {
        assert_eq!(t.text, t.tag);
        assert_eq!(t.panel_name, format!("ribbonPanel_{}", t.tag));
    }

    // RibbonStrip 등 내부 컨트롤은 제외하고 RibbonPanel 순서만 본다
    let panel_names: Vec<_> = coll
        .panels_in_ribbon
        .iter()
        .filter(|c| c.type_name == "RibbonPanel")
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(
        panel_names,
        [
            "ribbonPanel_Plugin",
            "ribbonPanel_Tools",
            "ribbonPanel_Empty"
        ]
    );

    assert_eq!(coll.panels.len(), 3);
    let plugin = &coll.panels[0];
    let tools = &coll.panels[1];
    let empty = &coll.panels[2];
    assert_eq!(plugin.tab, "Plugin");
    assert_eq!(tools.tab, "Tools");
    assert_eq!(empty.tab, "Empty");

    // 패널 내 바 순서: 최신 추가가 인덱스 0 (AddRibbonBar 의 SetChildIndex(bar, 0))
    fn texts(p: &PanelIn) -> Vec<&str> {
        p.bars.iter().map(|b| b.text.as_str()).collect()
    }
    assert_eq!(texts(plugin), ["E", "B", "A", "Base"]);
    assert_eq!(texts(tools), ["C", "T0"]);
    assert!(empty.bars.is_empty());
    assert_eq!(plugin.controls_count, 4);
    assert_eq!(tools.controls_count, 2);
    assert_eq!(empty.controls_count, 0);

    // 배치 체이닝: 각 바의 x = Controls[0](직전 바)의 x + width, y/height 상속.
    // (Rust 모델 `plugin_ribbon` 의 규칙과 같은 법칙 — 라이브 실측)
    let base = plugin.bars.last().unwrap();
    assert_eq!((base.x, base.y, base.height), (0, 5, 24));
    let a = &plugin.bars[2];
    assert_eq!(a.x, base.x + base.width);
    let b = &plugin.bars[1];
    assert_eq!(b.x, a.x + a.width);
    let e = &plugin.bars[0];
    assert_eq!(e.x, b.x + b.width);
    for bar in [&plugin.bars[0], &plugin.bars[1], &plugin.bars[2]] {
        assert_eq!(bar.y, base.y);
        assert_eq!(bar.height, base.height);
        assert_eq!(bar.width, injected);
    }
    let t0 = tools.bars.last().unwrap();
    let c = &tools.bars[0];
    assert_eq!(c.x, t0.x + t0.width);
    assert_eq!((c.y, c.height, c.width), (t0.y, t0.height, injected));

    // 모든 바의 부모는 자기 패널, 주입 바는 Dock=None(새 RibbonBar 기본),
    // 기준 바는 Dock=Left (디자이너 스타일)
    for panel in &coll.panels {
        assert_eq!(panel.dock, "Fill");
        for bar in &panel.bars {
            assert_eq!(bar.parent_type, "RibbonPanel");
            assert_eq!(bar.parent_name, panel.name);
        }
    }
    assert_eq!(plugin.bars[0].dock, "None");
    assert_eq!(base.dock, "Left");
    assert_eq!(t0.dock, "Left");
    // 기준 바는 이름을 갖고, 주입 바는 이름이 없다 (새 RibbonBar)
    assert_eq!(base.name, "bar_Base");
    assert_eq!(plugin.bars[0].name, "");
}

#[test]
fn add_ribbon_bar_ui_reflection_and_errors() {
    let fx: Fixture = serde_json::from_str(FIXTURE).unwrap();
    let ui = by_kind(&fx.cases, "ui_reflection");
    assert_eq!(ui.calls.len(), 6);

    // Rust fixture(plugin_ribbon_input.json)와 같은 순서의 6개 호출
    let want: [(&str, &str, bool); 6] = [
        ("Plugin", "A", true),
        ("plugin", "B", true),
        ("Tools", "C", true),
        ("Missing", "D", false),
        ("Plugin", "E", true),
        ("Empty", "F", false),
    ];
    for (call, (tab, text, ok)) in ui.calls.iter().zip(want.iter()) {
        assert_eq!((call.tab.as_str(), call.text.as_str()), (*tab, *text));
        assert_eq!(call.ok, *ok, "call {text}");
        if *ok {
            assert!(call.error_type.is_none());
            assert!(call.error_message.is_none());
            let bar = call.bar.as_ref().expect("bar on success");
            assert_eq!(bar.parent_type, "RibbonPanel");
            assert_eq!(bar.index_in_panel_controls, 0, "new bar must be at index 0");
            assert_eq!(bar.dock, "None");
            // 탭 이름 대소문자 무시로 찾힌 패널에 들어간다
            let want_panel = match call.tab.to_lowercase().as_str() {
                "plugin" => "ribbonPanel_Plugin",
                _ => "ribbonPanel_Tools",
            };
            assert_eq!(bar.parent_name, want_panel, "bar {text} parent panel");
            // 패널의 Controls 수: 기준 바 1개 + 성공 주입 누적
            assert!(bar.panel_controls_count >= 2);
            // y/height 는 기준 바에서 상속, width 는 max(1, 새 바 기본 0) = 1
            assert_eq!(bar.width, 1, "bar {text}");
            assert_eq!(
                bar.height,
                if want_panel == "ribbonPanel_Plugin" {
                    24
                } else {
                    18
                }
            );
            assert_eq!(
                bar.y,
                if want_panel == "ribbonPanel_Plugin" {
                    5
                } else {
                    2
                }
            );
        } else {
            assert!(call.bar.is_none());
        }
    }

    // 호출 1번("plugin", 소문자)은 대소문자 무시 조회로 성공했다
    let b = &ui.calls[1];
    assert!(b.ok);
    assert_eq!(b.bar.as_ref().unwrap().parent_name, "ribbonPanel_Plugin");

    // 누락 탭: 원본 `throw new Exception("无法找到RibbonPanel。")` 그대로.
    // (Rust 모델은 여기에 "(tab)" 접미사를 붙이지만 원본 메시지는 접미사 없다.)
    let d = &ui.calls[3];
    assert_eq!(d.error_type.as_deref(), Some("Exception"));
    assert_eq!(d.error_message.as_deref(), Some("无法找到RibbonPanel。"));

    // 빈 패널: 원본은 `ribbonPanel.Controls[0]` 에서 ArgumentOutOfRangeException.
    // (Rust 모델의 "empty panel (Empty)" 문자열은 모델 전용이다.)
    // 메시지는 OS 문화권에 따라 다르므로 타입만 계약으로 고정한다.
    let f = &ui.calls[5];
    assert_eq!(f.error_type.as_deref(), Some("ArgumentOutOfRangeException"));
    assert!(!f.error_message.as_deref().unwrap_or("").is_empty());

    // 성공 바들의 좌표 체이닝 (케이스 0 의 덤프와 정합)
    let coll = by_kind(&fx.cases, "ribbon_collections");
    let base = coll.panels[0].bars.last().unwrap();
    assert_eq!(ui.calls[0].bar.as_ref().unwrap().x, base.x + base.width);
}

#[test]
fn control_dump_hierarchy() {
    let fx: Fixture = serde_json::from_str(FIXTURE).unwrap();
    let dump = by_kind(&fx.cases, "control_dump");

    // AddRibbonBar 가 찾는 이름의 컨트롤이 실제로 존재한다
    assert_eq!(dump.form_controls.len(), 1);
    let rc = &dump.form_controls[0];
    assert_eq!(rc.name, "ribbonControl1");
    assert_eq!(rc.type_name, "RibbonControl");
    assert_eq!(rc.dock.as_deref(), Some("Top"));
    // RibbonStrip + 3 RibbonPanel
    assert_eq!(rc.controls_count, Some(4));
    // 호스트 폼은 이름이 없어 부모 이름도 빈 문자열
    assert_eq!(rc.parent_name.as_deref(), Some(""));
    // headless 호스트 (Show 없음) — RibbonControl 은 비가시로 관측된다
    assert_eq!(rc.visible, Some(false));
    let ribbon = dump.ribbon.as_ref().expect("ribbon info");
    assert_eq!(ribbon.name, "ribbonControl1");
    assert_eq!(ribbon.dock, "Top");
    assert!(ribbon.expanded);
    assert_eq!((ribbon.size.width, ribbon.size.height), (1008, 153));
    assert_eq!(ribbon.controls_count, 4);

    // 덤프 패널/바 순서는 케이스 0 과 동일
    let coll = by_kind(&fx.cases, "ribbon_collections");
    assert_eq!(dump.panels.len(), coll.panels.len());
    for (got, want) in dump.panels.iter().zip(coll.panels.iter()) {
        assert_eq!(got.tab, want.tab);
        let got_texts: Vec<_> = got.bars.iter().map(|b| b.text.as_str()).collect();
        let want_texts: Vec<_> = want.bars.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(got_texts, want_texts);
    }

    // 기준 바의 ButtonItem: 가시/활성, 컨테이너는 자기 바
    let base = dump.panels[0].bars.last().unwrap();
    let items = base.items.as_ref().expect("items on base bar");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].type_name, "ButtonItem");
    assert_eq!(items[0].text, "BaseBtn");
    assert_eq!(items[0].name, "btn_Base");
    assert!(items[0].visible && items[0].enabled);
    assert_eq!(items[0].container_name, "bar_Base");
    // 주입 바는 하네스가 아이템을 넣지 않았으므로 비어 있다
    assert!(dump.panels[0].bars[0].items.as_ref().unwrap().is_empty());
}

#[test]
fn click_event_invalidate_order() {
    let fx: Fixture = serde_json::from_str(FIXTURE).unwrap();
    let click = by_kind(&fx.cases, "click_event_order");
    assert_eq!(click.order, ["click", "context-event", "invalidate"]);
    let btn = click.button.as_ref().expect("button");
    assert_eq!(btn.text, "ClickBtn");
    // 주입 바(ClickBar)는 이름이 없어 컨테이너 이름도 비어 있다
    assert_eq!(btn.container_name, "");
    // paint_observed 는 headless 호스트(Show 없음)에서 기회적으로만 관측되는
    // 값이라 값 자체는 계약으로 고정하지 않는다(존재만 확인).
    let _ = click.paint_observed;
    assert!(click.note.as_deref().is_some_and(|n| !n.is_empty()));
}

#[test]
fn onload_exception_partial_state() {
    let fx: Fixture = serde_json::from_str(FIXTURE).unwrap();
    let onload = by_kind(&fx.cases, "onload_partial");

    // 실제 PluginManager.LoadPlugin 발견: 하네스의 테스트 플러그인 3종
    let found: BTreeSet<&str> = onload
        .discovered
        .iter()
        .map(|p| p.type_name.as_str())
        .collect();
    assert_eq!(
        found,
        ["AfterPluginEntry", "BadPluginEntry", "GoodPluginEntry"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
    );
    assert_eq!(onload.invocations.len(), 3);

    let status = |t: &str| {
        onload
            .invocations
            .iter()
            .find(|i| i.type_name == t)
            .unwrap()
    };
    let bad = status("BadPluginEntry");
    assert_eq!(bad.status, "error");
    assert!(bad
        .error_message
        .as_deref()
        .is_some_and(|m| m == "InvalidOperationException: boom-from-bad-plugin"));
    assert_eq!(status("GoodPluginEntry").status, "ok");
    // 격리 루프: Bad 의 예외가 다음 플러그인을 막지 않았다
    assert_eq!(status("AfterPluginEntry").status, "ok");

    // 로그: 세 플러그인 모두 begin 을 찍었고, After 의 end 가 남았다
    for entry in [
        "good:onload:end",
        "bad:onload:begin",
        "bad:bar-added",
        "after:onload:end",
    ] {
        assert!(
            onload.log.contains(&entry.to_string()),
            "log missing {entry}"
        );
    }

    // 부분 주입 상태: 예외 "전"에 추가된 바(Bad1)가 롤백 없이 남는다
    let tools = onload
        .panels_after
        .iter()
        .find(|p| p.tab == "Tools")
        .unwrap();
    let tools_texts: Vec<_> = tools.bars.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(tools_texts, ["Bad1", "T0"]);
    let bad1 = &tools.bars[0];
    assert_eq!(bad1.parent_name, tools.name);
    let bad_items = bad1.items.as_ref().unwrap();
    assert_eq!(bad_items.len(), 1);
    assert_eq!(bad_items[0].text, "BadBtn");

    let plugin = onload
        .panels_after
        .iter()
        .find(|p| p.tab == "Plugin")
        .unwrap();
    let plugin_texts: Vec<_> = plugin.bars.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(plugin_texts, ["After1", "Good1", "Base"]);
    let good1 = &plugin.bars[1];
    let good_items = good1.items.as_ref().unwrap();
    assert_eq!(good_items.len(), 1);
    assert_eq!(good_items[0].text, "GoodBtn");

    // PluginManager.PluginOnLoad 의 MessageBoxEx 모달은 하네스가 행 회피를 위해
    // 호출하지 않았음을 note 가 명시한다(코드 경로 문서화).
    assert!(onload
        .note
        .as_deref()
        .unwrap_or("")
        .contains("MessageBoxEx"));
}

/// 라이브 순서는 Rust `plugin_ribbon` 모델의 순서와 일치한다.
/// (수치는 다르다: 모델은 width 파라미터, 라이브는 새 RibbonBar 기본 0→1.)
#[test]
fn live_order_matches_rust_model() {
    // 모델 입력(plugin_ribbon_input.json) 6개 호출을 모델에 먹인다
    #[derive(Deserialize)]
    struct Input {
        panels: Vec<InPanel>,
        calls: Vec<InCall>,
    }
    #[derive(Deserialize)]
    struct InPanel {
        tab: String,
        bars: Vec<InBar>,
    }
    #[derive(Deserialize)]
    struct InBar {
        text: String,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }
    #[derive(Deserialize)]
    struct InCall {
        tab: String,
        text: String,
        width: i32,
    }

    let input: Input =
        serde_json::from_str(include_str!("fixtures/plugin_ribbon_input.json")).unwrap();
    let mut model = RibbonModel::new(
        input
            .panels
            .iter()
            .map(|p| RibbonPanel {
                tab_name: p.tab.clone(),
                bars: p
                    .bars
                    .iter()
                    .map(|b| RibbonBar {
                        text: b.text.clone(),
                        x: b.x,
                        y: b.y,
                        width: b.width,
                        height: b.height,
                    })
                    .collect(),
            })
            .collect(),
    );
    let mut model_ok = Vec::new();
    for call in &input.calls {
        if model.add_bar(&call.tab, &call.text, call.width).is_ok() {
            model_ok.push(call.text.clone());
        }
    }

    let fx: Fixture = serde_json::from_str(FIXTURE).unwrap();
    let ui = by_kind(&fx.cases, "ui_reflection");
    let live_ok: Vec<String> = ui
        .calls
        .iter()
        .filter(|c| c.ok)
        .map(|c| c.text.clone())
        .collect();
    assert_eq!(model_ok, live_ok, "success partition must match");

    let coll = by_kind(&fx.cases, "ribbon_collections");
    for (mp, lp) in model.panels.iter().zip(coll.panels.iter()) {
        assert_eq!(mp.tab_name, lp.tab);
        let model_texts: Vec<_> = mp.bars.iter().map(|b| b.text.as_str()).collect();
        let live_texts: Vec<_> = lp.bars.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(model_texts, live_texts, "panel {} bar order", lp.tab);
    }
}
