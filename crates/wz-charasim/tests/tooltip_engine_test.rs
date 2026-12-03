//! Integration tests for presentation-independent TooltipData engine.

use wz_charasim::tooltip::{
    GearTooltipBuilder, ItemTooltipBuilder, PotentialGrade, SetEffectStep, SetItemDefinition,
    SetItemTooltipBuilder, SkillTooltipBuilder, TooltipFormatter,
};
use wz_model::equip::{Equip, EquipCategory, EquipStats};
use wz_model::item::{Item, ItemCategory};
use wz_model::skill::{Skill, SkillLevelInfo};

#[test]
fn test_gear_tooltip_end_to_end() {
    let stats = EquipStats {
        inc_str: 40,
        inc_dex: 40,
        inc_pad: 205,
        req_level: 160,
        req_job: 1, // Warrior
        attack_speed: Some(6),
        ..Default::default()
    };

    let equip = Equip {
        id: 1302000,
        category: EquipCategory::Weapon,
        name: Some("앱솔랩스 세이버".to_string()),
        desc: Some("화려한 빛을 발하는 한손검이다.".to_string()),
        stats,
        is_cash: false,
        is_boss_reward: true,
        is_superior: false,
        is_trade_block: true,
        icon: None,
        icon_raw: None,
    };

    let tooltip = GearTooltipBuilder::new(equip)
        .with_stars(17)
        .with_upgrade_count(8)
        .with_bonus_stats(vec![("STR".to_string(), 32), ("공격력".to_string(), 45)])
        .with_potential(
            PotentialGrade::Legendary,
            vec![
                "보스 몬스터 공격 시 데미지 : +40%".to_string(),
                "공격력 : +12%".to_string(),
                "공격력 : +9%".to_string(),
            ],
        )
        .with_additional_potential(
            PotentialGrade::Unique,
            vec!["공격력 : +9%".to_string(), "STR : +6%".to_string()],
        )
        .build();

    // Verify Starforce and title
    assert_eq!(tooltip.title.name, "앱솔랩스 세이버");
    assert_eq!(tooltip.title.upgrade_count, 8);
    assert_eq!(tooltip.starforce.unwrap().stars, 17);
    assert_eq!(tooltip.starforce.unwrap().max_stars, 25);

    // Verify Stats Breakdown
    let pad_stat = tooltip
        .stats
        .iter()
        .find(|s| s.stat_name == "공격력")
        .unwrap();
    assert_eq!(pad_stat.base, 205);
    assert_eq!(pad_stat.bonus, 45);
    assert_eq!(pad_stat.total, 250);

    // Verify Potential
    assert_eq!(
        tooltip.potential.as_ref().unwrap().grade,
        PotentialGrade::Legendary
    );
    assert_eq!(tooltip.potential.as_ref().unwrap().lines.len(), 3);

    // Verify formatters
    let plain_text = TooltipFormatter::to_plain_text(&tooltip);
    assert!(plain_text.contains("앱솔랩스 세이버 (+8)"));
    assert!(plain_text.contains("REQ LEV : 160"));
    assert!(plain_text.contains("공격력 : +250 (205 +45)"));
    assert!(plain_text.contains("[잠재옵션: 레전드리]"));

    let md_text = TooltipFormatter::to_markdown(&tooltip);
    assert!(md_text.contains("### 앱솔랩스 세이버 (+8)"));
    assert!(md_text.contains("보스 몬스터 공격 시 데미지 : +40%"));

    let html_text = TooltipFormatter::to_html(&tooltip);
    assert!(html_text.contains("앱솔랩스 세이버 (+8)"));
    assert!(html_text.contains("#00FF33")); // Legendary green color
}

#[test]
fn test_skill_tooltip_end_to_end() {
    let mut properties = std::collections::HashMap::new();
    properties.insert("x".to_string(), wz_core::node::Value::Int(15));

    let lvl_info = SkillLevelInfo {
        level: 30,
        mp_cost: 35,
        hp_cost: 0,
        damage: 420,
        attack_count: 5,
        mob_count: 8,
        time: 180,
        range: 400,
        properties,
    };

    let skill = Skill {
        id: 1121008,
        name: Some("블래스트".to_string()),
        desc: Some("기사의 영혼을 모아 적을 타격한다.".to_string()),
        h_desc: Some("MP #mpCon 소비, 최대 #mobCount명의 적을 #damage% 데미지로 #attackCount번 공격, #time초간 최종 데미지 #x% 증가".to_string()),
        max_level: 30,
        master_level: 10,
        action: None,
        icon: None,
        icon_mouse_over: None,
        icon_disabled: None,
        levels: vec![lvl_info],
    };

    let tooltip = SkillTooltipBuilder::new(skill).with_level(30).build();
    let plain = TooltipFormatter::to_plain_text(&tooltip);

    assert!(plain.contains("블래스트"));
    assert!(plain.contains(
        "MP 35 소비, 최대 8명의 적을 420% 데미지로 5번 공격, 180초간 최종 데미지 15% 증가"
    ));
}

#[test]
fn test_set_item_tooltip_end_to_end() {
    let step2 = SetEffectStep {
        count: 2,
        options: vec![("incAllStat".to_string(), 20), ("incPAD".to_string(), 10)],
    };
    let step3 = SetEffectStep {
        count: 3,
        options: vec![("incPAD".to_string(), 20), ("bdR".to_string(), 10)],
    };

    let set_def = SetItemDefinition {
        id: 100,
        name: "카루타 세트".to_string(),
        part_ids: vec![1000000, 1040000, 1060000, 1302000],
        effects: vec![step2, step3],
    };

    let tooltip = SetItemTooltipBuilder::new(set_def)
        .with_equipped_parts(vec![1000000, 1040000]) // 2 items equipped
        .build();

    let plain = TooltipFormatter::to_plain_text(&tooltip);
    assert!(plain.contains("세트 효과 (2/4)"));
    assert!(plain.contains("2세트 효과"));
    assert!(plain.contains("올스탯 : +20"));
    assert!(plain.contains("3세트 효과"));
    assert!(plain.contains("보스 몬스터 공격 시 데미지 : +10%"));
}

#[test]
fn test_item_tooltip_end_to_end() {
    let mut spec = std::collections::HashMap::new();
    spec.insert("hp".to_string(), wz_core::node::Value::Int(500));
    spec.insert("mp".to_string(), wz_core::node::Value::Int(500));

    let item = Item {
        id: 2000004,
        category: ItemCategory::Consume,
        name: Some("엘릭서".to_string()),
        desc: Some("HP와 MP를 회복시켜주는 신비한 물약이다.".to_string()),
        slot_max: 100,
        price: 1000,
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
    let plain = TooltipFormatter::to_plain_text(&tooltip);

    assert!(plain.contains("엘릭서"));
    assert!(plain.contains("분류 : 소비"));
    assert!(plain.contains("HP 500 회복"));
    assert!(plain.contains("MP 500 회복"));
    assert!(plain.contains("상점 판매가 : 1000 메소"));
}

#[test]
fn test_visual_tooltip_korean_gear_with_green_bonus_and_starforce() {
    use wz_charasim::tooltip::{TooltipColors, TooltipVisualRenderer};

    let stats = EquipStats {
        inc_str: 50,
        inc_dex: 50,
        inc_pad: 180,
        req_level: 160,
        req_job: 1, // Warrior
        attack_speed: Some(4),
        ..Default::default()
    };

    let equip = Equip {
        id: 1302000,
        category: EquipCategory::Weapon,
        name: Some("제네시스 세이버".to_string()),
        desc: Some("검은 마법사의 힘이 깃든 궁극의 무기이다.".to_string()),
        stats,
        is_cash: false,
        is_boss_reward: true,
        is_superior: false,
        is_trade_block: true,
        icon: None,
        icon_raw: None,
    };

    let tooltip = GearTooltipBuilder::new(equip)
        .with_stars(22)
        .with_upgrade_count(10)
        .with_bonus_stats(vec![("STR".to_string(), 45), ("공격력".to_string(), 60)])
        .with_upgrade_stats(vec![("STR".to_string(), 30), ("공격력".to_string(), 50)])
        .with_starforce_stats(vec![("STR".to_string(), 80), ("공격력".to_string(), 90)])
        .with_potential(
            PotentialGrade::Legendary,
            vec![
                "보스 몬스터 공격 시 데미지 : +40%".to_string(),
                "크리티컬 데미지 : +8%".to_string(),
                "공격력 : +12%".to_string(),
            ],
        )
        .with_additional_potential(
            PotentialGrade::Unique,
            vec!["공격력 : +9%".to_string(), "올스탯 : +6%".to_string()],
        )
        .build();

    // Verify data breakdown
    let str_stat = tooltip.stats.iter().find(|s| s.stat_name == "STR").unwrap();
    assert_eq!(str_stat.base, 50);
    assert_eq!(str_stat.bonus, 45);
    assert_eq!(str_stat.upgrade, 30);
    assert_eq!(str_stat.starforce, 80);
    assert_eq!(str_stat.total, 205);

    // Verify visual sections contain green bonus color segment
    let gear_section = &tooltip.sections[0];
    let str_line = gear_section
        .lines
        .iter()
        .find(|l| l.plain_text().contains("STR"))
        .unwrap();
    let bonus_seg = str_line
        .segments
        .iter()
        .find(|s| s.text.contains("+45"))
        .unwrap();
    assert_eq!(bonus_seg.color, TooltipColors::BONUS_GREEN);

    let starforce_seg = str_line
        .segments
        .iter()
        .find(|s| s.text.contains("+80"))
        .unwrap();
    assert_eq!(starforce_seg.color, TooltipColors::STARFORCE_YELLOW);

    // Render full visual tooltip with cosmic-text
    let renderer = TooltipVisualRenderer::new();
    let rendered = renderer
        .render(&tooltip)
        .expect("Korean gear tooltip rendering should succeed");

    assert!(rendered.width >= 260);
    assert!(rendered.height >= 250);
    assert_eq!(
        rendered.rgba.len(),
        (rendered.width * rendered.height * 4) as usize
    );

    // Verify PNG encoding
    let png = rendered
        .to_png_bytes()
        .expect("Should encode PNG successfully");
    assert!(!png.is_empty());
    assert_eq!(&png[1..4], b"PNG");
}

#[test]
fn test_visual_tooltip_korean_skill_rendering() {
    use wz_charasim::tooltip::TooltipVisualRenderer;

    let mut properties = std::collections::HashMap::new();
    properties.insert("x".to_string(), wz_core::node::Value::Int(30));

    let lvl_info = SkillLevelInfo {
        level: 30,
        mp_cost: 45,
        hp_cost: 0,
        damage: 550,
        attack_count: 6,
        mob_count: 10,
        time: 200,
        range: 500,
        properties,
    };

    let skill = Skill {
        id: 1121008,
        name: Some("인피니티 블레이드".to_string()),
        desc: Some("무수한 빛의 검을 소환하여 전방을 초토화한다.".to_string()),
        h_desc: Some(
            "MP #mpCon 소비, 최대 #mobCount명의 적을 #damage% 데미지로 #attackCount번 공격"
                .to_string(),
        ),
        max_level: 30,
        master_level: 10,
        action: None,
        icon: None,
        icon_mouse_over: None,
        icon_disabled: None,
        levels: vec![lvl_info],
    };

    let tooltip = SkillTooltipBuilder::new(skill).with_level(30).build();
    let renderer = TooltipVisualRenderer::new();
    let rendered = renderer
        .render(&tooltip)
        .expect("Korean skill tooltip rendering should succeed");

    assert!(rendered.width >= 260);
    assert!(rendered.height >= 120);

    let png = rendered
        .to_png_bytes()
        .expect("Should encode PNG successfully");
    assert!(!png.is_empty());
}

#[test]
fn test_tooltip_word_wrap_boundary_and_no_overflow() {
    use wz_charasim::tooltip::renderer::TooltipVisualRenderer;

    let long_desc = "이 장비는 태초의 혼돈 속에서 벼려진 신비로운 고대의 마법 검으로, ".repeat(10);
    let item = Item {
        id: 2000000,
        category: ItemCategory::Consume,
        name: Some("신비로운 고대의 비약".to_string()),
        desc: Some(long_desc),
        slot_max: 100,
        price: 1000,
        unit_price: 0.0,
        req_level: 0,
        is_trade_block: true,
        is_not_sale: false,
        is_quest: false,
        icon: None,
        icon_raw: None,
        spec: std::collections::HashMap::new(),
    };

    let tooltip = ItemTooltipBuilder::new(item).build();
    let fixed_width = 290;
    let renderer = TooltipVisualRenderer::with_width(fixed_width);
    let rendered = renderer.render(&tooltip).expect("Word-wrap rendering");

    // Exact bounding invariant: width must strictly equal specified width
    assert_eq!(rendered.width, fixed_width);
    // Height must dynamically expand to accommodate multi-line wrapped text
    assert!(
        rendered.height >= 200,
        "Height was {}px; must expand for 10x repeated long Korean description",
        rendered.height
    );

    // Verify buffer integrity (width * height * 4 == rgba.len())
    assert_eq!(
        rendered.rgba.len(),
        (rendered.width * rendered.height * 4) as usize
    );
}

#[test]
fn test_bonus_green_and_starforce_pixel_verification() {
    use wz_charasim::tooltip::renderer::TooltipVisualRenderer;

    let stats = EquipStats {
        inc_str: 100,
        inc_pad: 300,
        req_level: 200,
        req_job: 1,
        ..Default::default()
    };

    let equip = Equip {
        id: 1212000,
        category: EquipCategory::Weapon,
        name: Some("제네시스 무기".to_string()),
        desc: Some("검은 마법사의 힘이 깃든 무기".to_string()),
        stats,
        is_cash: false,
        is_boss_reward: true,
        is_superior: false,
        is_trade_block: true,
        icon: None,
        icon_raw: None,
    };

    let tooltip = GearTooltipBuilder::new(equip)
        .with_stars(22)
        .with_upgrade_count(10)
        .with_bonus_stats(vec![("STR".to_string(), 45), ("공격력".to_string(), 85)])
        .build();

    let renderer = TooltipVisualRenderer::with_width(300);
    let rendered = renderer
        .render(&tooltip)
        .expect("Render gear with starforce and bonus");

    // Pixel-level audit:
    // 1. Verify existence of Rebirth Flame Bonus Green: R=0x66, G=0xFF, B=0x00 (#66FF00)
    let mut found_bonus_green = false;
    // 2. Verify existence of Starforce Yellow: R=0xFF, G=0xCC, B=0x00 (#FFCC00)
    let mut found_starforce_yellow = false;
    // 3. Verify existence of 1px drop shadow / border dark pixels: Alpha > 0 and RGB < 50
    let mut found_shadow = false;

    for chunk in rendered.rgba.as_chunks::<4>().0 {
        let (r, g, b, a) = (chunk[0], chunk[1], chunk[2], chunk[3]);
        if a > 200 {
            // Check bonus green (approximate due to anti-aliasing / font blending)
            if g >= 240 && (80..=130).contains(&r) && b <= 20 {
                found_bonus_green = true;
            }
            // Check starforce yellow
            if r >= 240 && (180..=220).contains(&g) && b <= 30 {
                found_starforce_yellow = true;
            }
            // Check drop shadow / dark outline
            if r <= 30 && g <= 30 && b <= 30 {
                found_shadow = true;
            }
        }
    }

    assert!(
        found_bonus_green,
        "Pixel buffer must contain #66FF00 bonus green stats"
    );
    assert!(
        found_starforce_yellow,
        "Pixel buffer must contain #FFCC00 starforce stars"
    );
    assert!(
        found_shadow,
        "Pixel buffer must contain drop shadow / outline pixels"
    );
}
