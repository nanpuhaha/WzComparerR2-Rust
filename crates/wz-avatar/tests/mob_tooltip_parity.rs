//! `MobTooltipRenderer` 의 텍스트 블록 parity.
//!
//! fixture 는 `tools/csharp-worldmap mobtooltip <Data> <cases>` 로 캡처했다.
//! 원본 `Render` 는 GDI 라 macOS 에서 직접 호출할 수 없으므로, 하네스는
//! `TooltipTextReference.cs` 에 **문자열 구간만** 원본 소스 그대로 옮긴 참조
//! 구현이다. 이름/등장 위치는 **실제 `Data`** 의 `StringLinker` 와
//! `Etc/MobLocation.img` 에서 읽는다.
//!
//! 이 클라이언트는 Mob `info` 가 227/3,524 이미지뿐이고 `level`/`elemAttr` 은
//! 0건이라, 스탯/속성은 합성 `info` 로 검증한다 (`docs/data-availability.md`).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};
use wz_avatar::{mob_tooltip, Mob, MobLocationEntry};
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
        } else if let Some(l) = v.get("Long") {
            ImageValue::Long(l.as_i64().unwrap())
        } else if let Some(f) = v.get("Float") {
            ImageValue::Float(f.as_f64().unwrap() as f32)
        } else if let Some(b) = v.get("Bool") {
            ImageValue::Bool(b.as_bool().unwrap())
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
fn mob_tooltip_blocks_match_csharp() {
    let cases = fixture("mob_tooltip_cases.json");
    let expected = fixture("mob_tooltip_expected.json");
    let rows = expected["rows"].as_array().unwrap();
    let nodes = cases["nodes"].as_array().unwrap();
    assert_eq!(rows.len(), nodes.len());

    for (index, (row, element)) in rows.iter().zip(nodes).enumerate() {
        let node = node_from_json(element);
        let mob = Mob::create_from_node(&node, &[], &node, None)
            .unwrap_or_else(|| panic!("#{index} Mob 생성 실패"));

        let self_name = row["name"].as_str().filter(|name| *name != "(null)");
        let mut names: BTreeMap<i32, String> = BTreeMap::new();
        if let Some(name) = self_name {
            names.insert(mob.id, name.to_string());
        }
        if let Some(entries) = row["revive_names"].as_array() {
            for entry in entries {
                if let Some(name) = entry["name"].as_str() {
                    names.insert(entry["id"].as_i64().unwrap() as i32, name.to_string());
                }
            }
        }

        let mut map_names: BTreeMap<i32, String> = BTreeMap::new();
        let mut locations: Vec<MobLocationEntry> = Vec::new();
        if let Some(entries) = row["location_entries"].as_array() {
            for entry in entries {
                let raw = entry["raw"].as_str().unwrap().to_string();
                let map_id = entry["map_id"].as_i64().unwrap_or(-1) as i32;
                if let Some(name) = entry["map_name"].as_str() {
                    map_names.insert(map_id, name.to_string());
                }
                locations.push((raw, (map_id >= 0).then_some(map_id)));
            }
        }

        let name_of = |id: i32| names.get(&id).cloned();
        let map_name = |id: i32| map_names.get(&id).cloned();
        let tooltip = mob_tooltip(&mob, &name_of, &locations, &map_name);

        let actual = json!({
            "node": node.name.as_ref(),
            "id": mob.id,
            "name": tooltip.name,
            "id_text": tooltip.id_text,
            "blocks": tooltip.blocks,
            "locations": tooltip.locations,
        });
        for field in ["node", "id", "name", "id_text", "blocks", "locations"] {
            assert_eq!(&actual[field], &row[field], "#{index} {field}");
        }
    }
}
