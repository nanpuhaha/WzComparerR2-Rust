//! `FamiliarTooltipRender` 의 텍스트/`Crop` 정수 배치 parity.
//!
//! fixture 는 `tools/csharp-worldmap familiartooltip <Data> <cases>` 로 캡처했다.
//! 원본 `Render` 는 GDI `Bitmap`/`Graphics` 를 요구해 macOS 에서 직접 호출할 수
//! 없으므로, 하네스는 **문자열 구간과 `Crop` 의 정수 블록**만 원본 소스 그대로
//! 옮긴 참조 구현이다 (`tools/csharp-worldmap/TooltipTextReference.cs` 머리말).
//! `Measure` 는 fixture 의 `measurements` 로 고정한다.
//!
//! 실데이터 `Character/Familiar` 는 0건이라 이름/스킬 이름은 fixture override 를
//! 쓴다 (`docs/data-availability.md`).

use std::path::Path;

use serde_json::{json, Value};
use wz_avatar::chara_node::BitmapOriginRef;
use wz_avatar::{familiar_tooltip, Familiar, FamiliarTooltipInput};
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

fn png(width: i32, height: i32) -> PngRef {
    PngRef {
        width,
        height,
        format: 1,
        scale: 0,
        pages: 0,
        unknown1: 0,
        data_len: 0,
        offset: 0,
        sub_property: None,
    }
}

#[test]
fn familiar_tooltip_crop_and_text_match_csharp() {
    let cases = fixture("familiar_tooltip_cases.json");
    let expected = fixture("familiar_tooltip_expected.json");
    let rows = expected["rows"].as_array().unwrap();
    let case_rows = cases["cases"].as_array().unwrap();
    assert_eq!(rows.len(), case_rows.len());

    for (index, (row, case)) in rows.iter().zip(case_rows).enumerate() {
        let name = case["name"].as_str().unwrap();
        let root = node_from_json(&case["node"]);
        let familiar = Familiar::create_from_node(&root)
            .unwrap_or_else(|| panic!("#{index} {name} Familiar 생성 실패"));

        let fallback = case.get("mob_default").map(|md| BitmapOriginRef {
            png: Some(png(
                md["width"].as_i64().unwrap() as i32,
                md["height"].as_i64().unwrap() as i32,
            )),
            origin: (
                md["origin_x"].as_i64().unwrap() as i32,
                md["origin_y"].as_i64().unwrap() as i32,
            ),
        });

        let measurements = case["measurements"].as_array().cloned().unwrap_or_default();
        let measure = move |text: &str| -> (i32, i32) {
            measurements
                .iter()
                .find(|entry| entry["text"].as_str() == Some(text))
                .map(|entry| {
                    (
                        entry["width"].as_i64().unwrap() as i32,
                        entry["height"].as_i64().unwrap() as i32,
                    )
                })
                .unwrap_or((0, 0))
        };
        let name_box = case["name_box"].as_array().unwrap();
        let input = FamiliarTooltipInput {
            mob_name: case.get("mob_name").and_then(Value::as_str),
            familiar_skill_name: case.get("familiar_skill_name").and_then(Value::as_str),
            tier: case["tier"].as_i64().unwrap() as i32,
            use_assemble_ui: case["use_assemble_ui"].as_bool().unwrap(),
            allow_out_of_bounds: case["allow_out_of_bounds"].as_bool().unwrap(),
            fallback_cover: fallback,
            name_box: (
                name_box[0].as_i64().unwrap() as i32,
                name_box[1].as_i64().unwrap() as i32,
            ),
            measure: &measure,
        };
        let tooltip = familiar_tooltip(&familiar, &input);

        let actual = json!({
            "name": name,
            "model": {
                "familiar_id": tooltip.model.familiar_id,
                "mob_id": tooltip.model.mob_id,
                "monster_card_id": tooltip.model.monster_card_id,
                "familiar_category": tooltip.model.familiar_category,
                "familiar_skill_id": tooltip.model.familiar_skill_id,
                "skill_effect_after": tooltip.model.skill_effect_after,
                "range": tooltip.model.range,
                "familiar_attribute": tooltip.model.familiar_attribute,
            },
            "display_name": tooltip.display_name,
            "skill_name": tooltip.skill_name,
            "object_id": tooltip.object_id,
            "use_assemble_ui": tooltip.use_assemble_ui,
            "tier": tooltip.tier,
            "crop": {
                "x_offset": tooltip.crop.x_offset,
                "y_offset": tooltip.crop.y_offset,
                "t_delta": tooltip.crop.t_delta,
                "b_delta": tooltip.crop.b_delta,
                "l_delta": tooltip.crop.l_delta,
                "r_delta": tooltip.crop.r_delta,
                "rect": tooltip.crop.rect.map(|r| vec![r.0, r.1, r.2, r.3]),
                "width": tooltip.crop.width,
                "height": tooltip.crop.height,
            },
            "title": {
                "text": tooltip.title.text,
                "x": tooltip.title.x,
                "y": tooltip.title.y,
            },
            "skill": tooltip.skill.as_ref().map(|skill| json!({
                "text": skill.text,
                "x": skill.x,
                "y": skill.y,
            })),
        });

        assert_eq!(&actual, row, "#{index} {name}");
    }
}
