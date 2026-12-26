//! `wz character` / `wz chara-equip` — CharaSim 스탯/슬롯 조회.
//!
//! `Character`/`CharaEquip` 포팅 결과를 헤드리스로 확인하는 명령이다.
//! GDI 아이콘은 쓰지 않고 [`wz_avatar::load_gear_by_id`] 로 읽은 장비의
//! 속성만 집계한다.

use std::path::Path;

use serde_json::{json, Value};
use wz_avatar::CharaEquip;

pub fn cmd_character(
    data: &Path,
    job: i32,
    level: i32,
    version: &str,
    equips: &[i32],
    json: bool,
    mode: super::daemon::DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    // `character.stats` 연산과 같은 함수·같은 JSON(#110).
    let relayed = super::relay::relay(
        mode,
        "character.stats",
        &[("root", data)],
        json!({ "job": job, "level": level, "version": version, "equips": equips }),
        Ok,
    )?;
    let stats: Value = match relayed {
        Some(stats) => stats,
        None => {
            let sim = wz_app::ops::simulate_character(
                data,
                &wz_app::ops::CharacterRequest {
                    job,
                    level,
                    version,
                    equips,
                },
                &super::ops::local_context(),
            )?;
            wz_app::ops::character_stats_json(&sim)
        }
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&stats)?);
        return Ok(());
    }
    let props = &stats["props"];
    println!(
        "직업 {} / 레벨 {} / HP {}/{} / MP {}/{} / EXP {}/{}",
        stats["job"],
        stats["level"],
        stats["hp"],
        props["max_hp"]["sum"],
        stats["mp"],
        props["max_mp"]["sum"],
        stats["exp"],
        stats["exptnl"],
    );
    for (label, name) in [
        ("STR", "strength"),
        ("DEX", "dexterity"),
        ("INT", "intelligence"),
        ("LUK", "luck"),
        ("최대 HP", "max_hp"),
        ("최대 MP", "max_mp"),
        ("공격력", "pa_damage"),
        ("마력", "ma_damage"),
        ("방어력", "pd_damage"),
        ("마법방어력", "md_damage"),
        ("명중치", "p_accurate"),
        ("회피치", "p_evasion"),
        ("크리티컬", "critical_rate"),
        ("이동속도", "move_speed"),
        ("점프력", "jump"),
        ("크리티컬 데미지", "critical_damage"),
    ] {
        println!("{label}: {}", text(&props[name]["text"]));
    }
    // JSON 표기(`12.0`)가 아니라 수로 쓴다(`12`).
    let attack = |name: &str| stats["attack"][name].as_f64().unwrap_or_default();
    println!(
        "공격력 계산(원본 CalcAttack): {} / {}",
        attack("max"),
        attack("min")
    );
    // 캐시 장비는 `--json` 에만 있다.
    for gear in items(&stats["equip"]).filter(|gear| gear["cash"] != true) {
        println!(
            "장비 슬롯 {}: {} (type {}, {})",
            gear["slot"],
            gear["item"],
            gear["type"],
            text(&gear["state"])
        );
    }
    for set in items(&stats["set_items"]) {
        println!(
            "세트 {} {}: {}개",
            set["id"],
            text(&set["name"]),
            set["count"]
        );
    }
    for failure in items(&stats["failures"]) {
        eprintln!("경고: {}", text(failure));
    }
    Ok(())
}

/// JSON 문자열의 내용(문자열이 아니면 빈 문자열).
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

/// JSON 배열의 항목.
fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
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
