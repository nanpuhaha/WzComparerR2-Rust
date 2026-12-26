//! 세트 효과 문구를 원본 `SetItemTooltipRender22` 와 대조한다.
//!
//! 기준 `fixtures/set_tooltip_v22_expected.json` 은 C# `settooltip` 이 릴리스
//! `m26102401` 에서 가로챈 출력이다.

use serde_json::Value;
use wz_avatar::{
    build_set_item_tooltip, SetItem, SetItemActiveSkill, SetItemBonusByTime, SetItemEffect,
    SetItemOptionToMob, SetProp,
};

/// 최신 릴리스 `m26111600` 은 올스탯 합산 줄의 형식만 바꿨다. 그 릴리스로 실행한
/// 기준은 아직 없어 소스의 형식을 여기서 적용한다.
fn as_latest(line: &str) -> String {
    match line.strip_prefix("올스탯: ") {
        Some(rest) => format!("올스탯  {}", rest.replace(" : +", "  +")),
        None => line.to_string(),
    }
}

fn int(value: &Value) -> i32 {
    value.as_i64().unwrap() as i32
}

/// `[["incPAD", 5], ..]` — 원본이 넣은 순서로 그리므로 배열이다.
fn pairs(value: &Value) -> Vec<(String, i64)> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_i64().unwrap()))
        .collect()
}

fn list<T>(value: &Value, item: impl Fn(&Value) -> T) -> Vec<T> {
    value.as_array().unwrap().iter().map(item).collect()
}

fn set_from(case: &Value) -> SetItem {
    let mut set = SetItem {
        set_item_id: int(&case["set_item_id"]),
        complete_count: int(&case["complete_count"]),
        ..Default::default()
    };
    for e in case["effects"].as_array().unwrap() {
        let mut effect = SetItemEffect {
            enabled: true,
            ..Default::default()
        };
        if let Some(props) = e["props"].as_object() {
            for (name, value) in props {
                effect
                    .props
                    .insert(name.clone(), SetProp::Int(value.as_i64().unwrap()));
            }
        }
        if let Some(value) = e.get("active_skill") {
            let skills = list(value, |s| SetItemActiveSkill {
                skill_id: int(&s["skill_id"]),
                level: int(&s["level"]),
            });
            effect
                .props
                .insert("activeSkill".to_string(), SetProp::ActiveSkill(skills));
        }
        if let Some(value) = e.get("bonus_by_time") {
            let bonuses = list(value, |b| SetItemBonusByTime {
                term_start: int(&b["term_start"]),
                props: pairs(&b["props"]),
            });
            effect
                .props
                .insert("bonusByTime".to_string(), SetProp::BonusByTime(bonuses));
        }
        if let Some(value) = e.get("option_to_mob") {
            let options = list(value, |o| SetItemOptionToMob {
                mob_name: o["mob_name"].as_str().map(str::to_string),
                mobs: list(&o["mobs"], int),
                props: pairs(&o["props"]),
            });
            effect
                .props
                .insert("OptionToMob".to_string(), SetProp::OptionToMob(options));
        }
        set.effects.insert(int(&e["count"]), effect);
    }
    set
}

#[test]
fn set_tooltip_lines_match_csharp() {
    let cases: Value =
        serde_json::from_str(include_str!("fixtures/set_tooltip_v22_cases.json")).unwrap();
    let expected: Value =
        serde_json::from_str(include_str!("fixtures/set_tooltip_v22_expected.json")).unwrap();

    let mut compared = 0;
    let mut crashed = Vec::new();
    let mut different = Vec::new();
    for out in expected["cases"].as_array().unwrap() {
        let id = out["id"].as_str().unwrap();
        let combine = out["combine"].as_bool().unwrap();
        // 원본이 예외로 멈춘 케이스는 대조할 끝이 없다.
        if !out["error"].is_null() {
            crashed.push(id);
            continue;
        }
        let case = cases["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap();
        let tooltip = build_set_item_tooltip(&set_from(case), None, combine);
        let actual: Vec<String> = tooltip
            .effects
            .into_iter()
            .flat_map(|e| std::iter::once(e.title).chain(e.lines))
            .collect();
        let want: Vec<String> = out["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| as_latest(line.as_str().unwrap()))
            .collect();
        compared += 1;
        if actual != want {
            different.push(format!(
                "{id} combine={combine}\n  C#   {want:?}\n  Rust {actual:?}"
            ));
        }
    }
    assert_eq!(crashed, ["no_prop_string", "no_prop_string"]);
    assert_eq!(compared, 32);
    assert!(different.is_empty(), "{}", different.join("\n"));
}
