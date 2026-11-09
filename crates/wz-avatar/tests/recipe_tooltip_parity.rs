//! `RecipeTooltipRender` 의 텍스트 블록 parity.
//!
//! fixture 는 `tools/csharp-worldmap recipetooltip <Data> <cases>` 로 캡처했다.
//! `Recipe.img` 는 이 클라이언트에 0건이라 레시피는 합성 노드이고, **아이템
//! 이름만 실제 `String/String_000.wz` 의 `StringLinker`** 로 해석한다.
//!
//! 원본 `RenderRecipe` 는 GDI 라 macOS 에서 직접 호출할 수 없으므로 하네스는
//! 문자열 구간만 옮긴 참조 구현이다 (`TooltipTextReference.cs` 머리말).

use std::path::Path;

use serde_json::{json, Value};
use wz_avatar::recipe_tooltip_with_linker;
use wz_avatar::Recipe;
use wz_core::image::{ImageValue, Node, PngRef, Vec2};

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("fixture 를 읽을 수 없습니다: {}", path.display()));
    serde_json::from_str(&text).expect("fixture JSON 파싱 실패")
}

fn node_from_json(value: &Value) -> Node {
    let mut node = Node::new(value["name"].as_str().unwrap());
    if let Some(v) = value.get("value") {
        node.value = Some(if let Some(s) = v.get("Str") {
            ImageValue::Str(s.as_str().unwrap().into())
        } else if let Some(i) = v.get("Int") {
            ImageValue::Int(i.as_i64().unwrap() as i32)
        } else if let Some(f) = v.get("Float") {
            ImageValue::Float(f.as_f64().unwrap() as f32)
        } else if let Some(png) = v.get("Png") {
            ImageValue::Png(PngRef {
                width: png[0].as_i64().unwrap() as i32,
                height: png[1].as_i64().unwrap() as i32,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 0,
                offset: 0,
                sub_property: None,
            })
        } else if let Some(vec) = v.get("Vector") {
            ImageValue::Vector(Vec2 {
                x: vec[0].as_i64().unwrap() as i32,
                y: vec[1].as_i64().unwrap() as i32,
            })
        } else {
            panic!("지원하지 않는 fixture 값: {v}");
        });
    }
    if let Some(children) = value.get("children").and_then(Value::as_array) {
        for child in children {
            node.children.push(node_from_json(child));
        }
    }
    node
}

#[test]
fn recipe_tooltip_text_matches_csharp() {
    let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let string_wz = root.join("String/String_000.wz");
    if !string_wz.exists() {
        return;
    }

    let archive = wz_core::WzArchive::open(&string_wz).unwrap();
    let (arena, string_node) = wz_db::Arena::from_archive(&archive);
    let mut linker = wz_db::StringLinker::new();
    assert!(linker.load_string_wz(&arena, string_node));

    let cases = fixture("recipe_tooltip_cases.json");
    let expected = fixture("recipe_tooltip_expected.json");
    let rows = expected["rows"].as_array().unwrap();
    let nodes = cases["nodes"].as_array().unwrap();
    assert_eq!(rows.len(), nodes.len());

    for (index, (row, element)) in rows.iter().zip(nodes).enumerate() {
        let node = node_from_json(element);
        let recipe = Recipe::create_from_node(&node);
        let Some(recipe) = recipe else {
            assert!(
                row["recipe"].is_null(),
                "#{index} Recipe 가 None 인데 기대값이 있다"
            );
            continue;
        };
        let tooltip = recipe_tooltip_with_linker(&recipe, Some(&linker));
        let actual = json!({
            "node": node.name.as_ref(),
            "recipe_id": recipe.recipe_id,
            "object_id": wz_avatar::recipe_object_id(&recipe),
            "title": tooltip.title,
            "target_label": tooltip.target_label,
            "target_lines": tooltip.target_lines.iter()
                .map(|line| json!({ "text": line.text, "prob": line.prob }))
                .collect::<Vec<_>>(),
            "material_label": tooltip.material_label,
            "material_lines": tooltip.material_lines,
        });
        for field in [
            "node",
            "recipe_id",
            "object_id",
            "title",
            "target_label",
            "target_lines",
            "material_label",
            "material_lines",
        ] {
            assert_eq!(&actual[field], &row[field], "#{index} {field}");
        }
    }
}
