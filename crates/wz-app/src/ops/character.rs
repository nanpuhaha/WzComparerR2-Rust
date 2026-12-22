//! `character.stats`: 장비를 차례로 착용한 캐릭터의 능력치(#110).
//!
//! 원본 CharaSim 창의 계산(`Character.ChangeGear`·`UpdateProps`·`CalcAttack`)을 그대로 쓴다.
//! `wz character --json` 과 같은 함수라 출력이 같다. 창(장비창·인벤토리 UI)은 GUI 몫이다.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wz_avatar::{
    chara_prop_json, load_gear_by_id_with, load_set_items, Character, FormulaVersion, GearDeps,
};

use crate::workspace::Workspace;
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

/// 한 번에 착용할 수 있는 장비 수의 상한(인벤토리 한 줄).
pub const MAX_EQUIPS: usize = 96;

/// `character.stats` 입력.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CharacterStatsInput {
    /// 데이터 루트 폴더(`Character`·`Etc/SetItemInfo.img` 등을 읽는다).
    pub root: String,
    /// 직업 코드(기본 0).
    #[serde(default)]
    pub job: i32,
    /// 레벨(기본 1).
    #[serde(default = "default_level")]
    pub level: i32,
    /// 공식 버전 `bigbang`(기본) 또는 `chaos`.
    #[serde(default)]
    pub version: Option<String>,
    /// 차례로 착용할 장비 ID(최대 96개).
    #[serde(default)]
    pub equips: Vec<i32>,
}

const fn default_level() -> i32 {
    1
}

/// `character.stats` 출력. `wz character --json` 과 같은 JSON 이다.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct CharacterStatsOutput(pub Value);

/// 장비를 착용한 캐릭터와 세트 효과, 착용하지 못한 장비.
#[derive(Debug)]
pub struct SimulatedCharacter {
    pub character: Character,
    pub sets: Vec<wz_avatar::SetItem>,
    /// `"<ID>: <이유>"` 꼴.
    pub failures: Vec<String>,
}

/// `bigbang`·`chaos`·`0`·`1`.
///
/// # Errors
///
/// 모르는 값이면 [`AppError`](`invalid_input`).
pub fn parse_formula_version(text: &str) -> Result<FormulaVersion, AppError> {
    match text {
        "bigbang" | "Bigbang" | "0" => Ok(FormulaVersion::Bigbang),
        "chaos" | "Chaos" | "1" => Ok(FormulaVersion::Chaos),
        other => Err(AppError::invalid_input(format!(
            "알 수 없는 공식 버전입니다: {other} (bigbang|chaos|0|1)"
        ))),
    }
}

/// 원본 CharaSim 처럼 장비를 인벤토리에 넣고 차례로 착용한다. `root` 는 데이터 루트다(CLI 가
/// 받은 경로를 그대로 넘긴다. 문자열로 바꾸면 UTF-8 이 아닌 경로가 깨진다).
///
/// # Errors
///
/// 데이터 루트가 없거나, 공식 버전을 모르거나, 장비가 너무 많거나, 취소되면 [`AppError`].
/// 찾지 못하거나 착용하지 못한 장비는 `failures` 에 적고 넘어간다.
pub fn simulate_character(
    root: &Path,
    request: &CharacterRequest<'_>,
    cx: &OpContext,
) -> Result<SimulatedCharacter, AppError> {
    let ws = Workspace::open(root)?;
    ws.require_wz("캐릭터 시뮬레이션")?;
    let root = ws.root();
    let version = parse_formula_version(request.version)?;
    if request.equips.len() > MAX_EQUIPS {
        return Err(AppError::invalid_input(format!(
            "장비는 {MAX_EQUIPS}개까지다({}개)",
            request.equips.len()
        )));
    }
    let mut character = Character::new();
    character.version = version;
    character.status.job = request.job;
    character.status.level = request.level;
    let mut sets = load_set_items(root);
    cx.check_cancelled()?;
    // 장비마다 다시 읽지 않도록 의존 데이터(잠재·스타포스 표 등)는 한 번만 읽는다.
    let deps = GearDeps::load(root);
    let mut failures = Vec::new();
    for (index, item_id) in request.equips.iter().enumerate() {
        cx.check_cancelled()?;
        let gear = load_gear_by_id_with(root, *item_id, &deps, &|| cx.is_cancelled())
            .map_err(|_| AppError::cancelled())?;
        let Some(gear) = gear else {
            failures.push(format!("{item_id}: 장비 이미지를 찾지 못했습니다"));
            continue;
        };
        character.item_slots[0][index] = Some(gear);
        if let Err(error) = character.change_gear(index, &mut sets) {
            failures.push(format!("{item_id}: {}", error.message()));
        }
    }
    character.update_props(&mut sets);
    cx.check_cancelled()?;
    Ok(SimulatedCharacter {
        character,
        sets,
        failures,
    })
}

/// [`simulate_character`] 의 요청(데이터 루트 밖의 입력).
#[derive(Debug, Clone, Copy)]
pub struct CharacterRequest<'a> {
    pub job: i32,
    pub level: i32,
    /// `bigbang`·`chaos`·`0`·`1`.
    pub version: &'a str,
    pub equips: &'a [i32],
}

fn equipment_json(character: &Character) -> Vec<Value> {
    let normal = character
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
        });
    let cash = character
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
        });
    normal.chain(cash).collect()
}

/// [`simulate_character`] 결과의 JSON(`wz character --json` 과 같은 모양).
#[must_use]
pub fn character_stats_json(sim: &SimulatedCharacter) -> Value {
    let character = &sim.character;
    let status = &character.status;
    let (max, min) = character.calc_attack();
    json!({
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
            "max": max,
            "min": min,
        },
        "equip": equipment_json(character),
        "set_items": sim.sets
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
        "failures": sim.failures,
    })
}

/// `character.stats`: 장비를 착용한 캐릭터 능력치(원본 CharaSim 계산).
#[derive(Debug)]
pub struct CharacterStats;

impl Operation for CharacterStats {
    const NAME: &'static str = "character.stats";
    type Input = CharacterStatsInput;
    type Output = CharacterStatsOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "장비 ID 들을 차례로 착용한 캐릭터의 능력치·공격력·착용 슬롯·세트 효과(원본 CharaSim `ChangeGear`·`UpdateProps`·`CalcAttack`). 착용하지 못한 장비는 failures 에 이유를 적는다",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        _engine: &Engine,
        input: CharacterStatsInput,
        cx: &OpContext,
    ) -> Result<CharacterStatsOutput, AppError> {
        let sim = simulate_character(
            Path::new(&input.root),
            &CharacterRequest {
                job: input.job,
                level: input.level,
                version: input.version.as_deref().unwrap_or("bigbang"),
                equips: &input.equips,
            },
            cx,
        )?;
        Ok(CharacterStatsOutput(character_stats_json(&sim)))
    }
}
