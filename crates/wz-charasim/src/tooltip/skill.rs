//! Skill tooltip builder with dynamic formula evaluation.

use super::data::{
    TooltipCategory, TooltipData, TooltipIcon, TooltipLine, TooltipSection, TooltipTitle,
};
use super::style::TooltipColors;
use wz_model::skill::{Skill, SkillLevelInfo};

/// Replaces `#param` tokens in skill description strings with their numerical level values.
pub fn format_skill_formula(template: &str, level_info: &SkillLevelInfo) -> String {
    let mut result = template.to_string();

    // Standard attributes
    result = result.replace("#mpCon", &level_info.mp_cost.to_string());
    result = result.replace("#mpCost", &level_info.mp_cost.to_string());
    result = result.replace("#hpCon", &level_info.hp_cost.to_string());
    result = result.replace("#hpCost", &level_info.hp_cost.to_string());
    result = result.replace("#damage", &level_info.damage.to_string());
    result = result.replace("#attackCount", &level_info.attack_count.to_string());
    result = result.replace("#mobCount", &level_info.mob_count.to_string());
    result = result.replace("#time", &level_info.time.to_string());
    result = result.replace("#range", &level_info.range.to_string());

    // Arbitrary properties (x, y, v, pad, subTime, etc.)
    for (prop_name, val) in &level_info.properties {
        let token = format!("#{prop_name}");
        if result.contains(&token) {
            result = result.replace(&token, &val.to_dump_string());
        }
    }

    result
}

/// Builder for constructing structured `TooltipData` from Skill entities.
#[derive(Debug)]
pub struct SkillTooltipBuilder {
    skill: Skill,
    current_level: Option<u32>,
}

impl SkillTooltipBuilder {
    /// Create a builder wrapping a Skill model.
    pub fn new(skill: Skill) -> Self {
        Self {
            skill,
            current_level: None,
        }
    }

    /// Specify the currently viewed skill level.
    pub fn with_level(mut self, level: u32) -> Self {
        self.current_level = Some(level);
        self
    }

    /// Build the complete `TooltipData`.
    pub fn build(self) -> TooltipData {
        let name = self
            .skill
            .name
            .clone()
            .unwrap_or_else(|| format!("Skill {}", self.skill.id));

        let title = TooltipTitle {
            name,
            sub_name: None,
            upgrade_count: 0,
            color: TooltipColors::ORANGE,
        };

        let mut data = TooltipData::new(self.skill.id, TooltipCategory::Skill, title);
        data.desc = self.skill.desc.clone();

        data.icon = TooltipIcon {
            node_id: self.skill.icon,
            rgba_data: None,
            width: 32,
            height: 32,
            is_cash: false,
            soul_icon: None,
        };

        let mut section = TooltipSection::new();
        section.add_line(TooltipLine::plain(format!(
            "[마스터 레벨 : {}]",
            self.skill.max_level
        )));

        if let Some(ref desc) = self.skill.desc {
            section.add_line(TooltipLine::colored(desc.clone(), TooltipColors::GRAY));
        }

        // Current level or level 1 preview
        let view_level = self.current_level.unwrap_or(1);
        let level_data = self
            .skill
            .levels
            .iter()
            .find(|l| l.level == view_level)
            .or_else(|| self.skill.levels.first());

        if let Some(lvl_info) = level_data {
            let mut lvl_sec = TooltipSection::with_separator();
            lvl_sec.add_line(TooltipLine::colored(
                format!("[현재레벨 {}]", lvl_info.level),
                TooltipColors::BONUS_CYAN,
            ));

            if let Some(ref h_desc) = self.skill.h_desc {
                let formatted_h = format_skill_formula(h_desc, lvl_info);
                for line in formatted_h.lines() {
                    lvl_sec.add_line(TooltipLine::plain(line));
                }
            } else {
                // Fallback stats line
                let mut stats_summary = Vec::new();
                if lvl_info.mp_cost > 0 {
                    stats_summary.push(format!("MP {} 소비", lvl_info.mp_cost));
                }
                if lvl_info.damage > 0 {
                    stats_summary.push(format!("데미지 {}%", lvl_info.damage));
                }
                if lvl_info.attack_count > 1 {
                    stats_summary.push(format!("공격 횟수 {}번", lvl_info.attack_count));
                }
                if lvl_info.mob_count > 1 {
                    stats_summary.push(format!("최대 {}명 공격", lvl_info.mob_count));
                }
                if lvl_info.time > 0 {
                    stats_summary.push(format!("지속시간 {}초", lvl_info.time));
                }
                if !stats_summary.is_empty() {
                    lvl_sec.add_line(TooltipLine::plain(stats_summary.join(", ")));
                }
            }

            data.sections.push(section);
            data.sections.push(lvl_sec);
        } else {
            data.sections.push(section);
        }

        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_skill_formula() {
        let template = "MP #mpCon 소비, #mobCount명의 적에게 #damage% 데미지로 #attackCount번 공격";
        let lvl = SkillLevelInfo {
            level: 30,
            mp_cost: 30,
            hp_cost: 0,
            damage: 280,
            attack_count: 4,
            mob_count: 6,
            time: 0,
            range: 0,
            properties: Default::default(),
        };

        let result = format_skill_formula(template, &lvl);
        assert_eq!(result, "MP 30 소비, 6명의 적에게 280% 데미지로 4번 공격");
    }

    #[test]
    fn test_build_skill_tooltip() {
        let lvl = SkillLevelInfo {
            level: 1,
            mp_cost: 10,
            hp_cost: 0,
            damage: 120,
            attack_count: 1,
            mob_count: 1,
            time: 0,
            range: 0,
            properties: Default::default(),
        };

        let skill = Skill {
            id: 1121008,
            name: Some("블래스트".to_string()),
            desc: Some("단일 대상에게 강력한 일격을 가한다.".to_string()),
            h_desc: Some("MP #mpCon 소비, #damage% 데미지".to_string()),
            max_level: 30,
            master_level: 10,
            action: None,
            icon: None,
            icon_mouse_over: None,
            icon_disabled: None,
            levels: vec![lvl],
        };

        let tooltip = SkillTooltipBuilder::new(skill).with_level(1).build();
        assert_eq!(tooltip.title.name, "블래스트");
        assert_eq!(tooltip.sections.len(), 2);
    }
}
