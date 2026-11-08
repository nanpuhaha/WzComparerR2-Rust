//! `Familiar.CreateFromNode`(`CharaSim/Familiar.cs`) 합성 노드 parity.
//!
//! 이 클라이언트에는 `Character/Familiar`·`Etc/FamiliarInfo.img` 가 0건이라
//! (`wz parity-scan`) 실데이터 비교가 불가능하다. 그래서 커버 UOL, `info`
//! UOL, 기본값, 잘못된 이름/`Int32` 오버플로를 담은 합성 트리를
//! `tools/csharp-worldmap familarmodels` 로 실행한 결과와 전 필드 대조한다.
//!
//! 원본 `BitmapOrigin` 은 GDI 픽셀을 만들지만 macOS 하네스는 Png 값을 잠시
//! 비워 `CreateFromNode` 의 필드만 읽고, UOL 해석 후 PNG 존재/크기/origin 을
//! 따로 덤프한다. Rust [`BitmapOriginRef`] 도 같은 값만 담는다.

use serde_json::{json, Value};
use wz_avatar::chara_node::BitmapOriginRef;
use wz_avatar::Familiar;
use wz_core::image::{ImageValue, Node, PngRef, Vec2};

fn fixture(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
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
        } else if let Some(u) = v.get("Uol") {
            ImageValue::Uol(u.as_str().unwrap().into())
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

fn cover_json(cover: &BitmapOriginRef) -> Value {
    let png = cover.png.as_ref();
    json!({
        "has_png": png.is_some(),
        "width": png.map(|p| p.width).unwrap_or(0),
        "height": png.map(|p| p.height).unwrap_or(0),
        "origin_x": cover.origin.0,
        "origin_y": cover.origin.1,
    })
}

#[test]
fn familiar_models_match_csharp() {
    let input = fixture("familiar_input.json");
    let expected = fixture("familiar_expected.json");
    let nodes = input["nodes"].as_array().expect("nodes 배열");
    let actual: Vec<Value> = nodes
        .iter()
        .map(|value| {
            let root = node_from_json(value);
            match Familiar::create_from_node(&root) {
                None => Value::Null,
                Some(familiar) => json!({
                    "familiar_id": familiar.familiar_id,
                    "mob_id": familiar.mob_id,
                    "monster_card_id": familiar.monster_card_id,
                    "familiar_category": familiar.familiar_category,
                    "skill_id": familiar.skill_id,
                    "skill_effect_after": familiar.skill_effect_after,
                    "range": familiar.range,
                    "familiar_attribute": familiar.familiar_attribute,
                    "cover": cover_json(&familiar.familiar_cover),
                }),
            }
        })
        .collect();

    assert_eq!(Value::Array(actual), expected["nodes"]);
}
