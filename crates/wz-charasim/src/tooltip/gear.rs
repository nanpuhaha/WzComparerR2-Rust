//! Gear (Equipment) tooltip builder.

use super::data::{
    JobRequirements, PotentialGrade, PotentialInfo, SoulWeaponInfo, StarforceInfo, StatEntry,
    TooltipCategory, TooltipData, TooltipIcon, TooltipLine, TooltipRequirements, TooltipSection,
    TooltipTextSegment, TooltipTitle,
};
use super::style::TooltipColors;
use wz_model::equip::{Equip, EquipCategory};

/// Maximum star force calculation based on item level and superior flag.
pub fn calculate_max_stars(req_level: u16, category: EquipCategory, is_superior: bool) -> u8 {
    // Categories that cannot receive star force
    match category {
        EquipCategory::Medal
        | EquipCategory::Badge
        | EquipCategory::Pocket
        | EquipCategory::Android
        | EquipCategory::Emblem
        | EquipCategory::SubWeapon => return 0,
        _ => {}
    }

    if is_superior {
        if req_level <= 95 {
            3
        } else if req_level <= 107 {
            5
        } else if req_level <= 117 {
            8
        } else if req_level <= 127 {
            10
        } else if req_level <= 137 {
            12
        } else {
            15
        }
    } else if req_level < 95 {
        5
    } else if req_level <= 107 {
        8
    } else if req_level <= 117 {
        10
    } else if req_level <= 127 {
        15
    } else if req_level <= 137 {
        20
    } else {
        25
    }
}

/// Convert attack speed value into standard MapleStory display text.
pub fn format_attack_speed(speed: i32) -> String {
    match speed {
        2 | 3 => format!("매우 빠름 ({speed})"),
        4 | 5 => format!("빠름 ({speed})"),
        6 => format!("보통 ({speed})"),
        7 | 8 => format!("느림 ({speed})"),
        9 => format!("매우 느림 ({speed})"),
        _ => speed.to_string(),
    }
}

/// Category Korean localized display name.
pub fn format_equip_category(category: EquipCategory) -> &'static str {
    match category {
        EquipCategory::Cap => "모자",
        EquipCategory::Face => "얼굴장식",
        EquipCategory::Eye => "눈장식",
        EquipCategory::Earring => "귀고리",
        EquipCategory::Top => "상의",
        EquipCategory::Overall => "한벌옷",
        EquipCategory::Bottom => "하의",
        EquipCategory::Shoes => "신발",
        EquipCategory::Glove => "장갑",
        EquipCategory::Shield => "방패",
        EquipCategory::Cape => "망토",
        EquipCategory::Ring => "반지",
        EquipCategory::Pendant => "펜던트",
        EquipCategory::Belt => "벨트",
        EquipCategory::Medal => "훈장",
        EquipCategory::Shoulder => "어깨장식",
        EquipCategory::Pocket => "포켓 아이템",
        EquipCategory::Badge => "뱃지",
        EquipCategory::Emblem => "엠블렘",
        EquipCategory::Weapon => "무기",
        EquipCategory::SubWeapon => "보조무기",
        EquipCategory::Android => "안드로이드",
        EquipCategory::Heart => "기계심장",
        EquipCategory::Other => "장비",
    }
}

/// Builder for constructing structured `TooltipData` from equipment domain entities.
#[derive(Debug)]
pub struct GearTooltipBuilder {
    equip: Equip,
    stars: u8,
    bonus_stats: Option<Vec<(String, i32)>>,
    upgrade_stats: Option<Vec<(String, i32)>>,
    starforce_stats: Option<Vec<(String, i32)>>,
    upgrade_count: u8,
    potential: Option<PotentialInfo>,
    additional_potential: Option<PotentialInfo>,
    soul: Option<SoulWeaponInfo>,
}

impl GearTooltipBuilder {
    /// Create a builder wrapping an equipment model.
    pub fn new(equip: Equip) -> Self {
        Self {
            equip,
            stars: 0,
            bonus_stats: None,
            upgrade_stats: None,
            starforce_stats: None,
            upgrade_count: 0,
            potential: None,
            additional_potential: None,
            soul: None,
        }
    }

    /// Set current star force count.
    pub fn with_stars(mut self, stars: u8) -> Self {
        self.stars = stars;
        self
    }

    /// Set scroll upgrade count.
    pub fn with_upgrade_count(mut self, count: u8) -> Self {
        self.upgrade_count = count;
        self
    }

    /// Set flame bonus stats.
    pub fn with_bonus_stats(mut self, stats: Vec<(String, i32)>) -> Self {
        self.bonus_stats = Some(stats);
        self
    }

    /// Set scroll upgrade stats.
    pub fn with_upgrade_stats(mut self, stats: Vec<(String, i32)>) -> Self {
        self.upgrade_stats = Some(stats);
        self
    }

    /// Set starforce bonus stats.
    pub fn with_starforce_stats(mut self, stats: Vec<(String, i32)>) -> Self {
        self.starforce_stats = Some(stats);
        self
    }

    /// Set potential info.
    pub fn with_potential(mut self, grade: PotentialGrade, lines: Vec<String>) -> Self {
        self.potential = Some(PotentialInfo { grade, lines });
        self
    }

    /// Set additional potential info.
    pub fn with_additional_potential(mut self, grade: PotentialGrade, lines: Vec<String>) -> Self {
        self.additional_potential = Some(PotentialInfo { grade, lines });
        self
    }

    /// Set soul weapon info.
    pub fn with_soul(mut self, soul: SoulWeaponInfo) -> Self {
        self.soul = Some(soul);
        self
    }

    /// Build the complete `TooltipData`.
    pub fn build(self) -> TooltipData {
        let name = self
            .equip
            .name
            .clone()
            .unwrap_or_else(|| format!("Item {}", self.equip.id));

        let title_color = if self.equip.is_cash {
            TooltipColors::SPECIAL_PURPLE
        } else if self.upgrade_count > 0 {
            TooltipColors::ORANGE
        } else {
            TooltipColors::WHITE
        };

        let title = TooltipTitle {
            name,
            sub_name: None,
            upgrade_count: self.upgrade_count,
            color: title_color,
        };

        let mut data = TooltipData::new(self.equip.id, TooltipCategory::Gear, title);
        data.desc = self.equip.desc.clone();
        data.is_trade_block = self.equip.is_trade_block;
        data.gear_type_name = Some(format_equip_category(self.equip.category).to_string());

        if let Some(speed) = self.equip.stats.attack_speed {
            data.attack_speed_text = Some(format_attack_speed(speed));
        }

        // Icon
        data.icon = TooltipIcon {
            node_id: self.equip.icon,
            rgba_data: None,
            width: 32,
            height: 32,
            is_cash: self.equip.is_cash,
            soul_icon: None,
        };

        // Requirements
        data.requirements = Some(TooltipRequirements {
            req_level: self.equip.stats.req_level,
            level_reduction: 0,
            req_str: self.equip.stats.req_str,
            req_dex: self.equip.stats.req_dex,
            req_int: self.equip.stats.req_int,
            req_luk: self.equip.stats.req_luk,
            req_pop: self.equip.stats.req_pop,
            jobs: JobRequirements::from_bitmask(self.equip.stats.req_job),
        });

        // Starforce
        let max_stars = calculate_max_stars(
            self.equip.stats.req_level,
            self.equip.category,
            self.equip.is_superior,
        );
        if max_stars > 0 {
            data.starforce = Some(StarforceInfo {
                stars: self.stars.min(max_stars),
                max_stars,
                is_superior: self.equip.is_superior,
            });
        }

        // Numerical stats breakdown
        let mut stats = Vec::new();
        let s = &self.equip.stats;

        let mut add_stat = |name: &str, base: i32| {
            if base != 0 {
                let bonus = self
                    .bonus_stats
                    .as_ref()
                    .and_then(|bs| bs.iter().find(|(k, _)| k == name).map(|(_, v)| *v))
                    .unwrap_or(0);
                let upgrade = self
                    .upgrade_stats
                    .as_ref()
                    .and_then(|us| us.iter().find(|(k, _)| k == name).map(|(_, v)| *v))
                    .unwrap_or(0);
                let starforce = self
                    .starforce_stats
                    .as_ref()
                    .and_then(|ss| ss.iter().find(|(k, _)| k == name).map(|(_, v)| *v))
                    .unwrap_or(0);
                stats.push(StatEntry::new(name, base, bonus, upgrade, starforce, false));
            }
        };

        add_stat("STR", s.inc_str);
        add_stat("DEX", s.inc_dex);
        add_stat("INT", s.inc_int);
        add_stat("LUK", s.inc_luk);
        add_stat("최대 HP", s.inc_mhp);
        add_stat("최대 MP", s.inc_mmp);
        add_stat("공격력", s.inc_pad);
        add_stat("마력", s.inc_mad);
        add_stat("방어력", s.inc_pdd);
        add_stat("이동속도", s.inc_speed);
        add_stat("점프력", s.inc_jump);

        data.stats = stats;
        data.potential = self.potential;
        data.additional_potential = self.additional_potential;
        data.soul_weapon = self.soul;

        // Populate standard visual sections
        let mut main_sec = TooltipSection::new();
        if let Some(ref cat_name) = data.gear_type_name {
            main_sec.add_line(TooltipLine::plain(format!("장비분류 : {cat_name}")));
        }
        if let Some(ref speed_text) = data.attack_speed_text {
            main_sec.add_line(TooltipLine::plain(format!("공격속도 : {speed_text}")));
        }

        for st in &data.stats {
            let mut line = TooltipLine::new();
            line.push_segment(TooltipTextSegment::plain(format!(
                "{} : +{}",
                st.stat_name, st.total
            )));
            if st.has_enhancements() {
                line.push_segment(TooltipTextSegment::plain(" ("));
                line.push_segment(TooltipTextSegment::plain(st.base.to_string()));
                if st.bonus > 0 {
                    line.push_segment(TooltipTextSegment::colored(
                        format!(" +{}", st.bonus),
                        TooltipColors::BONUS_GREEN,
                    ));
                }
                if st.upgrade > 0 {
                    line.push_segment(TooltipTextSegment::colored(
                        format!(" +{}", st.upgrade),
                        TooltipColors::SCROLL_CYAN,
                    ));
                }
                if st.starforce > 0 {
                    line.push_segment(TooltipTextSegment::colored(
                        format!(" +{}", st.starforce),
                        TooltipColors::STARFORCE_YELLOW,
                    ));
                }
                line.push_segment(TooltipTextSegment::plain(")"));
            }
            main_sec.add_line(line);
        }

        data.sections.push(main_sec);
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_model::equip::EquipStats;

    #[test]
    fn test_calculate_max_stars() {
        assert_eq!(calculate_max_stars(150, EquipCategory::Top, false), 25);
        assert_eq!(calculate_max_stars(150, EquipCategory::Top, true), 15);
        assert_eq!(calculate_max_stars(100, EquipCategory::Cap, false), 8);
        assert_eq!(calculate_max_stars(150, EquipCategory::Badge, false), 0);
    }

    #[test]
    fn test_build_gear_tooltip() {
        let stats = EquipStats {
            inc_str: 10,
            inc_pad: 5,
            req_level: 150,
            req_job: 1,
            ..Default::default()
        }; // Warrior

        let equip = Equip {
            id: 1040000,
            category: EquipCategory::Top,
            name: Some("테스트 갑옷".to_string()),
            desc: Some("강력한 전사용 갑옷이다.".to_string()),
            stats,
            is_cash: false,
            is_boss_reward: false,
            is_superior: false,
            is_trade_block: true,
            icon: None,
            icon_raw: None,
        };

        let tooltip = GearTooltipBuilder::new(equip)
            .with_stars(10)
            .with_upgrade_count(2)
            .with_bonus_stats(vec![("STR".to_string(), 4)])
            .build();

        assert_eq!(tooltip.title.name, "테스트 갑옷");
        assert_eq!(tooltip.title.upgrade_count, 2);
        assert_eq!(tooltip.starforce.unwrap().stars, 10);
        assert_eq!(tooltip.starforce.unwrap().max_stars, 25);
        assert!(tooltip.is_trade_block);
        assert_eq!(tooltip.stats.len(), 2);
        assert_eq!(tooltip.stats[0].stat_name, "STR");
        assert_eq!(tooltip.stats[0].base, 10);
        assert_eq!(tooltip.stats[0].bonus, 4);
        assert_eq!(tooltip.stats[0].total, 14);
    }
}
