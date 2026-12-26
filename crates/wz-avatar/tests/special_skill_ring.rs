//! 특수 스킬 반지 툴팁 줄(원본 seotbeo `712e107`, #226).
//!
//! 기대값은 원본 `GearTooltipRender22` 본문을 읽고 쓴 것이다. 원본 릴리스(`m26111600`)
//! 에는 이 변경이 없어 C# 하네스로는 대조하지 못한다.

use wz_avatar::{
    gear_body_lines, special_skill_ring, special_skill_ring_line, special_skill_ring_tags,
    SpecialSkillRing,
};
use wz_core::image::{ImageValue, Node};

fn info(pairs: &[(&str, i32)]) -> Node {
    let mut node = Node::new("info");
    node.children = pairs
        .iter()
        .map(|(name, value)| {
            let mut child = Node::new(*name);
            child.value = Some(ImageValue::Int(*value));
            child
        })
        .collect();
    node
}

#[test]
fn kind_follows_original_priority() {
    assert_eq!(special_skill_ring(&info(&[])), None);
    assert_eq!(
        special_skill_ring(&info(&[("activeSkillRing", 1)])),
        Some(SpecialSkillRing::Active)
    );
    assert_eq!(
        special_skill_ring(&info(&[("passiveSkillRing", 1)])),
        Some(SpecialSkillRing::Passive)
    );
    // 둘 다 있으면 `isActiveSkillRing ? "액티브" : "패시브"`.
    assert_eq!(
        special_skill_ring(&info(&[("passiveSkillRing", 1), ("activeSkillRing", 1)])),
        Some(SpecialSkillRing::Active)
    );
    // 원본은 `value > 0` 이다. 0·음수는 반지로 보지 않는다.
    assert_eq!(special_skill_ring(&info(&[("activeSkillRing", 0)])), None);
    assert_eq!(special_skill_ring(&info(&[("activeSkillRing", -1)])), None);
    assert_eq!(
        special_skill_ring(&info(&[("activeSkillRing", 0), ("passiveSkillRing", 2)])),
        Some(SpecialSkillRing::Passive)
    );
}

#[test]
fn lines_and_tags() {
    let passive = info(&[("passiveSkillRing", 1)]);
    assert_eq!(
        special_skill_ring_line(&passive).as_deref(),
        Some("반지 종류 : 패시브 특수 스킬 반지")
    );
    assert_eq!(
        special_skill_ring_tags(&passive),
        vec![
            "아이템 그룹 내 중복 장착 불가 (특수 스킬 반지)".to_string(),
            "패시브 특수 스킬 반지 중복 장착 불가".to_string(),
        ]
    );
    let active = info(&[("activeSkillRing", 1)]);
    assert_eq!(
        special_skill_ring_tags(&active)[1],
        "액티브 특수 스킬 반지 중복 장착 불가"
    );
    assert!(special_skill_ring_line(&info(&[])).is_none());
    assert!(special_skill_ring_tags(&info(&[])).is_empty());
}

#[test]
fn body_lines_wrap_stat_lines() {
    let node = info(&[("incSTR", 5), ("passiveSkillRing", 1)]);
    let lines = gear_body_lines(&node);
    assert_eq!(
        lines.first().map(String::as_str),
        Some("반지 종류 : 패시브 특수 스킬 반지")
    );
    assert!(lines.iter().any(|line| line.contains("STR")), "{lines:?}");
    assert_eq!(
        lines.last().map(String::as_str),
        Some("패시브 특수 스킬 반지 중복 장착 불가")
    );
    // 반지가 아니면 능력치 줄만 그대로.
    let plain = info(&[("incSTR", 5)]);
    assert_eq!(gear_body_lines(&plain), wz_avatar::gear_stat_lines(&plain));
}
