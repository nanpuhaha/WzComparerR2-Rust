//! Consumable, install, etc, and cash item tooltip builder.

use super::data::{
    TooltipCategory, TooltipData, TooltipIcon, TooltipLine, TooltipSection, TooltipTitle,
};
use super::style::TooltipColors;
use wz_model::item::{Item, ItemCategory};

/// Category Korean localized display name.
pub fn format_item_category(category: ItemCategory) -> &'static str {
    match category {
        ItemCategory::Consume => "소비",
        ItemCategory::Install => "설치",
        ItemCategory::Etc => "기타",
        ItemCategory::Cash => "캐시",
        ItemCategory::Equip => "장비",
        ItemCategory::Unknown => "아이템",
    }
}

/// Builder for constructing structured `TooltipData` from non-equipment item models.
#[derive(Debug)]
pub struct ItemTooltipBuilder {
    item: Item,
}

impl ItemTooltipBuilder {
    /// Create a builder wrapping an Item model.
    pub fn new(item: Item) -> Self {
        Self { item }
    }

    /// Build the complete `TooltipData`.
    pub fn build(self) -> TooltipData {
        let name = self
            .item
            .name
            .clone()
            .unwrap_or_else(|| format!("Item {}", self.item.id));

        let title_color = match self.item.category {
            ItemCategory::Cash => TooltipColors::SPECIAL_PURPLE,
            _ => TooltipColors::WHITE,
        };

        let title = TooltipTitle {
            name,
            sub_name: None,
            upgrade_count: 0,
            color: title_color,
        };

        let mut data = TooltipData::new(self.item.id, TooltipCategory::Item, title);
        data.desc = self.item.desc.clone();
        data.is_trade_block = self.item.is_trade_block;
        data.is_not_sale = self.item.is_not_sale;

        data.icon = TooltipIcon {
            node_id: self.item.icon,
            rgba_data: None,
            width: 32,
            height: 32,
            is_cash: self.item.category == ItemCategory::Cash,
            soul_icon: None,
        };

        let mut section = TooltipSection::new();
        section.add_line(TooltipLine::plain(format!(
            "분류 : {}",
            format_item_category(self.item.category)
        )));

        if self.item.req_level > 0 {
            section.add_line(TooltipLine::plain(format!(
                "요구 레벨 : {}",
                self.item.req_level
            )));
        }

        if let Some(ref desc) = self.item.desc {
            section.add_line(TooltipLine::colored(desc.clone(), TooltipColors::GRAY));
        }

        // Add consume spec details if available
        if self.item.category == ItemCategory::Consume && !self.item.spec.is_empty() {
            let mut spec_lines = Vec::new();
            for (k, v) in &self.item.spec {
                match k.as_str() {
                    "hp" => spec_lines.push(format!("HP {} 회복", v.to_dump_string())),
                    "mp" => spec_lines.push(format!("MP {} 회복", v.to_dump_string())),
                    "time" => spec_lines.push(format!("지속시간 {}초", v.to_dump_string())),
                    _ => {}
                }
            }
            if !spec_lines.is_empty() {
                let mut spec_sec = TooltipSection::with_separator();
                for line in spec_lines {
                    spec_sec.add_line(TooltipLine::colored(line, TooltipColors::BONUS_CYAN));
                }
                data.sections.push(spec_sec);
            }
        }

        if self.item.price > 0 {
            section.add_line(TooltipLine::plain(format!(
                "상점 판매가 : {} 메소",
                self.item.price
            )));
        }

        data.sections.insert(0, section);
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use wz_core::node::Value;

    #[test]
    fn test_build_consume_item_tooltip() {
        let mut spec = HashMap::new();
        spec.insert("hp".to_string(), Value::Int(300));
        spec.insert("time".to_string(), Value::Int(60));

        let item = Item {
            id: 2000000,
            category: ItemCategory::Consume,
            name: Some("빨간 포션".to_string()),
            desc: Some("HP를 회복시켜주는 물약이다.".to_string()),
            slot_max: 100,
            price: 50,
            unit_price: 0.0,
            req_level: 0,
            is_trade_block: false,
            is_not_sale: false,
            is_quest: false,
            icon: None,
            icon_raw: None,
            spec,
        };

        let tooltip = ItemTooltipBuilder::new(item).build();
        assert_eq!(tooltip.title.name, "빨간 포션");
        assert_eq!(tooltip.category, TooltipCategory::Item);
        assert_eq!(tooltip.sections.len(), 2);
    }
}
