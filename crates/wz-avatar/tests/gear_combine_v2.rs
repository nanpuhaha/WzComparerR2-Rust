//! `Gear.CombinePropertiesV2`(seotbeo `a718a32`, 릴리스 `m26111600`) 이식 시험.
//!
//! 기대값은 원본 C# 본문을 손으로 따라간 것이다. C# 하네스 `gearcombinev2` 가
//! 같은 케이스를 실제로 돌린 결과(`fixtures/gear_combine_v2_expected.json`)가 있으면
//! [`matches_csharp_fixture`] 가 그것과도 비교한다.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use wz_avatar::{
    build_set_item_tooltip, combine_properties_v2, combine_properties_v2_object,
    CombinePropertiesError, CombinedPropValue, PropValue, SetItem, SetItemEffect, SetProp,
};
use wz_db::gear_prop::GearPropType;

fn p(name: &str) -> GearPropType {
    GearPropType::parse_exact(name).unwrap_or_else(|| panic!("{name}"))
}

fn int_map(pairs: &[(&str, i32)]) -> BTreeMap<GearPropType, i32> {
    pairs.iter().map(|(name, v)| (p(name), *v)).collect()
}

fn names(rows: &[(GearPropType, CombinedPropValue)]) -> Vec<(String, Value)> {
    rows.iter()
        .map(|(prop, value)| {
            let value = match value {
                CombinedPropValue::Value(PropValue::Int(v)) => json!(v),
                CombinedPropValue::Value(PropValue::Float(v)) => json!(f64::from(*v)),
                CombinedPropValue::Value(PropValue::Double(v)) => json!(v),
                CombinedPropValue::AllStatHp { all_stat, hp } => json!([all_stat, hp]),
            };
            (prop.name().unwrap_or("?").to_string(), value)
        })
        .collect()
}

fn v2(pairs: &[(&str, i32)]) -> Vec<(String, Value)> {
    names(&combine_properties_v2(&int_map(pairs)))
}

fn row(name: &str, value: Value) -> (String, Value) {
    (name.to_string(), value)
}

#[test]
fn all_stat_with_hp_only() {
    // V1 은 HP 가 올스탯×25 일 때만 묶었다. V2 는 값과 상관없이 묶는다.
    assert_eq!(
        v2(&[("incAllStat", 20), ("incMHP", 1000)]),
        vec![row("incAllStat_incMHP", json!([20, 1000]))]
    );
}

#[test]
fn all_stat_with_equal_hp_mp() {
    assert_eq!(
        v2(&[("incAllStat", 10), ("incMHP", 500), ("incMMP", 500)]),
        vec![row("incAllStat_incMHP_incMMP", json!([10, 500]))]
    );
}

#[test]
fn all_stat_with_unequal_hp_mp_stays_apart() {
    assert_eq!(
        v2(&[("incAllStat", 10), ("incMHP", 500), ("incMMP", 400)]),
        vec![
            row("incAllStat", json!(10)),
            row("incMHP", json!(500)),
            row("incMMP", json!(400)),
        ]
    );
}

#[test]
fn hp_mp_pair_without_all_stat() {
    assert_eq!(
        v2(&[("incMHP", 300), ("incMMP", 300)]),
        vec![row("incMHP_incMMP", json!(300))]
    );
}

#[test]
fn other_pairs_match_v1() {
    assert_eq!(
        v2(&[
            ("incMHPr", 5),
            ("incMMPr", 5),
            ("incPAD", 30),
            ("incMAD", 30),
            ("incPDD", 100),
            ("incMDD", 100),
            ("incACC", 4),
            ("incEVA", 4),
        ]),
        vec![
            row("incMHPr_incMMPr", json!(5)),
            row("incPAD_incMAD", json!(30)),
            row("incPDD_incMDD", json!(100)),
            row("incACC_incEVA", json!(4)),
        ]
    );
    assert_eq!(
        v2(&[("incPAD", 30), ("incMAD", 31)]),
        vec![row("incPAD", json!(30)), row("incMAD", json!(31))]
    );
}

#[test]
fn no_mhp25_branches() {
    // V1 의 `incAllStat_incMHP25`·`incAllStat_incMHP50_incMMP50` 은 만들지 않는다.
    assert_eq!(
        v2(&[("incAllStat", 2), ("incMHP", 50)]),
        vec![row("incAllStat_incMHP", json!([2, 50]))]
    );
    assert_eq!(
        v2(&[("incAllStat", 2), ("incMHP", 100), ("incMMP", 100)]),
        vec![row("incAllStat_incMHP_incMMP", json!([2, 100]))]
    );
}

#[test]
fn already_combined_keys_swallow_sources() {
    // 입력에 이미 합성 키가 있으면 원본처럼 원래 키를 건너뛴다(값은 입력 그대로).
    assert_eq!(
        v2(&[("incAllStat_incMHP", 7), ("incAllStat", 2), ("incMHP", 50)]),
        vec![row("incAllStat_incMHP", json!(7))]
    );
    assert_eq!(
        v2(&[
            ("incMHP_incMMP", 5),
            ("incAllStat", 2),
            ("incMHP", 5),
            ("incMMP", 5)
        ]),
        vec![
            row("incAllStat_incMHP_incMMP", json!([2, 5])),
            row("incMHP_incMMP", json!(5)),
        ]
    );
}

#[test]
fn object_errors() {
    let mhp = p("incMHP");
    let all = p("incAllStat");
    assert_eq!(
        combine_properties_v2_object(&[(all, PropValue::Float(2.0)), (mhp, PropValue::Int(50))]),
        Err(CombinePropertiesError::NotInt(all))
    );
    assert_eq!(
        combine_properties_v2_object(&[(all, PropValue::Int(2)), (mhp, PropValue::Float(50.0))]),
        Err(CombinePropertiesError::NotInt(mhp))
    );
    // HP·MP 값의 타입이 달라 `object.Equals` 가 거짓이면 언박싱 없이 따로 남는다.
    let mmp = p("incMMP");
    assert_eq!(
        combine_properties_v2_object(&[
            (all, PropValue::Float(2.0)),
            (mhp, PropValue::Int(50)),
            (mmp, PropValue::Float(50.0)),
        ])
        .map(|rows| names(&rows)),
        Ok(vec![
            row("incAllStat", json!(2.0)),
            row("incMHP", json!(50)),
            row("incMMP", json!(50.0)),
        ])
    );
    let str_ = p("incSTR");
    assert_eq!(
        combine_properties_v2_object(&[(str_, PropValue::Int(1)), (str_, PropValue::Int(2))]),
        Err(CombinePropertiesError::DuplicateKey(str_))
    );
}

fn set_with(props: &[(&str, i64)]) -> SetItem {
    let mut effect = SetItemEffect {
        enabled: true,
        ..Default::default()
    };
    for (name, value) in props {
        effect
            .props
            .insert((*name).to_string(), SetProp::Int(*value));
    }
    let mut set = SetItem {
        set_item_id: 1,
        complete_count: 2,
        ..Default::default()
    };
    set.effects.insert(2, effect);
    set
}

#[test]
fn set_tooltip_combines_when_asked() {
    let set = set_with(&[
        ("incAllStat", 20),
        ("incMHP", 1000),
        ("incPAD", 30),
        ("incMAD", 30),
    ]);
    let lines = &build_set_item_tooltip(&set, None, true).effects[0].lines;
    assert_eq!(
        lines,
        &vec![
            "올스탯: +20, 최대 HP : +1000".to_string(),
            "공격력 / 마력 : +30".to_string(),
        ]
    );

    let set = set_with(&[("incAllStat", 10), ("incMHP", 500), ("incMMP", 500)]);
    let lines = &build_set_item_tooltip(&set, None, true).effects[0].lines;
    assert_eq!(
        lines,
        &vec!["올스탯: +10, 최대 HP / 최대 MP : +500".to_string()]
    );
}

#[test]
fn set_tooltip_without_combine_keeps_lines_in_prop_order() {
    // 원본 `SortedDictionary<GearPropType, ..>` 순서(이름 순이 아님)와 `PropsV5` 거르기.
    let set = set_with(&[
        ("incPAD", 30),
        ("incMHP", 1000),
        ("incAllStat", 20),
        ("incACC", 5),
    ]);
    let lines = &build_set_item_tooltip(&set, None, false).effects[0].lines;
    assert_eq!(
        lines,
        &vec![
            "올스탯 : +20".to_string(),
            "최대 HP : +1000".to_string(),
            "공격력 : +30".to_string(),
        ]
    );
}

#[test]
fn set_tooltip_keeps_out_of_range_values() {
    // `as i32` 로 자르면 4294967326 이 30 이 되어 incMAD 30 과 잘못 합쳐진다.
    let wide = (1_i64 << 32) + 30;
    let set = set_with(&[("incPAD", wide), ("incMAD", 30), ("incSTR", wide)]);
    for combine in [true, false] {
        let lines = &build_set_item_tooltip(&set, None, combine).effects[0].lines;
        assert_eq!(
            lines,
            &vec![
                format!("STR : +{wide}"),
                format!("공격력 : +{wide}"),
                "마력 : +30".to_string(),
            ],
            "combine={combine}"
        );
    }
    // 올스탯 쌍도 범위 밖 HP 와는 묶지 않는다.
    let set = set_with(&[("incAllStat", 10), ("incMHP", wide)]);
    let lines = &build_set_item_tooltip(&set, None, true).effects[0].lines;
    assert_eq!(
        lines,
        &vec!["올스탯 : +10".to_string(), format!("최대 HP : +{wide}")]
    );
}

/// C# 하네스 `gearcombinev2` 출력과 대조한다. fixture 가 아직 없으면 건너뛴다.
#[test]
fn matches_csharp_fixture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/gear_combine_v2_expected.json");
    // fixture 가 아직 없을 때만 건너뛴다(#225 에 미검증으로 남김). 있는데 못 읽으면 실패.
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            eprintln!(
                "skip: {} 없음 (C# 하네스 gearcombinev2 로 생성)",
                path.display()
            );
            return;
        }
        Err(err) => panic!("{}: {err}", path.display()),
    };
    let expected: Value = serde_json::from_str(&text).unwrap();
    let cases = expected["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let input: Vec<(GearPropType, PropValue)> = case["input"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let prop = GearPropType(r[0].as_i64().unwrap() as i32);
                let value = match r[1].as_str().unwrap() {
                    "int" => PropValue::Int(r[2].as_i64().unwrap() as i32),
                    "float" => PropValue::Float(r[2].as_f64().unwrap() as f32),
                    other => panic!("{id}: {other}"),
                };
                (prop, value)
            })
            .collect();
        match combine_properties_v2_object(&input) {
            Ok(rows) => {
                assert!(case["error"].is_null(), "{id}: C# 은 {}", case["error"]);
                let got: Vec<Value> = rows
                    .iter()
                    .map(|(prop, value)| match value {
                        CombinedPropValue::Value(PropValue::Int(v)) => {
                            json!([prop.value(), "int", v])
                        }
                        CombinedPropValue::Value(PropValue::Float(v)) => {
                            json!([prop.value(), "float", f64::from(*v)])
                        }
                        CombinedPropValue::Value(PropValue::Double(v)) => {
                            json!([prop.value(), "double", v])
                        }
                        CombinedPropValue::AllStatHp { all_stat, hp } => {
                            json!([prop.value(), "list", [all_stat, hp]])
                        }
                    })
                    .collect();
                let want = case["output"].as_array().unwrap();
                assert_eq!(got.len(), want.len(), "{id} 행 수");
                for (g, w) in got.iter().zip(want) {
                    assert_eq!(g[0], w[0], "{id} 키");
                    assert_eq!(g[1], w[1], "{id} 타입");
                    if g[1] == "list" {
                        assert_eq!(g[2], w[2], "{id} 값");
                    } else {
                        assert_eq!(g[2].as_f64(), w[2].as_f64(), "{id} 값");
                    }
                }
            }
            Err(error) => {
                let want = match error {
                    CombinePropertiesError::DuplicateKey(_) => "ArgumentException",
                    CombinePropertiesError::NotInt(_) => "InvalidCastException",
                };
                assert_eq!(case["error"].as_str(), Some(want), "{id}");
            }
        }
    }
}
