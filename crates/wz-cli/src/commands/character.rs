//! `wz character` / `wz chara-equip` — CharaSim 스탯/슬롯 조회.
//!
//! `Character`/`CharaEquip` 포팅 결과를 헤드리스로 확인하는 명령이다.
//! GDI 아이콘은 쓰지 않고 [`wz_avatar::load_gear_by_id`] 로 읽은 장비의
//! 속성만 집계한다.

use std::path::Path;

use serde_json::json;
use wz_avatar::{
    chara_prop_json, load_gear_by_id, load_set_items, ChangeGearError, CharaEquip, Character,
    FormulaVersion,
};

fn parse_version(text: &str) -> Result<FormulaVersion, String> {
    match text {
        "bigbang" | "Bigbang" | "0" => Ok(FormulaVersion::Bigbang),
        "chaos" | "Chaos" | "1" => Ok(FormulaVersion::Chaos),
        other => Err(format!(
            "알 수 없는 공식 버전입니다: {other} (bigbang|chaos|0|1)"
        )),
    }
}

pub fn cmd_character(
    data: &Path,
    job: i32,
    level: i32,
    version: &str,
    equips: &[i32],
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let version = parse_version(version).map_err(std::io::Error::other)?;
    let mut character = Character::new();
    character.version = version;
    character.status.job = job;
    character.status.level = level;
    let mut sets = load_set_items(data);
    let mut failures = Vec::new();
    for (index, item_id) in equips.iter().enumerate() {
        let Some(gear) = load_gear_by_id(data, *item_id) else {
            failures.push(format!("{item_id}: 장비 이미지를 찾지 못했습니다"));
            continue;
        };
        character.item_slots[0][index] = Some(gear);
        if let Err(error) = character.change_gear(index, &mut sets) {
            failures.push(format!("{item_id}: {}", describe_change_error(error)));
        }
    }
    character.update_props(&mut sets);

    if json {
        let status = &character.status;
        let output = json!({
            "version": character.version.code(),
            "job": status.job,
            "level": status.level,
            "hp": status.hp(),
            "mp": status.mp(),
            "exp": status.exp(),
            "exptnl": status.exptnl(),
            "pop": status.pop(),
            "ap": status.ap(),
            "props": {
                "max_hp": chara_prop_json(&status.max_hp),
                "max_mp": chara_prop_json(&status.max_mp),
                "strength": chara_prop_json(&status.strength),
                "dexterity": chara_prop_json(&status.dexterity),
                "intelligence": chara_prop_json(&status.intelligence),
                "luck": chara_prop_json(&status.luck),
                "pa_damage": chara_prop_json(&status.pa_damage),
                "ma_damage": chara_prop_json(&status.ma_damage),
                "pd_damage": chara_prop_json(&status.pd_damage),
                "md_damage": chara_prop_json(&status.md_damage),
                "p_accurate": chara_prop_json(&status.p_accurate),
                "m_accurate": chara_prop_json(&status.m_accurate),
                "p_evasion": chara_prop_json(&status.p_evasion),
                "m_evasion": chara_prop_json(&status.m_evasion),
                "critical_rate": chara_prop_json(&status.critical_rate),
                "move_speed": chara_prop_json(&status.move_speed),
                "jump": chara_prop_json(&status.jump),
                "critical_damage": chara_prop_json(&status.critical_damage),
                "mastery": chara_prop_json(&status.mastery),
                "damage_rate": chara_prop_json(&status.damage_rate),
                "boss_damage_rate": chara_prop_json(&status.boss_damage_rate),
                "final_damage_rate": chara_prop_json(&status.final_damage_rate),
                "ignore_mob_defence_rate": chara_prop_json(&status.ignore_mob_defence_rate),
                "status_resistance": chara_prop_json(&status.status_resistance),
                "knockback_resistance": chara_prop_json(&status.knockback_resistance),
            },
            "attack": {
                "max": character.calc_attack().0,
                "min": character.calc_attack().1,
            },
            "equip": equipment_json(&character),
            "set_items": sets
                .iter()
                .filter(|set| set.current_count > 0)
                .map(|set| json!({
                    "id": set.set_item_id,
                    "name": set.set_item_name,
                    "count": set.current_count,
                    "effects": set.effects.iter().map(|(count, effect)| json!({
                        "count": count,
                        "enabled": effect.enabled,
                    })).collect::<Vec<_>>(),
                }))
                .collect::<Vec<_>>(),
            "failures": failures,
        });
        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }

    println!(
        "직업 {} / 레벨 {} / HP {}/{} / MP {}/{} / EXP {}/{}",
        character.status.job,
        character.status.level,
        character.status.hp(),
        character.status.max_hp.get_sum(),
        character.status.mp(),
        character.status.max_mp.get_sum(),
        character.status.exp(),
        character.status.exptnl(),
    );
    let props = [
        ("STR", &character.status.strength),
        ("DEX", &character.status.dexterity),
        ("INT", &character.status.intelligence),
        ("LUK", &character.status.luck),
        ("최대 HP", &character.status.max_hp),
        ("최대 MP", &character.status.max_mp),
        ("공격력", &character.status.pa_damage),
        ("마력", &character.status.ma_damage),
        ("방어력", &character.status.pd_damage),
        ("마법방어력", &character.status.md_damage),
        ("명중치", &character.status.p_accurate),
        ("회피치", &character.status.p_evasion),
        ("크리티컬", &character.status.critical_rate),
        ("이동속도", &character.status.move_speed),
        ("점프력", &character.status.jump),
        ("크리티컬 데미지", &character.status.critical_damage),
    ];
    for (label, prop) in props {
        println!("{label}: {}", prop.format_sum());
    }
    let (max, min) = character.calc_attack();
    println!("공격력 계산(원본 CalcAttack): {max} / {min}");
    for (slot, gear) in character.equip.gear_slots.iter().enumerate() {
        if let Some(gear) = gear {
            println!(
                "장비 슬롯 {slot}: {} (type {}, {})",
                gear.item_id,
                gear.gear_type,
                gear.state.name()
            );
        }
    }
    for set in sets.iter().filter(|set| set.current_count > 0) {
        println!(
            "세트 {} {}: {}개",
            set.set_item_id,
            set.set_item_name.as_deref().unwrap_or(""),
            set.current_count
        );
    }
    for failure in &failures {
        eprintln!("경고: {failure}");
    }
    Ok(())
}

fn describe_change_error(error: ChangeGearError) -> String {
    error.message().to_string()
}

fn equipment_json(character: &Character) -> Vec<serde_json::Value> {
    character
        .equip
        .gear_slots
        .iter()
        .enumerate()
        .filter_map(|(slot, gear)| {
            gear.as_ref().map(|gear| {
                json!({
                    "slot": slot,
                    "item": gear.item_id,
                    "type": gear.gear_type,
                    "state": gear.state.name(),
                })
            })
        })
        .chain(
            character
                .equip
                .cash_gear_slots
                .iter()
                .enumerate()
                .filter_map(|(slot, gear)| {
                    gear.as_ref().map(|gear| {
                        json!({
                            "slot": slot,
                            "cash": true,
                            "item": gear.item_id,
                            "type": gear.gear_type,
                            "state": gear.state.name(),
                        })
                    })
                }),
        )
        .collect()
}

pub fn cmd_chara_equip(
    gear_type: i32,
    index: i32,
    range: Option<i32>,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(max_type) = range {
        if json {
            let rows: Vec<serde_json::Value> = (0..=max_type)
                .flat_map(|value| {
                    (-1..=7).map(move |index| {
                        json!([value, index, CharaEquip::get_gear_slot(value, index)])
                    })
                })
                .collect();
            println!("{}", serde_json::to_string(&rows)?);
        } else {
            for value in 0..=max_type {
                let slots: Vec<String> = (-1..=7)
                    .map(|index| format!("{index}:{}", CharaEquip::get_gear_slot(value, index)))
                    .collect();
                println!("{value}: {}", slots.join(" "));
            }
        }
        return Ok(());
    }

    let slot = CharaEquip::get_gear_slot(gear_type, index);
    let empty = CharaEquip::new().get_empty_slot_index(gear_type, false);
    if json {
        println!(
            "{}",
            serde_json::to_string(&json!({
                "gear_type": gear_type,
                "index": index,
                "slot": slot,
                "empty_index": empty,
                "ring_count": wz_avatar::RING_COUNT,
                "pendant_count": wz_avatar::PENDANT_COUNT,
                "slot_count": wz_avatar::SLOT_COUNT,
            }))?
        );
    } else {
        println!("GearType {gear_type} index {index} → slot {slot} (빈 슬롯 인덱스 {empty})");
        println!(
            "반지 {}칸 / 펜던트 {}칸 / 전체 {}칸",
            wz_avatar::RING_COUNT,
            wz_avatar::PENDANT_COUNT,
            wz_avatar::SLOT_COUNT
        );
    }
    Ok(())
}
