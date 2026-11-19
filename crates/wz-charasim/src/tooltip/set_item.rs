//! SetItem (Set effect) tooltip builder and parser.

use super::data::{
    TooltipCategory, TooltipData, TooltipIcon, TooltipLine, TooltipSection, TooltipTitle,
};
use super::style::TooltipColors;
use std::collections::HashMap;
use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;

/// Single step of a set effect bonus (e.g. 2-set, 3-set effect).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetEffectStep {
    pub count: u8,
    pub options: Vec<(String, i32)>,
}

/// A parsed set item definition.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetItemDefinition {
    pub id: u32,
    pub name: String,
    pub part_ids: Vec<u32>,
    pub effects: Vec<SetEffectStep>,
}

impl SetItemDefinition {
    /// Parse a set item definition from `SetItemInfo.img` node.
    pub fn from_wz_node(tree: &Tree, node_id: NodeId) -> Option<Self> {
        let node_name = &tree.get(node_id).text;
        let id = node_name.parse::<u32>().ok()?;

        let mut name = format!("Set {id}");
        let mut part_ids = Vec::new();
        let mut effects = Vec::new();

        for &child_id in &tree.get(node_id).children {
            let child = tree.get(child_id);
            match child.text.as_str() {
                "setItemName" => {
                    if let Some(Value::Text(s)) = &child.value {
                        name = s.clone();
                    }
                }
                "itemID" | "item" => {
                    for &part_id_node in &child.children {
                        let p = tree.get(part_id_node);
                        if let Some(val) = p.value.as_ref().and_then(|v| v.as_i64()) {
                            part_ids.push(val as u32);
                        }
                    }
                }
                "effect" => {
                    for &step_node_id in &child.children {
                        let step_node = tree.get(step_node_id);
                        if let Ok(count) = step_node.text.parse::<u8>() {
                            let mut options = Vec::new();
                            for &stat_id in &step_node.children {
                                let stat_node = tree.get(stat_id);
                                if let Some(val) = stat_node.value.as_ref().and_then(|v| v.as_i64())
                                {
                                    options.push((stat_node.text.clone(), val as i32));
                                }
                            }
                            effects.push(SetEffectStep { count, options });
                        }
                    }
                }
                _ => {}
            }
        }

        effects.sort_by_key(|e| e.count);

        Some(Self {
            id,
            name,
            part_ids,
            effects,
        })
    }
}

/// Builder for constructing structured `TooltipData` for Set Item effects.
#[derive(Debug)]
pub struct SetItemTooltipBuilder {
    set_item: SetItemDefinition,
    equipped_part_ids: Vec<u32>,
    part_names: HashMap<u32, String>,
}

impl SetItemTooltipBuilder {
    /// Create a builder wrapping a set item definition.
    pub fn new(set_item: SetItemDefinition) -> Self {
        Self {
            set_item,
            equipped_part_ids: Vec::new(),
            part_names: HashMap::new(),
        }
    }

    /// Provide currently equipped item IDs belonging to this character.
    pub fn with_equipped_parts(mut self, ids: Vec<u32>) -> Self {
        self.equipped_part_ids = ids;
        self
    }

    /// Provide friendly names for the set piece item IDs.
    pub fn with_part_names(mut self, names: HashMap<u32, String>) -> Self {
        self.part_names = names;
        self
    }

    /// Build the complete `TooltipData`.
    pub fn build(self) -> TooltipData {
        let active_count = self
            .set_item
            .part_ids
            .iter()
            .filter(|id| self.equipped_part_ids.contains(id))
            .count() as u8;

        let title = TooltipTitle {
            name: self.set_item.name.clone(),
            sub_name: None,
            upgrade_count: 0,
            color: TooltipColors::SET_GREEN,
        };

        let mut data = TooltipData::new(self.set_item.id, TooltipCategory::SetItem, title);
        data.icon = TooltipIcon::default();

        // 1. Set parts section
        let mut parts_sec = TooltipSection::new();
        parts_sec.add_line(TooltipLine::colored(
            format!(
                "세트 효과 ({}/{})",
                active_count,
                self.set_item.part_ids.len()
            ),
            TooltipColors::SET_GREEN,
        ));

        for &part_id in &self.set_item.part_ids {
            let is_active = self.equipped_part_ids.contains(&part_id);
            let part_name = self
                .part_names
                .get(&part_id)
                .cloned()
                .unwrap_or_else(|| format!("Item {part_id}"));

            let color = if is_active {
                TooltipColors::WHITE
            } else {
                TooltipColors::DARK_GRAY
            };
            parts_sec.add_line(TooltipLine::colored(format!(" - {part_name}"), color));
        }

        data.sections.push(parts_sec);

        // 2. Set effects section
        for effect in &self.set_item.effects {
            let is_unlocked = active_count >= effect.count;
            let header_color = if is_unlocked {
                TooltipColors::BONUS_CYAN
            } else {
                TooltipColors::DARK_GRAY
            };
            let body_color = if is_unlocked {
                TooltipColors::WHITE
            } else {
                TooltipColors::DARK_GRAY
            };

            let mut eff_sec = TooltipSection::with_separator();
            eff_sec.add_line(TooltipLine::colored(
                format!("{}세트 효과", effect.count),
                header_color,
            ));

            for (stat_key, val) in &effect.options {
                let stat_name = match stat_key.as_str() {
                    "incSTR" => "STR",
                    "incDEX" => "DEX",
                    "incINT" => "INT",
                    "incLUK" => "LUK",
                    "incAllStat" => "올스탯",
                    "incPAD" => "공격력",
                    "incMAD" => "마력",
                    "incPDD" => "방어력",
                    "incSpeed" => "이동속도",
                    "incJump" => "점프력",
                    "incMHP" => "최대 HP",
                    "incMMP" => "최대 MP",
                    "bdR" => "보스 몬스터 공격 시 데미지",
                    "imdR" => "몬스터 방어율 무시",
                    _ => stat_key.as_str(),
                };

                let sign = if *val >= 0 { "+" } else { "" };
                let suffix = if stat_key.ends_with('R') { "%" } else { "" };
                eff_sec.add_line(TooltipLine::colored(
                    format!("{stat_name} : {sign}{val}{suffix}"),
                    body_color,
                ));
            }

            data.sections.push(eff_sec);
        }

        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_set_item_tooltip() {
        let step = SetEffectStep {
            count: 2,
            options: vec![("incAllStat".to_string(), 15), ("incPAD".to_string(), 10)],
        };

        let set_def = SetItemDefinition {
            id: 1,
            name: "앱솔랩스 세트".to_string(),
            part_ids: vec![1000000, 1040000, 1070000],
            effects: vec![step],
        };

        let tooltip = SetItemTooltipBuilder::new(set_def)
            .with_equipped_parts(vec![1000000, 1040000])
            .build();

        assert_eq!(tooltip.title.name, "앱솔랩스 세트");
        assert_eq!(tooltip.sections.len(), 2);
    }
}
