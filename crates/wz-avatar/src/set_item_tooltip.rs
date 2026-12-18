//! `SetItemTooltipRender22` 순수 텍스트 모델.
//!
//! 원본 `WzComparerR2/CharaSimControl/SetItemTooltipRender22.cs` 의 GDI 비의존
//! 텍스트/상태 구성 부분을 이식한다.

use std::collections::HashSet;

use wz_db::linker::StringLinker;
use wz_db::{gear_type_string, get_gear_type, get_gender};

use crate::gear_tooltip::gear_prop_line;
use crate::set_item::{SetItem, SetProp};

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
    _combine_properties: bool,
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
        for (prop_name, prop_val) in &eff.props {
            match prop_val {
                SetProp::Int(v) => {
                    if let Some(line) = gear_prop_line(prop_name, *v) {
                        lines.push(line);
                    }
                }
                SetProp::Option(ops) => {
                    for op in ops {
                        if let Some(s) = &op.summary {
                            lines.push(s.clone());
                        }
                    }
                }
                SetProp::OptionToMob(ops) => {
                    for op in ops {
                        let mob_label = op.mob_name.as_deref().unwrap_or("몬스터");
                        for (k, v) in &op.props {
                            if let Some(line) = gear_prop_line(k, *v) {
                                lines.push(format!("{mob_label} 대상 {line}"));
                            }
                        }
                    }
                }
                SetProp::ActiveSkill(skills) => {
                    for sk in skills {
                        let skill_name = linker
                            .and_then(|l| l.string_skill.get(&sk.skill_id))
                            .map(|s| s.name.as_str())
                            .unwrap_or("(null)");
                        lines.push(format!("<{skill_name}> Lv.{}", sk.level));
                    }
                }
                SetProp::BonusByTime(bonuses) => {
                    for b in bonuses {
                        for (k, v) in &b.props {
                            if let Some(line) = gear_prop_line(k, *v) {
                                lines.push(line);
                            }
                        }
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
