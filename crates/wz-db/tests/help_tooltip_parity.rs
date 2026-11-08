//! `TooltipHelp` (도움말 툴팁) 텍스트를 실제 C# 실행 결과와 비교한다.
//!
//! fixture 는 `tools/csharp-worldmap tooltiphelps` 로 만들었다.
//! 원본 `HelpTooltipRender.RenderHelp` 는 private + GDI 라 직접 호출할 수
//! 없으므로, 하네스의 `TooltipHelpReference.cs` 가 **원본 본문의 텍스트
//! 구간만** 옮겼다(그 사실은 해당 파일과 문서에 적혀 있다).
//!
//! 실제 데이터: `String/String_000.wz` 의 `ToolTipHelp.img`
//! - 그룹 **719개** (`Game/UIWnd/Stat`, `Game/Button`, `Mapobject/*` 등)
//! - 단일 도움말 노드 **2,022개** (`Title`/`Desc` 를 직접 가진 모든 노드)
//!
//! 추가로 `string.Format(desc, 0)` 의 실제 .NET 결과 12건을 고정한다.
//! `FlexibleWidth` 는 WZ 에 없고(코드 생성 전용) 폭은 GDI 측정이라
//! 합성 fixture 로 플래그/텍스트만 검증한다.

use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use wz_core::image::Node;
use wz_core::WzArchive;

fn data_root() -> Option<std::path::PathBuf> {
    std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from)
}

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("fixture 를 읽을 수 없습니다: {}", path.display()));
    serde_json::from_str(&text).expect("fixture JSON 파싱 실패")
}

fn load_image(path: &Path, image_name: &str) -> Node {
    let archive = WzArchive::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let tree = archive.read_tree().unwrap();
    let entry = tree
        .root
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some(image_name))
        .unwrap_or_else(|| panic!("{} 에 {image_name} 이 없습니다", path.display()));
    let mut node = archive
        .parse_image_at(entry.offset.expect("이미지 오프셋"))
        .unwrap();
    node.name = Arc::from(image_name);
    node
}

fn entry_json(entry: &wz_db::TooltipHelpEntry) -> Value {
    let formatted = entry.help.text().ok().and_then(|text| text.desc);
    json!({
        "key": entry.key,
        "lt": entry.lt.map(|(x, y)| vec![x, y]),
        "rb": entry.rb.map(|(x, y)| vec![x, y]),
        "title": entry.help.title,
        "desc": entry.help.desc,
        "formatted_desc": formatted,
    })
}

fn named_json(path: &str, help: &wz_db::TooltipHelp) -> Value {
    let formatted = help.text().ok().and_then(|text| text.desc);
    json!({
        "path": path,
        "title": help.title,
        "desc": help.desc,
        "formatted_desc": formatted,
    })
}

#[test]
fn tooltip_help_matches_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let string_wz = root.join("String/String_000.wz");
    if !string_wz.exists() {
        eprintln!("skip: {} 없음", string_wz.display());
        return;
    }

    let tooltip_root = load_image(&string_wz, "ToolTipHelp.img");
    let expected = fixture("tooltip_help_expected.json");

    let groups: Vec<Value> = wz_db::help_groups_from_image(&tooltip_root)
        .iter()
        .map(|group| {
            json!({
                "path": group.path,
                "entries": group
                    .entries
                    .iter()
                    .map(entry_json)
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    let expected_groups = expected["groups"].as_array().unwrap();
    assert_eq!(groups.len(), expected_groups.len(), "그룹 수 불일치");
    for (index, (got, want)) in groups.iter().zip(expected_groups).enumerate() {
        assert_eq!(got, want, "group[{index}] 불일치");
    }

    let named: Vec<Value> = wz_db::help_nodes_from_image(&tooltip_root)
        .iter()
        .map(|(path, help)| named_json(path, help))
        .collect();
    let expected_named = expected["named"].as_array().unwrap();
    assert_eq!(named.len(), expected_named.len(), "단일 도움말 수 불일치");
    for (index, (got, want)) in named.iter().zip(expected_named).enumerate() {
        assert_eq!(got, want, "named[{index}] 불일치");
    }
}

#[test]
fn format_desc_matches_csharp() {
    let expected = fixture("format_desc_expected.json");
    for row in expected.as_array().unwrap() {
        let input = row["input"].as_str().unwrap();
        let want = row["output"].as_str().unwrap();
        let got = wz_db::format_help_desc(input, 0).unwrap_or_else(|e| panic!("{input:?}: {e}"));
        assert_eq!(got, want, "string.Format({input:?}, 0) 불일치");
    }
}

#[test]
fn tooltip_help_flexible_width_is_modeled() {
    // WZ 로더는 FlexibleWidth=false 만 만든다. true 는 코드 생성 전용.
    let help = wz_db::TooltipHelp::with_flexible_width(
        Some("제목".to_string()),
        Some("{0}초".to_string()),
        true,
    );
    let text = help.text().unwrap();
    assert!(text.flexible_width);
    assert_eq!(text.title.as_deref(), Some("제목"));
    assert_eq!(text.desc.as_deref(), Some("0초"));
    assert_eq!(text.lines(), vec!["제목", "0초"]);
}
