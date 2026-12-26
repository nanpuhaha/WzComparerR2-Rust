//! `SetItemTooltipRender22` 순수 텍스트 모델.
//!
//! 원본 `WzComparerR2/CharaSimControl/SetItemTooltipRender22.cs` 의 GDI 비의존
//! 텍스트/상태 구성 부분을 이식한다.

use std::collections::{BTreeMap, HashSet};

use wz_db::gear_prop::GearPropType;
use wz_db::linker::StringLinker;
use wz_db::{gear_type_string, get_gear_type, get_gender};

use crate::gear::{combine_properties_v2, is_v5_support_prop_type, CombinedPropValue, PropValue};
use crate::gear_tooltip::gear_prop_line;
use crate::set_item::{SetItem, SetItemEffect, SetItemOptionToMob, SetProp};

const INC_ALL_STAT_MHP: GearPropType = GearPropType::named("incAllStat_incMHP");
const INC_ALL_STAT_MHP_MMP: GearPropType = GearPropType::named("incAllStat_incMHP_incMMP");

/// 세트 효과 한 줄을 그릴 값.
enum EffectProp<'a> {
    Int(i64),
    AllStatHp { all_stat: i32, hp: i32 },
    Other(&'a SetProp),
}

/// 원본 `effect.Value.PropsV5` 와 `IsCombineProperties ? Gear.CombinePropertiesV2(..) : ..`.
///
/// `SetItemEffect.props` 는 `SortedDictionary<GearPropType, object>` 라 키 번호 순으로
/// 돌고, `PropsV5` 는 `Gear.IsV5SupportPropType` 이 거짓인 키(`incMDD`·`incACC`·`incEVA`
/// 계열)를 뺀다. 합산은 `i32` 범위의 int 값만 대상이라 목록 값(`Option` 등)과 범위 밖
/// 값은 그대로 둔다.
fn effect_props(effect: &SetItemEffect, combine: bool) -> Vec<(GearPropType, EffectProp<'_>)> {
    let mut v5: Vec<(GearPropType, &SetProp)> = effect
        .props
        .iter()
        .filter_map(|(name, value)| Some((GearPropType::parse_exact(name)?, value)))
        .filter(|(prop, _)| is_v5_support_prop_type(*prop))
        .collect();
    v5.sort_by_key(|(prop, _)| *prop);
    if !combine {
        return v5
            .into_iter()
            .map(|(prop, value)| match value {
                SetProp::Int(v) => (prop, EffectProp::Int(*v)),
                other => (prop, EffectProp::Other(other)),
            })
            .collect();
    }
    // 원본 값은 `int` 다. 파서가 `i64` 로 보존한 범위 밖 값은 잘라서 합치면 다른
    // 값끼리 같아질 수 있어, 합산에 넣지 않고 원래 값으로 따로 그린다.
    let mut ints: BTreeMap<GearPropType, i32> = BTreeMap::new();
    let mut wide: Vec<(GearPropType, i64)> = Vec::new();
    for (prop, value) in &v5 {
        if let SetProp::Int(v) = value {
            match i32::try_from(*v) {
                Ok(v) => {
                    ints.insert(*prop, v);
                }
                Err(_) => wide.push((*prop, *v)),
            }
        }
    }
    let mut out: Vec<(GearPropType, EffectProp<'_>)> = combine_properties_v2(&ints)
        .into_iter()
        .map(|(prop, value)| match value {
            CombinedPropValue::Value(PropValue::Int(v)) => (prop, EffectProp::Int(i64::from(v))),
            CombinedPropValue::Value(PropValue::Float(v)) => (prop, EffectProp::Int(v as i64)),
            CombinedPropValue::Value(PropValue::Double(v)) => (prop, EffectProp::Int(v as i64)),
            CombinedPropValue::AllStatHp { all_stat, hp } => {
                (prop, EffectProp::AllStatHp { all_stat, hp })
            }
        })
        .collect();
    out.extend(wide.into_iter().map(|(prop, v)| (prop, EffectProp::Int(v))));
    out.extend(v5.into_iter().filter_map(|(prop, value)| match value {
        SetProp::Int(_) => None,
        other => Some((prop, EffectProp::Other(other))),
    }));
    out.sort_by_key(|(prop, _)| *prop);
    out
}

/// 원본 `SetItemOptionToMob.ConvertSummary`.
fn option_to_mob_line(op: &SetItemOptionToMob) -> String {
    let mob = op
        .mob_name
        .clone()
        .or_else(|| op.mobs.first().map(i32::to_string))
        .unwrap_or_default();
    let mut line = format!("{mob} 공격시 ");
    for (key, value) in &op.props {
        match key.as_str() {
            "damR" => line.push_str(&format!("데미지 {value}% 증가, ")),
            _ => {
                line.push_str(&gear_prop_line(key, *value).unwrap_or_default());
                line.push_str(", ");
            }
        }
    }
    // 원본은 속성이 없어도 마지막 두 글자를 자른다.
    line.pop();
    line.pop();
    line
}

/// 세트 파츠 한 줄.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetItemPartLine {
    pub type_name: String,
    pub item_name: String,
    pub enabled: bool,
    pub by_gender_names: Vec<String>,
}

/// 세트 효과 한 구간 (`N세트 효과` 또는 월드 내 중복 착용 효과).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetItemEffectSection {
    pub count: i32,
    pub title: String,
    pub enabled: bool,
    pub lines: Vec<String>,
}

/// `SetItemTooltipRender22` 의 텍스트 모델.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetItemTooltip {
    pub set_item_id: i32,
    pub title: String,
    pub count_label: String,
    pub parts: Vec<SetItemPartLine>,
    pub effects: Vec<SetItemEffectSection>,
}

fn append_gender_suffix(name: &mut String, item_id: i32) {
    match get_gender(item_id) {
        0 => name.push_str(" (남)"),
        1 => name.push_str(" (여)"),
        _ => {}
    }
}

fn set_item_gear_type_label(gear_type: i32) -> &'static str {
    let key = gear_type.to_string();
    gear_type_string(&key).unwrap_or("장비")
}

/// `SetItemTooltipRender22` 텍스트 구성을 생성한다.
pub fn build_set_item_tooltip(
    set: &SetItem,
    linker: Option<&StringLinker>,
    combine_properties: bool,
) -> SetItemTooltip {
    let title = set.set_item_name.clone().unwrap_or_default();
    let max_count = if set.parts {
        set.item_ids.parts.len() as i32
    } else {
        set.effects.keys().copied().max().unwrap_or(0)
    };
    let count_label = format!("{} #$g/ {}", set.current_count, max_count);

    let mut parts = Vec::new();
    if set.set_item_id > 0 {
        let mut seen = HashSet::new();
        for (_part_id, part) in &set.item_ids.parts {
            let mut item_name = part.represent_name.clone().unwrap_or_default();
            let mut type_name = part.type_name.clone();

            if (item_name.is_empty() || type_name.as_deref().unwrap_or("").is_empty())
                && !part.item_ids.is_empty()
            {
                let first_id = *part.item_ids.keys().next().unwrap();
                let mut found = false;
                if let Some(l) = linker {
                    if let Some(sr) = l.string_eqp.get(&first_id) {
                        item_name = sr.name.clone();
                        if type_name.is_none() {
                            type_name =
                                Some(set_item_gear_type_label(get_gear_type(first_id)).to_string());
                        }
                        append_gender_suffix(&mut item_name, first_id);
                        found = true;
                    } else if let Some(sr) = l.string_item.get(&first_id) {
                        item_name = sr.name.clone();
                        type_name = Some(if first_id / 10000 == 500 {
                            "(펫)".to_string()
                        } else {
                            String::new()
                        });
                        found = true;
                    }
                }
                if !found && item_name.is_empty() {
                    item_name = "(null)".to_string();
                }
            }

            let type_str = type_name.unwrap_or_else(|| "장비".to_string());
            let key = format!("{item_name}{type_str}");
            if seen.insert(key) {
                let mut by_gender_names = Vec::new();
                if part.by_gender {
                    for &item_id in part.item_ids.keys() {
                        let mut gname = "(null)".to_string();
                        if let Some(l) = linker {
                            if let Some(sr) = l.string_eqp.get(&item_id) {
                                gname = sr.name.clone();
                                append_gender_suffix(&mut gname, item_id);
                            } else if let Some(sr) = l.string_item.get(&item_id) {
                                gname = sr.name.clone();
                            }
                        }
                        by_gender_names.push(format!("- {gname}"));
                    }
                }
                parts.push(SetItemPartLine {
                    type_name: type_str,
                    item_name,
                    enabled: part.enabled(),
                    by_gender_names,
                });
            }
        }
    } else {
        for _ in 0..set.complete_count.max(0) {
            parts.push(SetItemPartLine {
                type_name: "미착용".to_string(),
                item_name: "(없음)".to_string(),
                enabled: false,
                by_gender_names: Vec::new(),
            });
        }
    }

    let mut effects = Vec::new();
    for (&count, eff) in &set.effects {
        let eff_title = if set.set_item_id < 0 {
            format!(
                "[ 월드 내 중복 착용 효과 ({count} / {}) ]",
                set.complete_count
            )
        } else {
            format!("{count}세트 효과")
        };

        let mut lines = Vec::new();
        for (prop, prop_val) in effect_props(eff, combine_properties) {
            let prop_val = match prop_val {
                EffectProp::Int(v) => {
                    if let Some(line) = prop.name().and_then(|name| gear_prop_line(name, v)) {
                        // 원본은 일반 속성 줄에서만 `:` 를 지운다.
                        lines.push(line.replace(':', ""));
                    }
                    continue;
                }
                EffectProp::AllStatHp { all_stat, hp } => {
                    // 릴리스 `m26111600`: `List<int>` 두 값을 한 줄로.
                    let second = if prop == INC_ALL_STAT_MHP {
                        "최대 HP"
                    } else {
                        debug_assert_eq!(prop, INC_ALL_STAT_MHP_MMP);
                        "최대 HP / 최대 MP"
                    };
                    lines.push(format!("올스탯  +{all_stat}, {second}  +{hp}"));
                    continue;
                }
                EffectProp::Other(value) => value,
            };
            match prop_val {
                // 합산 결과가 아닌 int 는 위에서 그렸다.
                SetProp::Int(_) => {}
                SetProp::Option(ops) => {
                    for op in ops {
                        if let Some(s) = &op.summary {
                            lines.push(s.clone());
                        }
                    }
                }
                SetProp::OptionToMob(ops) => {
                    lines.extend(ops.iter().map(option_to_mob_line));
                }
                SetProp::ActiveSkill(skills) => {
                    for sk in skills {
                        let name = linker
                            .and_then(|l| l.string_skill.get(&sk.skill_id))
                            .map_or_else(
                                || sk.skill_id.to_string(),
                                |s| s.name.replace("\r\n", ""),
                            );
                        lines.push(format!("[{name}] 스킬 사용 가능"));
                    }
                }
                SetProp::BonusByTime(bonuses) => {
                    for b in bonuses {
                        // 원본이 중국어 그대로 그린다.
                        lines.push(format!("{}小时后", b.term_start));
                        lines.extend(b.props.iter().filter_map(|(k, v)| gear_prop_line(k, *v)));
                    }
                }
            }
        }

        effects.push(SetItemEffectSection {
            count,
            title: eff_title,
            enabled: eff.enabled,
            lines,
        });
    }

    SetItemTooltip {
        set_item_id: set.set_item_id,
        title,
        count_label,
        parts,
        effects,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::set_item::{SetItemEffect, SetItemIDPart};

    #[test]
    fn builds_set_item_tooltip_title_parts_and_effects() {
        let mut set = SetItem {
            set_item_id: 100,
            complete_count: 3,
            current_count: 1,
            parts: false,
            set_item_name: Some("아케인셰이드 세트".to_string()),
            ..Default::default()
        };
        let mut p1 = SetItemIDPart::from_ids(&[1000000]);
        p1.represent_name = Some("아케인셰이드 해적모자".to_string());
        p1.type_name = Some("모자".to_string());
        set.item_ids.add(1, p1);

        let mut eff2 = SetItemEffect {
            enabled: false,
            ..Default::default()
        };
        eff2.props.insert("incPAD".to_string(), SetProp::Int(30));
        set.effects.insert(2, eff2);

        let tt = build_set_item_tooltip(&set, None, true);
        assert_eq!(tt.title, "아케인셰이드 세트");
        assert_eq!(tt.count_label, "1 #$g/ 2");
        assert_eq!(tt.parts.len(), 1);
        assert_eq!(tt.parts[0].item_name, "아케인셰이드 해적모자");
        assert_eq!(tt.effects.len(), 1);
        assert_eq!(tt.effects[0].title, "2세트 효과");
        assert!(!tt.effects[0].lines.is_empty());
    }
}
