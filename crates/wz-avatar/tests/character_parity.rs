//! `CharacterStatus` / `CharaEquip` / `Character` 를 실제 C# 실행과 대조한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `charstatus` / `charequip` /
//! `character` 모드로 캡처했다.
//!
//! - `charstatus_cases.json` + `charstatus_expected.json`: 합성 `Gear`/`SetItem`
//!   12 시나리오(전 필드/상태/세트 활성화) + `CalcAttack` 288케이스(double
//!   비트) + `ExpToNextLevel` 0..300 + `CheckJobReq` 72케이스.
//! - `charequip_cases.json` + `charequip_expected.json`: 슬롯 매핑 18,387조합
//!   (타입 0..2000 + enum 경계값 × index -1..7) + 빈 슬롯 11 + 추가/교체 39.
//! - `character_cases.json` + `character_expected.json`: 실제 WZ 장비 로딩
//!   시나리오. `WZ_DATA_ROOT` 가 있을 때만 실행한다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use wz_avatar::addition::Addition;
use wz_avatar::chara_equip::CharaEquip;
use wz_avatar::{
    get_gear_type, ChangeGearError, Character, CharacterStatus, FormulaVersion, Gear, GearDeps,
    GearState, SetItem, SetItemEffect, SetItemIDPart, SetProp,
};
use wz_core::WzArchive;
use wz_db::chara_prop::CharaProp;
use wz_db::gear_prop::GearPropType;
use wz_db::potential::PotentialOption;

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("fixture 를 읽을 수 없습니다: {}", path.display()));
    serde_json::from_str(&text).expect("fixture JSON 파싱 실패")
}

fn data_root() -> Option<PathBuf> {
    std::env::var_os("WZ_DATA_ROOT")
        .map(PathBuf::from)
        .filter(|path| path.exists())
}

fn prop_json(prop: &CharaProp) -> Value {
    json!({
        "base": prop.base_val,
        "gear": prop.gear_add,
        "buff": prop.buff_add,
        "ebuff": prop.e_buff_add,
        "rate": prop.rate,
        "abuff_rate": prop.a_buff_rate,
        "pbuff_rate": prop.p_buff_rate,
        "total_max": prop.total_max,
        "smart": prop.smart,
        "sum": prop.get_sum(),
        "gear_req_sum": prop.get_gear_req_sum(),
        "text": prop.format_sum(),
    })
}

fn status_json(status: &CharacterStatus) -> Value {
    json!({
        "job": status.job,
        "level": status.level,
        "hp": status.hp(),
        "mp": status.mp(),
        "exp": status.exp(),
        "exptnl": status.exptnl(),
        "pop": status.pop(),
        "ap": status.ap(),
        "props": {
            "max_hp": prop_json(&status.max_hp),
            "max_mp": prop_json(&status.max_mp),
            "strength": prop_json(&status.strength),
            "dexterity": prop_json(&status.dexterity),
            "intelligence": prop_json(&status.intelligence),
            "luck": prop_json(&status.luck),
            "pa_damage": prop_json(&status.pa_damage),
            "ma_damage": prop_json(&status.ma_damage),
            "pd_damage": prop_json(&status.pd_damage),
            "md_damage": prop_json(&status.md_damage),
            "p_accurate": prop_json(&status.p_accurate),
            "m_accurate": prop_json(&status.m_accurate),
            "p_evasion": prop_json(&status.p_evasion),
            "m_evasion": prop_json(&status.m_evasion),
            "critical_rate": prop_json(&status.critical_rate),
            "move_speed": prop_json(&status.move_speed),
            "jump": prop_json(&status.jump),
            "critical_damage": prop_json(&status.critical_damage),
            "mastery": prop_json(&status.mastery),
            "damage_rate": prop_json(&status.damage_rate),
            "boss_damage_rate": prop_json(&status.boss_damage_rate),
            "final_damage_rate": prop_json(&status.final_damage_rate),
            "ignore_mob_defence_rate": prop_json(&status.ignore_mob_defence_rate),
            "status_resistance": prop_json(&status.status_resistance),
            "knockback_resistance": prop_json(&status.knockback_resistance),
        },
    })
}

fn parse_state(text: Option<&str>) -> GearState {
    match text {
        Some("enable") => GearState::Enable,
        Some("disable") => GearState::Disable,
        _ => GearState::ItemList,
    }
}

fn build_gear(spec: &Value) -> Gear {
    let id = spec["id"].as_i64().unwrap() as i32;
    let mut gear = Gear {
        item_id: id,
        gear_type: spec
            .get("type")
            .and_then(Value::as_i64)
            .map(|value| value as i32)
            .unwrap_or_else(|| get_gear_type(id)),
        state: parse_state(spec.get("state").and_then(Value::as_str)),
        ..Gear::default()
    };
    if let Some(props) = spec.get("props").and_then(Value::as_array) {
        for prop in props {
            let key = prop[0].as_i64().unwrap() as i32;
            let value = prop[1].as_i64().unwrap() as i32;
            gear.props.insert(GearPropType(key), value);
        }
    }
    if let Some(options) = spec.get("options").and_then(Value::as_array) {
        for (index, option) in options.iter().take(3).enumerate() {
            if option.is_null() {
                continue;
            }
            let mut potential = PotentialOption {
                code: option["code"].as_i64().unwrap() as i32,
                option_type: option
                    .get("option_type")
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
                req_level: option.get("req_level").and_then(Value::as_i64).unwrap_or(0) as i32,
                weight: option.get("weight").and_then(Value::as_i64).unwrap_or(0) as i32,
                summary: None,
                props: BTreeMap::new(),
            };
            if let Some(props) = option.get("props").and_then(Value::as_array) {
                for prop in props {
                    potential.props.insert(
                        GearPropType(prop[0].as_i64().unwrap() as i32),
                        prop[1].as_i64().unwrap() as i32,
                    );
                }
            }
            gear.options[index] = Some(potential);
        }
    }
    if let Some(additions) = spec.get("additions").and_then(Value::as_array) {
        for addition_spec in additions {
            let mut addition = Addition {
                addition_type: wz_avatar::AdditionType::ALL
                    .into_iter()
                    .find(|t| *t as i32 == addition_spec["type"].as_i64().unwrap() as i32),
                con_type: Some(GearPropType(
                    addition_spec["con_type"].as_i64().unwrap() as i32
                )),
                ..Addition::default()
            };
            for value in addition_spec["con_value"].as_array().unwrap() {
                addition.con_value.push(value.as_i64().unwrap() as i32);
            }
            if let Some(props) = addition_spec.get("props").and_then(Value::as_object) {
                for (key, value) in props {
                    addition
                        .props
                        .insert(key.clone(), value.as_str().unwrap().to_string());
                }
            }
            gear.additions.push(addition);
        }
    }
    gear
}

fn build_set_items(root: &Value) -> Vec<SetItem> {
    let mut sets = Vec::new();
    let Some(specs) = root.get("set_items").and_then(Value::as_array) else {
        return sets;
    };
    for spec in specs {
        let mut set = SetItem {
            set_item_id: spec["id"].as_i64().unwrap() as i32,
            ..SetItem::default()
        };
        let items: Vec<i32> = spec["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_i64().unwrap() as i32)
            .collect();
        set.item_ids.add(1, SetItemIDPart::from_ids(&items));
        for effect_spec in spec["effects"].as_array().unwrap() {
            let count = effect_spec["count"].as_i64().unwrap() as i32;
            let mut effect = SetItemEffect::default();
            for (key, value) in effect_spec["props"].as_object().unwrap() {
                if key == "Option" {
                    let mut potentials = Vec::new();
                    for option in value.as_array().unwrap() {
                        let mut potential = PotentialOption {
                            code: option["code"].as_i64().unwrap() as i32,
                            option_type: 0,
                            req_level: 0,
                            weight: 0,
                            summary: None,
                            props: BTreeMap::new(),
                        };
                        for prop in option["props"].as_array().unwrap() {
                            potential.props.insert(
                                GearPropType(prop[0].as_i64().unwrap() as i32),
                                prop[1].as_i64().unwrap() as i32,
                            );
                        }
                        potentials.push(potential);
                    }
                    effect
                        .props
                        .insert("Option".to_string(), SetProp::Option(potentials));
                } else {
                    effect
                        .props
                        .insert(key.clone(), SetProp::Int(value.as_i64().unwrap()));
                }
            }
            set.effects.insert(count, effect);
        }
        sets.push(set);
    }
    sets
}

fn apply_base(status: &mut CharacterStatus, root: &Value) {
    let Some(base) = root.get("base").and_then(Value::as_object) else {
        return;
    };
    for (key, value) in base {
        let value = value.as_i64().unwrap() as i32;
        match key.as_str() {
            "max_hp" => status.max_hp.base_val = value,
            "max_mp" => status.max_mp.base_val = value,
            "str" => status.strength.base_val = value,
            "dex" => status.dexterity.base_val = value,
            "int" => status.intelligence.base_val = value,
            "luk" => status.luck.base_val = value,
            "crit" => status.critical_rate.base_val = value,
            "speed" => status.move_speed.base_val = value,
            "jump" => status.jump.base_val = value,
            "crit_dam" => status.critical_damage.base_val = value,
            "pad" => status.pa_damage.base_val = value,
            "mad" => status.ma_damage.base_val = value,
            "pdd" => status.pd_damage.base_val = value,
            "mdd" => status.md_damage.base_val = value,
            "pacc" => status.p_accurate.base_val = value,
            "macc" => status.m_accurate.base_val = value,
            "peva" => status.p_evasion.base_val = value,
            "meva" => status.m_evasion.base_val = value,
            "mastery" => status.mastery.base_val = value,
            "dam_r" => status.damage_rate.base_val = value,
            "boss_dam_r" => status.boss_damage_rate.base_val = value,
            "final_dam_r" => status.final_damage_rate.base_val = value,
            "ignore_mob_def_r" => status.ignore_mob_defence_rate.base_val = value,
            "status_res" => status.status_resistance.base_val = value,
            "knockback_res" => status.knockback_resistance.base_val = value,
            _ => {}
        }
    }
}

fn equip_json(character: &Character) -> Value {
    json!({
        "gear_slots": character
            .equip
            .gear_slots
            .iter()
            .enumerate()
            .filter_map(|(slot, gear)| gear.as_ref().map(|gear| json!({
                "slot": slot,
                "item": gear.item_id,
                "type": gear.gear_type,
                "state": gear.state.code(),
            })))
            .collect::<Vec<_>>(),
        "cash_slots": character
            .equip
            .cash_gear_slots
            .iter()
            .enumerate()
            .filter_map(|(slot, gear)| gear.as_ref().map(|gear| json!({
                "slot": slot,
                "item": gear.item_id,
                "type": gear.gear_type,
                "state": gear.state.code(),
            })))
            .collect::<Vec<_>>(),
    })
}

fn inventory_json(character: &Character) -> Value {
    json!(character.item_slots[0]
        .iter()
        .enumerate()
        .filter_map(|(slot, gear)| gear.as_ref().map(|gear| json!({
            "slot": slot,
            "item": gear.item_id,
            "state": gear.state.code(),
        })))
        .collect::<Vec<_>>())
}

fn set_items_json(sets: &[SetItem]) -> Value {
    json!(sets
        .iter()
        .map(|set| {
            let mut enabled_ids: Vec<i32> = set
                .item_ids
                .parts
                .iter()
                .flat_map(|(_, part)| {
                    part.item_ids
                        .iter()
                        .filter(|(_, enabled)| **enabled)
                        .map(|(id, _)| *id)
                })
                .collect();
            enabled_ids.sort_unstable();
            json!({
                "id": set.set_item_id,
                "current_count": set.current_count,
                "enabled_ids": enabled_ids,
                "effects": set.effects.iter().map(|(count, effect)| json!({
                    "count": count,
                    "enabled": effect.enabled,
                })).collect::<Vec<_>>(),
            })
        })
        .collect::<Vec<_>>())
}

fn error_result(error: ChangeGearError) -> Value {
    json!({
        "result": "exception",
        "type": "InvalidOperationException",
        "message": error.message(),
    })
}

/// `character` 시나리오 실행. `gears` 는 미리 로딩한 장비.
fn run_scenario(scenario: &Value, set_items: Vec<SetItem>, loaded_gears: Vec<Gear>) -> Value {
    let mut character = Character::new();
    character.version =
        FormulaVersion::from_code(scenario["version"].as_i64().unwrap() as i32).expect("version");
    character.status.job = scenario.get("job").and_then(Value::as_i64).unwrap_or(0) as i32;
    character.status.level = scenario.get("level").and_then(Value::as_i64).unwrap_or(1) as i32;
    apply_base(&mut character.status, scenario);
    if let Some(hp) = scenario.get("hp").and_then(Value::as_i64) {
        character.status.set_hp(hp as i32);
    }
    if let Some(mp) = scenario.get("mp").and_then(Value::as_i64) {
        character.status.set_mp(mp as i32);
    }
    if let Some(exp) = scenario.get("exp").and_then(Value::as_i64) {
        character.status.set_exp(exp);
    }
    if let Some(pop) = scenario.get("pop").and_then(Value::as_i64) {
        character.status.set_pop(pop as i32);
    }
    if let Some(ap) = scenario.get("ap").and_then(Value::as_i64) {
        character.status.set_ap(ap as i32);
    }

    let mut sets = set_items;
    let gears = loaded_gears;

    if let Some(inventory) = scenario.get("inventory").and_then(Value::as_array) {
        for entry in inventory {
            let slot = entry["slot"].as_i64().unwrap() as usize;
            let gear = entry["gear"].as_i64().unwrap() as usize;
            character.item_slots[0][slot] = Some(gears[gear].clone());
        }
    }
    if let Some(equip) = scenario.get("equip").and_then(Value::as_array) {
        for entry in equip {
            let slot = entry["slot"].as_i64().unwrap() as usize;
            let gear_index = entry["gear"].as_i64().unwrap() as usize;
            let cash = entry.get("cash").and_then(Value::as_bool).unwrap_or(false);
            let state = parse_state(
                entry
                    .get("state")
                    .and_then(Value::as_str)
                    .or(Some("enable")),
            );
            let mut gear = gears[gear_index].clone();
            gear.state = state;
            if cash {
                character.equip.cash_gear_slots[slot] = Some(gear);
            } else {
                character.equip.gear_slots[slot] = Some(gear);
            }
        }
    }

    character.update_props(&mut sets);
    let mut results = Vec::new();
    if let Some(actions) = scenario.get("actions").and_then(Value::as_array) {
        for action in actions {
            let kind = action["kind"].as_str().unwrap();
            match kind {
                "change_gear" => {
                    let index = action["item"].as_i64().unwrap() as usize;
                    if character.item_slots[0][index].is_none() {
                        results.push(json!({
                            "action": kind,
                            "item": index,
                            "result": "null_slot",
                        }));
                    } else {
                        match character.change_gear(index, &mut sets) {
                            Ok(()) => results.push(json!({
                                "action": kind,
                                "item": index,
                                "result": "ok",
                            })),
                            Err(error) => {
                                let mut value = error_result(error);
                                value["action"] = json!(kind);
                                results.push(value);
                            }
                        }
                    }
                }
                "remove_gear" => {
                    let slot = action["slot"].as_i64().unwrap() as usize;
                    let cash = action.get("cash").and_then(Value::as_bool).unwrap_or(false);
                    character.remove_equip_slot(slot, cash);
                    results.push(json!({
                        "action": kind,
                        "slot": slot,
                        "result": "ok",
                    }));
                }
                "check_enabled" => {
                    let changed = character.check_gear_enabled(&mut sets);
                    results.push(json!({
                        "action": kind,
                        "changed": changed,
                    }));
                }
                "set_level" => {
                    character.status.level = action["level"].as_i64().unwrap() as i32;
                    results.push(json!({
                        "action": kind,
                        "level": character.status.level,
                    }));
                }
                "set_job" => {
                    character.status.job = action["job"].as_i64().unwrap() as i32;
                    results.push(json!({
                        "action": kind,
                        "job": character.status.job,
                    }));
                }
                "set_pop" => {
                    character
                        .status
                        .set_pop(action["pop"].as_i64().unwrap() as i32);
                    results.push(json!({
                        "action": kind,
                        "pop": character.status.pop(),
                    }));
                }
                "update_props" => {
                    character.update_props(&mut sets);
                    results.push(json!({
                        "action": kind,
                        "result": "ok",
                    }));
                }
                other => results.push(json!({
                    "action": other,
                    "result": "unknown",
                })),
            }
        }
    }

    character.update_props(&mut sets);
    let (max, min) = character.calc_attack();
    json!({
        "name": scenario["name"],
        "version": character.version.code(),
        "status": status_json(&character.status),
        "attack": {
            "max_bits": max.to_bits().to_string(),
            "min_bits": min.to_bits().to_string(),
            "sign": 0,
        },
        "equip": equip_json(&character),
        "inventory": inventory_json(&character),
        "set_items": set_items_json(&sets),
        "action_results": results,
    })
}

fn synthetic_scenarios(root: &Value) -> Vec<Value> {
    let scenarios = root["scenarios"].as_array().unwrap();
    scenarios
        .iter()
        .map(|scenario| {
            let sets = build_set_items(scenario);
            let gears: Vec<Gear> = scenario
                .get("gears")
                .and_then(Value::as_array)
                .map(|gears| gears.iter().map(build_gear).collect())
                .unwrap_or_default();
            run_scenario(scenario, sets, gears)
        })
        .collect()
}

#[test]
fn character_status_and_change_gear_match_csharp() {
    let cases = fixture("charstatus_cases.json");
    let expected = fixture("charstatus_expected.json");
    let actual = synthetic_scenarios(&cases);
    let expected_scenarios = expected["scenarios"].as_array().unwrap();
    assert_eq!(actual.len(), expected_scenarios.len());
    for (index, (actual, expected)) in actual.iter().zip(expected_scenarios).enumerate() {
        assert_eq!(
            actual, expected,
            "시나리오 #{} ({}) 불일치",
            index, cases["scenarios"][index]["name"]
        );
    }

    // CalcAttack — double 비트.
    let expected_attacks = expected["calc_attack_cases"].as_array().unwrap();
    let actual_attacks: Vec<Value> = cases["calc_attack_cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let value = Character::calc_attack_with(
                case[0].as_i64().unwrap() as i32,
                case[1].as_i64().unwrap() as i32,
                case[2].as_i64().unwrap() as i32,
                case[3].as_i64().unwrap() as i32,
                case[4].as_i64().unwrap() as i32,
                case[5].as_i64().unwrap() as i32,
                case[6].as_i64().unwrap() as i32,
                FormulaVersion::from_code(case[7].as_i64().unwrap() as i32).unwrap(),
            );
            json!({
                "input": case.clone(),
                "bits": value.to_bits().to_string(),
            })
        })
        .collect();
    assert_eq!(&actual_attacks, expected_attacks, "CalcAttack 불일치");

    // ExpToNextLevel 0..300.
    let expected_exp = expected["exp_cases"].as_array().unwrap();
    let mut actual_exp = Vec::new();
    let range = cases["exp_range"].as_array().unwrap();
    for level in range[0].as_i64().unwrap() as i32..=range[1].as_i64().unwrap() as i32 {
        actual_exp.push(json!({
            "level": level,
            "value": Character::exp_to_next_level(level),
        }));
    }
    assert_eq!(&actual_exp, expected_exp, "ExpToNextLevel 불일치");

    // CheckJobReq.
    let expected_jobs = expected["check_job_req_cases"].as_array().unwrap();
    let actual_jobs: Vec<Value> = cases["check_job_req_cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let job = case[0].as_i64().unwrap() as i32;
            let base = case[1].as_i64().unwrap() as i32;
            json!({
                "job": job,
                "base": base,
                "result": Character::check_job_req(job, base),
            })
        })
        .collect();
    assert_eq!(&actual_jobs, expected_jobs, "CheckJobReq 불일치");
}

#[test]
fn chara_equip_slot_matrix_matches_csharp() {
    let cases = fixture("charequip_cases.json");
    let expected = fixture("charequip_expected.json");

    let from = cases["type_range"][0].as_i64().unwrap() as i32;
    let to = cases["type_range"][1].as_i64().unwrap() as i32;
    let indices: Vec<i32> = cases["indices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_i64().unwrap() as i32)
        .collect();
    let mut actual_slots = Vec::new();
    for gear_type in from..=to {
        for index in &indices {
            actual_slots.push(json!([
                gear_type,
                index,
                CharaEquip::get_gear_slot(gear_type, *index)
            ]));
        }
    }
    for extra in cases["extra_types"].as_array().unwrap() {
        let gear_type = extra.as_i64().unwrap() as i32;
        for index in &indices {
            actual_slots.push(json!([
                gear_type,
                index,
                CharaEquip::get_gear_slot(gear_type, *index)
            ]));
        }
    }
    let expected_slots = expected["slot_results"].as_array().unwrap();
    assert_eq!(actual_slots.len(), expected_slots.len());
    for (actual, expected) in actual_slots.iter().zip(expected_slots) {
        assert_eq!(actual, expected, "슬롯 매핑 불일치");
    }

    // 빈 슬롯.
    let expected_empty = expected["empty_cases"].as_array().unwrap();
    let actual_empty: Vec<Value> = cases["empty_cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let mut equip = CharaEquip::new();
            apply_equip_initial(&mut equip, case.get("initial"));
            let gear_type = case["type"].as_i64().unwrap() as i32;
            let cash = case.get("cash").and_then(Value::as_bool).unwrap_or(false);
            json!({
                "type": gear_type,
                "cash": cash,
                "index": equip.get_empty_slot_index(gear_type, cash),
            })
        })
        .collect();
    assert_eq!(&actual_empty, expected_empty, "빈 슬롯 불일치");

    // 추가/교체.
    let expected_adds = expected["add_cases"].as_array().unwrap();
    let actual_adds: Vec<Value> = cases["add_cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let mut equip = CharaEquip::new();
            apply_equip_initial(&mut equip, case.get("initial"));
            let gear = build_gear(&case["gear"]);
            let index = case["index"].as_i64().unwrap() as i32;
            let outcome = equip.add_gear_at(gear, index);
            match outcome {
                Some(outcome) => json!({
                    "name": case["name"],
                    "ok": true,
                    "error": Value::Null,
                    "removed": outcome.removed.iter().map(|removed| json!({
                        "item": removed.gear.item_id,
                        "type": removed.gear.gear_type,
                        "state": removed.gear.state.code(),
                    })).collect::<Vec<_>>(),
                    "gear_slots": equip_view(&equip.gear_slots),
                    "cash_slots": equip_view(&equip.cash_gear_slots),
                }),
                None => json!({
                    "name": case["name"],
                    "ok": false,
                    "error": Value::Null,
                    "removed": Vec::<Value>::new(),
                    "gear_slots": equip_view(&equip.gear_slots),
                    "cash_slots": equip_view(&equip.cash_gear_slots),
                }),
            }
        })
        .collect();
    assert_eq!(actual_adds.len(), expected_adds.len());
    for (index, (actual, expected)) in actual_adds.iter().zip(expected_adds).enumerate() {
        assert_eq!(
            actual, expected,
            "장비 추가 케이스 #{} ({}) 불일치",
            index, cases["add_cases"][index]["name"]
        );
    }
}

fn apply_equip_initial(equip: &mut CharaEquip, initial: Option<&Value>) {
    let Some(initial) = initial.and_then(Value::as_array) else {
        return;
    };
    for entry in initial {
        let slot = entry["slot"].as_i64().unwrap() as usize;
        let cash = entry.get("cash").and_then(Value::as_bool).unwrap_or(false);
        let gear = build_gear(&entry["gear"]);
        if cash {
            equip.cash_gear_slots[slot] = Some(gear);
        } else {
            equip.gear_slots[slot] = Some(gear);
        }
    }
}

fn equip_view(slots: &[Option<Gear>]) -> Vec<Value> {
    slots
        .iter()
        .enumerate()
        .filter_map(|(slot, gear)| {
            gear.as_ref().map(|gear| {
                json!({
                    "slot": slot,
                    "item": gear.item_id,
                    "type": gear.gear_type,
                    "state": gear.state.code(),
                })
            })
        })
        .collect()
}

// ── 실제 WZ 장비 모드 ─────────────────────────────────────────────

fn load_real_gear(data_root: &Path, file: &str, image: &str) -> Gear {
    let path = data_root.join(file);
    let archive = WzArchive::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let tree = archive.read_tree().unwrap();
    let entry_name = image.to_string();
    let entry = tree
        .root
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some(entry_name.as_str()))
        .or_else(|| {
            let base = image.trim_end_matches(".img");
            tree.root
                .entries
                .iter()
                .find(|entry| entry.name.as_deref() == Some(base))
        })
        .unwrap_or_else(|| panic!("{file}: {image} 없음"));
    let offset = entry.offset.unwrap();
    let mut node = archive.parse_image_at(offset).unwrap();
    node.name = std::sync::Arc::from(image);
    let deps = GearDeps::load(data_root);
    Gear::create_from_node(&node, &[], &node, &deps).expect("Gear::create_from_node")
}

fn load_real_set_items(data_root: &Path) -> Vec<SetItem> {
    use wz_avatar::create_set_item_from_node;
    let etc = data_root.join("Etc");
    let mut set_root = None;
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&etc)
        .map(|iter| {
            iter.flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("Etc_") && name.ends_with(".wz"))
                })
                .collect()
        })
        .unwrap_or_default();
    entries.sort();
    for path in entries {
        let Ok(archive) = WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        if let Some(entry) = tree
            .root
            .entries
            .iter()
            .find(|entry| entry.name.as_deref() == Some("SetItemInfo.img"))
        {
            if let Some(offset) = entry.offset {
                set_root = archive.parse_image_at(offset).ok();
                break;
            }
        }
    }
    let Some(set_root) = set_root else {
        return Vec::new();
    };
    let option_root = {
        let path = data_root.join("Item/Item_000.wz");
        WzArchive::open(&path).ok().and_then(|archive| {
            let tree = archive.read_tree().ok()?;
            let entry = tree
                .root
                .entries
                .iter()
                .find(|entry| entry.name.as_deref() == Some("ItemOption.img"))?;
            archive.parse_image_at(entry.offset?).ok()
        })
    };
    set_root
        .object_children()
        .iter()
        .filter(|node| node.name.as_ref().parse::<i32>().is_ok())
        .filter_map(|node| create_set_item_from_node(node, option_root.as_ref()))
        .collect()
}

#[test]
fn character_with_real_gear_matches_csharp() {
    let Some(root) = data_root() else {
        return;
    };
    let cases = fixture("character_cases.json");
    let expected = fixture("character_expected.json");
    let expected_scenarios = expected["scenarios"].as_array().unwrap();
    for (index, scenario) in cases["scenarios"].as_array().unwrap().iter().enumerate() {
        let sets = if scenario
            .get("load_set_items")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            load_real_set_items(&root)
        } else {
            Vec::new()
        };
        let gears: Vec<Gear> = scenario["gears"]
            .as_array()
            .unwrap()
            .iter()
            .map(|spec| {
                load_real_gear(
                    &root,
                    spec["file"].as_str().unwrap(),
                    spec["image"].as_str().unwrap(),
                )
            })
            .collect();
        let actual = run_scenario(scenario, sets, gears);
        assert_eq!(
            actual, expected_scenarios[index],
            "실제 장비 시나리오 #{} ({}) 불일치",
            index, scenario["name"]
        );
    }
}
