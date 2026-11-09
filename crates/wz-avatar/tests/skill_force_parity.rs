//! `Skill.CreateFromNode` 의 `forceCon` 오버레이 경로/존재 판정 parity.
//!
//! fixture 는 `tools/csharp-worldmap skillforce <Data> <cases>` 로 캡처했다.
//! 원본 블록은 `Skill.CreateFromNode` 안에 있어서 하네스가 **실제 C# 메서드**를
//! 호출하고, `FindNode` 만 감싸 Force 경로를 가로챈다. 존재 여부는 실제
//! `Data/UI` 에서 `FindNode` 로 확인한다.
//!
//! `exists` 는 두 방식으로 검증한다.
//!
//! 1. 기대 fixture 의 `exists == true` 경로만 담은 mock lookup
//! 2. `WZ_DATA_ROOT` 가 있으면 실제 `DataRootLookup`
//!
//! 이 클라이언트에는 `Skill/main/Force` 아이콘이 실제로 존재한다
//! (`SkillZero/main/Alpha` 는 없다). `docs/data-availability.md` 참고.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::Value;
use wz_avatar::skill_force::{
    force_icon_exists, force_overlay, force_overlay_outcome, ForceOverlayOutcome,
};
use wz_avatar::{Skill, WzLookup};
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

struct AvailablePaths {
    paths: HashSet<String>,
}

impl WzLookup for AvailablePaths {
    fn find_png(&self, _path: &str) -> Option<PngRef> {
        None
    }

    fn find_node(&self, path: &str) -> Option<Node> {
        self.paths.contains(path).then(|| Node::new("node"))
    }
}

#[test]
fn skill_force_paths_match_csharp() {
    let cases = fixture("skill_force_cases.json");
    let expected = fixture("skill_force_expected.json");
    let rows = expected["rows"].as_array().unwrap();
    let nodes = cases["nodes"].as_array().unwrap();
    assert_eq!(rows.len(), nodes.len());

    let available: HashSet<String> = rows
        .iter()
        .filter(|row| row["exists"] == true)
        .filter_map(|row| row["path"].as_str().map(str::to_string))
        .collect();
    let lookup = AvailablePaths { paths: available };

    for (index, (row, element)) in rows.iter().zip(nodes).enumerate() {
        let node = node_from_json(element);
        let skill = Skill::create_from_node(&node, &[], &node)
            .unwrap_or_else(|| panic!("#{index} Skill 생성 실패"));
        let outcome = force_overlay_outcome(&skill);

        let outcome_name = match &outcome {
            ForceOverlayOutcome::NotApplicable => "NotApplicable".to_string(),
            ForceOverlayOutcome::NoPath => "NoPath".to_string(),
            ForceOverlayOutcome::LevelCommonOnly(_) => "LevelCommonOnly".to_string(),
            ForceOverlayOutcome::InvalidNumber(_) => "InvalidNumber".to_string(),
            ForceOverlayOutcome::Ready(overlay) => {
                if force_icon_exists(overlay, &lookup) {
                    "Overlay".to_string()
                } else {
                    "MissingIcon".to_string()
                }
            }
        };
        assert_eq!(
            outcome_name,
            row["outcome"].as_str().unwrap(),
            "#{index} outcome"
        );

        let expected_path = row["path"].as_str();
        match &outcome {
            ForceOverlayOutcome::Ready(overlay) => {
                assert_eq!(Some(overlay.path.as_str()), expected_path, "#{index} path");
            }
            _ => assert_eq!(expected_path, None, "#{index} 예상치 못한 경로"),
        }

        // 원본 예외 매핑도 확인한다.
        match (&outcome, row["exception"].as_str()) {
            (ForceOverlayOutcome::LevelCommonOnly(_), Some("KeyNotFoundException")) => {}
            (ForceOverlayOutcome::InvalidNumber(_), Some("FormatException")) => {}
            (ForceOverlayOutcome::InvalidNumber(_), Some("OverflowException")) => {}
            (_, None) => {}
            (outcome, exception) => panic!("#{index} 예외 불일치: {outcome:?} vs {exception:?}"),
        }
    }
}

#[test]
fn skill_force_icon_existence_matches_real_data() {
    let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(PathBuf::from) else {
        return;
    };
    if !root.join("UI").exists() {
        return;
    }
    let lookup = wz_avatar::DataRootLookup::new(&root);
    let cases = fixture("skill_force_cases.json");
    let expected = fixture("skill_force_expected.json");
    let rows = expected["rows"].as_array().unwrap();
    let nodes = cases["nodes"].as_array().unwrap();

    for (index, (row, element)) in rows.iter().zip(nodes).enumerate() {
        let expected_path = row["path"].as_str();
        let Some(expected_path) = expected_path else {
            continue;
        };
        let node = node_from_json(element);
        let skill = Skill::create_from_node(&node, &[], &node).unwrap();
        let overlay = force_overlay(&skill).unwrap_or_else(|| panic!("#{index} 경로가 없다"));
        assert_eq!(overlay.path, expected_path);
        assert_eq!(
            force_icon_exists(&overlay, &lookup),
            row["exists"].as_bool().unwrap(),
            "#{index} 실제 UI 데이터 존재 여부: {expected_path}"
        );
    }
}
