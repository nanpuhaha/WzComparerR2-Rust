//! `wz character` / `wz chara-equip` — CharaSim 스탯/슬롯 조회.
//!
//! `Character`/`CharaEquip` 포팅 결과를 헤드리스로 확인하는 명령이다.
//! GDI 아이콘은 쓰지 않고 [`wz_avatar::load_gear_by_id`] 로 읽은 장비의
//! 속성만 집계한다.

use std::path::Path;

use serde_json::json;
use wz_avatar::CharaEquip;

pub fn cmd_character(
    data: &Path,
    job: i32,
    level: i32,
    version: &str,
    equips: &[i32],
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    // `character.stats` 연산과 같은 함수(#110).
    let sim = wz_app::ops::simulate_character(
        &wz_app::ops::CharacterStatsInput {
            root: data.display().to_string(),
            job,
            level,
            version: Some(version.to_owned()),
            equips: equips.to_vec(),
        },
        &super::ops::local_context(),
    )?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&wz_app::ops::character_stats_json(&sim))?
        );
        return Ok(());
    }
    let character = &sim.character;
    let sets = &sim.sets;
    let failures = &sim.failures;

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
    for failure in failures {
        eprintln!("경고: {failure}");
    }
    Ok(())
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
