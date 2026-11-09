//! LuaConsole 에디터 캡처 (#17 검증 항목 06).
//!
//! `tools/csharp-windows luaeditor`가 Windows 호스트에서 캡처한 fixture다.
//! 원본은 `WzComparerR2.LuaConsole` 의 `FrmLuaEditor`
//! (`ICSharpCode.TextEditor.TextEditorControl` + `Resources/Lua.xshd` 강조
//! 규칙) 이고, 이 테스트는 그 UI 렌더를 재현하는 핵심을 고정한다:
//!
//! 1. fixture 스키마(`mode/host/cases`): `xshd_rules` 1 + `script` 6 +
//!    `delegate_probe` 1 = 8 케이스. 스크립트 원문은 넣지 않고 파일명과
//!    raw bytes SHA-256만 기록한다.
//! 2. 세그먼트 계약: (start, length, color, style)이 단조 증가하고
//!    겹치지 않으며 문서 범위 안에 든다. color는 `Lua.xshd` 팔레트
//!    (Green/Red/DarkBlue/Blue/DarkGreen/MidnightBlue) 또는 null(기본색)만
//!    허용한다. MarkPrevious(`(` 앞 토큰)는 MidnightBlue+Bold 여야 한다.
//! 3. 좌표 계약: 캐럿/선택/스크롤 좌표는 모두 양수(0 이상)이며
//!    `char_count`/`line_count` 범위 안에 든다. 선택은 파일 로드 시점
//!    기본값(없음)이다. 자동완성은 원본 구조상 `unavailable` 이다.
//! 4. 레이아웃 계약: `FrmConsole`(488×380)/`FrmLuaEditor`(284×261) 등
//!    Designer 원문값이 그대로 기록된다.
//! 5. `delegate_probe`: NLua `RegisterLuaDelegateType` 실제 실행 결과와
//!    원본 `each()` 계약(`1=a;2=b;`)을 고정한다.
//!
//! 픽셀 래스터, gradient 톤모, 화면 좌표(visible window 기준) 동등 주장은
//! 이 fixture의 범위가 아니며 넣지 않는다. 오프셋은 편집기 문서의 UTF-16
//! 코드 단위 단위다.

use serde::Deserialize;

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
    file: Option<String>,
    status: String,
    #[serde(default)]
    xshd: Option<Xshd>,
    #[serde(default)]
    strategy: Option<Strategy>,
    #[serde(default)]
    segments: Option<Vec<Segment>>,
    #[serde(default)]
    segment_count: Option<usize>,
    #[serde(default)]
    caret: Option<Caret>,
    #[serde(default)]
    selection: Option<Selection>,
    #[serde(default)]
    scroll: Option<Scroll>,
    #[serde(default)]
    autocomplete: Option<Autocomplete>,
    #[serde(default)]
    layout: Option<Layout>,
    #[serde(default)]
    editor_font: Option<EditorFont>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    utf8_bytes: Option<usize>,
    #[serde(default)]
    bom: Option<bool>,
    #[serde(default)]
    char_count: Option<usize>,
    #[serde(default)]
    line_count: Option<usize>,
    #[serde(default)]
    delegate_result: Option<DelegateResult>,
    #[serde(default)]
    error_type: Option<String>,
}

#[derive(Deserialize)]
struct Xshd {
    name: String,
    extensions: String,
    sha256: String,
    digits: Digits,
    delimiters: Option<String>,
    spans: Vec<Span>,
    mark_previous: Option<MarkPrevious>,
    keywords: Vec<KeywordSet>,
}

#[derive(Deserialize)]
struct Digits {
    color_name: String,
    bold: bool,
    italic: bool,
}

#[derive(Deserialize)]
struct Span {
    name: String,
    begin: Option<String>,
    end: Option<String>,
    #[serde(default)]
    stop_at_eol: Option<bool>,
    #[serde(default)]
    escape_character: Option<String>,
    color_name: Option<String>,
    bold: bool,
    italic: bool,
}

#[derive(Deserialize)]
struct MarkPrevious {
    char: String,
    color_name: String,
    bold: bool,
    italic: bool,
}

#[derive(Deserialize)]
struct KeywordSet {
    name: String,
    color_name: Option<String>,
    bold: bool,
    italic: bool,
    words: Vec<String>,
}

#[derive(Deserialize)]
struct Strategy {
    name: String,
    extensions: Vec<String>,
    digit_color_argb: Option<String>,
    default_text_color_argb: String,
    environment_colors: Vec<String>,
}

#[derive(Deserialize)]
struct Segment {
    start: usize,
    length: usize,
    color: Option<String>,
    style: String,
    default_color: bool,
}

#[derive(Deserialize)]
struct Caret {
    line: usize,
    column: usize,
    offset: usize,
    desired_column: usize,
    pos_line: usize,
    pos_column: usize,
    screen_x: i64,
    screen_y: i64,
    screen_available: bool,
}

#[derive(Deserialize)]
struct Selection {
    has_selection: bool,
    count: usize,
    entries: Vec<SelectionEntry>,
}

#[derive(Deserialize)]
struct SelectionEntry {
    start_line: usize,
    start_column: usize,
    end_line: usize,
    end_column: usize,
    start_offset: usize,
    end_offset: usize,
}

#[derive(Deserialize)]
struct Scroll {
    v_value: i64,
    v_max: i64,
    h_value: i64,
    h_max: i64,
    virtual_top_x: i64,
    virtual_top_y: i64,
    first_visible_line: i64,
    visible_line_count: i64,
    font_height: i64,
}

#[derive(Deserialize)]
struct Autocomplete {
    status: String,
    reason: String,
}

#[derive(Deserialize)]
struct EditorFont {
    name: String,
    size_pt: f32,
    style: String,
}

#[derive(Deserialize)]
struct Layout {
    status: String,
    #[serde(default)]
    forms: Vec<LayoutForm>,
}

#[derive(Deserialize)]
struct LayoutForm {
    form: String,
    controls: Vec<LayoutControl>,
}

#[derive(Deserialize)]
struct LayoutControl {
    name: String,
    properties: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct DelegateResult {
    lua54_dll_present: bool,
    #[serde(default, rename = "nLua_version")]
    n_lua_version: Option<String>,
    #[serde(default, rename = "keraLua_version")]
    kera_lua_version: Option<String>,
    #[serde(default)]
    load_clr_package: Option<bool>,
    #[serde(default)]
    each_prelude_ok: Option<bool>,
    #[serde(default)]
    register_delegate_type_ok: Option<bool>,
    #[serde(default)]
    delegate_input: Option<String>,
    #[serde(default)]
    delegate_result_value: Option<String>,
    #[serde(default)]
    delegate_ok: Option<bool>,
    #[serde(default)]
    each_list_result: Option<String>,
    #[serde(default)]
    each_rejects_non_userdata: Option<bool>,
    #[serde(default)]
    env_write_ok: Option<bool>,
}

fn load() -> Fixture {
    serde_json::from_str(include_str!("fixtures/luaeditor_windows.json")).unwrap()
}

fn find_control<'a>(form: &'a LayoutForm, name: &str) -> &'a LayoutControl {
    form.controls
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("control {name} in {}", form.form))
}

/// `Lua.xshd` 가 렌더에서 허용하는 highlight 색상 집합.
///
/// - Green (주석), Red (문자열), DarkBlue (숫자), DarkGreen (구두점)
/// - Blue (키워드), MidnightBlue (MarkPrevious: `(` 앞 토큰, Bold)
///
/// 기본색은 null 로 기록한다. Alpha는 항상 FF 이다.
const PALETTE: [&str; 6] = [
    "#FF008000",
    "#FFFF0000",
    "#FF00008B",
    "#FF006400",
    "#FF0000FF",
    "#FF191970",
];

const STYLES: [&str; 4] = ["Regular", "Bold", "Italic", "BoldItalic"];

#[test]
fn luaeditor_fixture_schema() {
    let fx = load();
    assert_eq!(fx.mode, "luaeditor");
    assert!(fx.host.os.contains("Windows"), "os: {}", fx.host.os);
    assert!(fx.host.framework.starts_with(".NET"));
    assert!(fx.host.dap_x > 0.0 && fx.host.dpi_y > 0.0);
    assert!(!fx.host.fonts_present.is_empty());
    assert!(!fx.host.culture.is_empty());

    assert_eq!(fx.cases.len(), 8, "case count");
    let mut ids: Vec<usize> = fx.cases.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, (0..8).collect::<Vec<_>>(), "id sequence");

    let kinds: Vec<&str> = fx.cases.iter().map(|c| c.kind.as_str()).collect();
    assert_eq!(kinds[0], "xshd_rules");
    assert_eq!(*kinds.last().unwrap(), "delegate_probe");
    assert_eq!(kinds[1..7].iter().filter(|k| **k == "script").count(), 6);

    for case in &fx.cases {
        assert_eq!(case.status, "ok", "case {} must be ok", case.id);
        assert!(case.error_type.is_none(), "case {} error", case.id);
    }

    let files: Vec<&str> = fx
        .cases
        .iter()
        .filter(|c| c.kind == "script")
        .map(|c| c.file.as_deref().unwrap())
        .collect();
    assert_eq!(
        files,
        vec![
            "DumpAnimations.lua",
            "DumpImages.lua",
            "DumpSounds.lua",
            "DumpXml.lua",
            "Helper.lua",
            "CLRPackage.lua",
        ]
    );
    for case in fx.cases.iter().filter(|c| c.kind == "script") {
        let sha = case.sha256.as_ref().unwrap();
        assert_eq!(sha.len(), 64, "sha len file={:?}", case.file);
        assert!(
            sha.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "sha lowercase hex file={:?}",
            case.file
        );
        assert!(case.utf8_bytes.unwrap() > 0);
        assert!(case.char_count.unwrap() > 0);
        assert!(case.line_count.unwrap() > 0);
    }
}

#[test]
fn luaeditor_xshd_rules_match_original() {
    let fx = load();
    let rules = fx.cases.iter().find(|c| c.kind == "xshd_rules").unwrap();
    assert_eq!(rules.file.as_deref(), Some("Lua.xshd"));
    let xshd = rules.xshd.as_ref().unwrap();
    assert_eq!(xshd.name, "Lua");
    assert_eq!(xshd.extensions, ".lua");
    assert_eq!(xshd.sha256.len(), 64, "xshd sha");
    assert_eq!(xshd.digits.color_name, "DarkBlue");
    assert!(!xshd.digits.bold && !xshd.digits.italic);
    assert!(xshd.delimiters.as_deref().unwrap().contains('&'));

    let span_names: Vec<&str> = xshd.spans.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        span_names,
        vec![
            "BlockComment",
            "LineComment",
            "String",
            "Char",
            "MultiLineString"
        ]
    );
    for span in &xshd.spans {
        assert!(span.color_name.is_some(), "span {} has color", span.name);
        assert!(
            !span.bold && !span.italic,
            "span {} not bold/italic",
            span.name
        );
    }
    let block = xshd
        .spans
        .iter()
        .find(|s| s.name == "BlockComment")
        .unwrap();
    assert_eq!(block.begin.as_deref(), Some("--[["));
    assert_eq!(block.end.as_deref(), Some("]]"));
    let line_comment = xshd.spans.iter().find(|s| s.name == "LineComment").unwrap();
    assert_eq!(line_comment.begin.as_deref(), Some("--"));
    assert_eq!(line_comment.stop_at_eol, Some(true));
    let multiline = xshd
        .spans
        .iter()
        .find(|s| s.name == "MultiLineString")
        .unwrap();
    assert_eq!(multiline.escape_character.as_deref(), Some("\""));

    let mark_previous = xshd.mark_previous.as_ref().unwrap();
    assert_eq!(mark_previous.char, "(");
    assert_eq!(mark_previous.color_name, "MidnightBlue");
    assert!(mark_previous.bold);
    assert!(!mark_previous.italic);

    let keyword_names: Vec<&str> = xshd.keywords.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(
        keyword_names,
        vec!["Punctuation", "AccessKeywords", "LanguageKeywords"]
    );
    let count = |name: &str| {
        xshd.keywords
            .iter()
            .find(|k| k.name == name)
            .unwrap()
            .words
            .len()
    };
    assert_eq!(count("LanguageKeywords"), 21);
    assert_eq!(count("AccessKeywords"), 1);
    assert_eq!(count("Punctuation"), 25);
    for set in &xshd.keywords {
        assert!(!set.italic, "keyword set {} not italic", set.name);
    }
    let language = xshd
        .keywords
        .iter()
        .find(|k| k.name == "LanguageKeywords")
        .unwrap();
    assert_eq!(language.color_name.as_deref(), Some("Blue"));
    let access = xshd
        .keywords
        .iter()
        .find(|k| k.name == "AccessKeywords")
        .unwrap();
    assert_eq!(access.words, vec!["self".to_string()]);
    assert!(access.bold);

    let strategy = rules.strategy.as_ref().unwrap();
    assert_eq!(strategy.name, "Lua");
    assert_eq!(strategy.extensions, vec![".lua".to_string()]);
    assert_eq!(strategy.digit_color_argb.as_deref(), Some("#FF00008B"));
    assert_eq!(strategy.default_text_color_argb, "#FF000000");
    assert!(!strategy.environment_colors.is_empty());
}

#[test]
fn luaeditor_segments_are_valid_highlight_runs() {
    let fx = load();
    for case in fx.cases.iter().filter(|c| c.kind == "script") {
        let segments = case.segments.as_ref().unwrap();
        let char_count = case.char_count.unwrap();
        assert_eq!(
            case.segment_count.unwrap(),
            segments.len(),
            "file={:?}",
            case.file
        );

        let mut prev_end = 0usize;
        let mut seen_blue = false;
        let mut seen_dark_green = false;
        let mut seen_midnight_blue_bold = false;
        for segment in segments {
            assert!(segment.start >= prev_end, "starts must be >= prev end");
            assert!(segment.length > 0, "length > 0");
            assert!(
                segment.start + segment.length <= char_count,
                "segment in range"
            );
            assert!(STYLES.contains(&segment.style.as_str()), "style enum");
            match segment.color.as_deref() {
                None => assert!(segment.default_color, "null color => default"),
                Some(color) => {
                    assert!(!segment.default_color, "color => not default");
                    assert!(
                        color.starts_with("#FF") && color.len() == 9,
                        "color opaque #AARRGGBB"
                    )
                }
            }
            if let Some(color) = segment.color.as_deref() {
                assert!(PALETTE.contains(&color), "palette {color}");
                match color {
                    "#FF0000FF" => seen_blue = true,
                    "#FF006400" => seen_dark_green = true,
                    "#FF191970" => {
                        assert_eq!(segment.style, "Bold", "MarkPrevious is bold");
                        seen_midnight_blue_bold = true;
                    }
                    "#FF00008B" => assert_eq!(segment.style, "Regular", "digits regular"),
                    "#FF008000" | "#FFFF0000" => {}
                    _ => unreachable!(),
                }
                // Lua.xshd에서 Bold인 것은 MarkPrevious(MidnightBlue)와
                // AccessKeywords(self, Blue, 이 코퍼스에 없음)뿐이다.
                if segment.style == "Bold" {
                    assert!(
                        color == "#FF191970" || color == "#FF0000FF",
                        "bold only MarkPrevious/access"
                    );
                }
            } else {
                assert_eq!(segment.style, "Regular", "default segments regular");
            }
            prev_end = segment.start + segment.length;
        }
        assert!(prev_end <= char_count);
        assert!(seen_blue, "keywords present");
        assert!(seen_dark_green, "punctuation present");
        assert!(seen_midnight_blue_bold, "MarkPrevious present");

        // 마지막 단어 뒤 남은 문자는 마지막 줄의 CRLF 등 단어 외 문자뿐이다.
        assert!(
            char_count - prev_end <= 64,
            "trailing gap is small (line delimiters)"
        );

        // MarkPrevious와 Bold 개수가 일치한다 (self는 이 코퍼스에 없음).
        let midnight = segments
            .iter()
            .filter(|s| s.color.as_deref() == Some("#FF191970"))
            .count();
        let bold = segments.iter().filter(|s| s.style == "Bold").count();
        assert_eq!(midnight, bold, "bold == MarkPrevious count");
    }
}

#[test]
fn luaeditor_coordinates_are_non_negative() {
    let fx = load();
    for case in fx.cases.iter().filter(|c| c.kind == "script") {
        let char_count = case.char_count.unwrap();
        let line_count = case.line_count.unwrap();
        let caret = case.caret.as_ref().unwrap();
        assert!(caret.line < line_count, "caret line in range");
        assert!(caret.pos_line < line_count, "caret pos line in range");
        assert!(caret.offset <= char_count, "caret offset in range");
        assert_eq!(caret.line, caret.pos_line, "caret line/pos agree");
        assert_eq!(caret.column, caret.pos_column, "caret column/pos agree");
        assert_eq!(
            caret.desired_column, caret.column,
            "caret desired column matches"
        );
        assert!(
            caret.screen_x >= 0 && caret.screen_y >= 0,
            "screen non-negative"
        );
        assert!(caret.screen_available, "headless screen position recorded");

        let selection = case.selection.as_ref().unwrap();
        assert!(!selection.has_selection);
        assert_eq!(selection.count, 0);
        assert!(selection.entries.is_empty());
        for entry in &selection.entries {
            assert!(
                entry.start_line < line_count,
                "selection start line in range"
            );
            assert!(entry.end_line < line_count, "selection end line in range");
            assert!(
                entry.start_offset <= char_count,
                "selection start offset in range"
            );
            assert!(
                entry.end_offset <= char_count,
                "selection end offset in range"
            );
            assert!(
                entry.start_column <= entry.end_column,
                "selection column order"
            );
        }

        let scroll = case.scroll.as_ref().unwrap();
        assert!(
            scroll.v_value >= 0 && scroll.v_max >= scroll.v_value,
            "v scroll"
        );
        assert!(
            scroll.h_value >= 0 && scroll.h_max >= scroll.h_value,
            "h scroll"
        );
        assert!(scroll.virtual_top_x >= 0 && scroll.virtual_top_y >= 0);
        assert!(
            scroll.first_visible_line >= 0 && (scroll.first_visible_line as usize) < line_count
        );
        assert!(scroll.visible_line_count > 0);
        assert!(scroll.font_height > 0);

        // 자동완성은 원본 LuaConsole이 데이터 프로바이더를 주입하지 않으므로
        // 좌표를 남기지 않는다 (unavailable).
        let autocomplete = case.autocomplete.as_ref().unwrap();
        assert_eq!(autocomplete.status, "unavailable");
        assert!(!autocomplete.reason.is_empty());

        // 에디터 기본 폰트 (TextEditorControl 기본값).
        let font = case.editor_font.as_ref().unwrap();
        assert_eq!(font.name, "Courier New");
        assert_eq!(font.size_pt, 10.0);
        assert_eq!(font.style, "Regular");
    }
}

#[test]
fn luaeditor_layout_ground_truth() {
    let fx = load();
    for case in fx.cases.iter().filter(|c| c.kind != "xshd_rules") {
        let layout = case.layout.as_ref().unwrap();
        assert_eq!(layout.status, "ok");
        assert_eq!(layout.forms.len(), 2);
        let console = &layout.forms[0];
        let editor = &layout.forms[1];
        assert_eq!(console.form, "FrmConsole");
        assert_eq!(editor.form, "FrmLuaEditor");

        let console_form = find_control(console, "(form)");
        assert!(console_form.properties["ClientSize"].contains("488"));
        assert!(console_form.properties["ClientSize"].contains("380"));
        let editor_form = find_control(editor, "(form)");
        assert!(editor_form.properties["ClientSize"].contains("284"));
        assert!(editor_form.properties["ClientSize"].contains("261"));
        let editor_control = find_control(editor, "textEditorControl1");
        assert!(editor_control.properties["Size"].contains("284, 261"));
        assert_eq!(
            editor_control.properties["Dock"],
            "System.Windows.Forms.DockStyle.Fill"
        );

        let tab_strip = find_control(console, "tabStrip1");
        assert!(tab_strip.properties["Size"].contains("488, 23"));
        let output = find_control(console, "textBoxX2");
        assert!(output.properties["Size"].contains("482, 69"));
        assert_eq!(
            output.properties["ScrollBars"],
            "System.Windows.Forms.ScrollBars.Vertical"
        );
        let output_bar = find_control(console, "bar2");
        assert!(output_bar.properties["Font"].contains("宋体"));
        assert!(output_bar.properties["Font"].contains("9F"));
        assert!(output_bar.properties["Size"].contains("488, 95"));
        let menu_bar = find_control(console, "bar1");
        assert!(menu_bar.properties["Font"].contains("Microsoft YaHei UI"));
        let run = find_control(console, "menuRun");
        assert!(run.properties["SymbolColor"].contains("29"));
        assert!(run.properties["SymbolColor"].contains("127"));
        let stop = find_control(console, "menuStopRun");
        assert!(stop.properties["SymbolColor"].contains("192"));
        assert!(console.controls.len() >= 20, "console control count");
    }
}

#[test]
fn luaeditor_delegate_probe_executed() {
    let fx = load();
    let probe = fx
        .cases
        .iter()
        .find(|c| c.kind == "delegate_probe")
        .unwrap();
    assert_eq!(probe.file, None);
    let result = probe.delegate_result.as_ref().unwrap();
    assert!(
        result.lua54_dll_present,
        "win-x64 native lua54.dll must be present"
    );
    assert_eq!(result.n_lua_version.as_deref(), Some("1.7.3.0"));
    assert_eq!(result.kera_lua_version.as_deref(), Some("1.4.1.0"));
    assert_eq!(result.load_clr_package, Some(true));
    assert_eq!(result.each_prelude_ok, Some(true));
    assert_eq!(result.register_delegate_type_ok, Some(true));
    assert_eq!(result.delegate_input.as_deref(), Some("zones/000010000"));
    assert_eq!(
        result.delegate_result_value.as_deref(),
        Some("probe:zones/000010000")
    );
    assert_eq!(result.delegate_ok, Some(true));
    assert_eq!(result.each_list_result.as_deref(), Some("1=a;2=b;"));
    assert_eq!(result.each_rejects_non_userdata, Some(true));
    assert_eq!(result.env_write_ok, Some(true));
}

#[test]
fn luaeditor_bom_flags_recorded() {
    let fx = load();
    // 원본 예제 6종 중 BOM이 있는 파일은 2개 (`DumpImages.lua`, `Helper.lua`)다.
    let mut bom_files = Vec::new();
    for case in fx.cases.iter().filter(|c| c.kind == "script") {
        if case.bom.unwrap() {
            bom_files.push(case.file.as_deref().unwrap());
        }
    }
    assert_eq!(bom_files, vec!["DumpImages.lua", "Helper.lua"]);
}
