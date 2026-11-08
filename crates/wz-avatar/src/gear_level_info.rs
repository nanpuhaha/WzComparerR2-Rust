//! `GearLevelInfo.CreateFromNode` — 장비 성장/레벨업 정보.
//!
//! 원본 `WzComparerR2.Common/CharaSim/GearLevelInfo.cs` 와, `level` 서브트리를
//! 조립하는 `Gear.cs` / `Item.cs` 의 공통 로직을 옮겼다.
//!
//! 구조는 두 갈래다.
//!
//! ```text
//! info/level/
//!   fixLevel : int          ← Gear.cs 만 읽는다
//!   info/
//!     1 .. N : exp, point, decPoint, <prop>Min, <prop>Max, <prop>
//!   case/
//!     <case>/
//!       prob : int
//!       <level>/        ← info/N 노드의 **텍스트**(보통 N)
//!         hs : string
//!         Skill/          { id, level } 목록
//!         EquipmentSkill/ { id, level } 목록
//! ```
//!
//! `GearLevelInfo.CreateFromNode` 는 `info/N` 한 개만 파싱하고, `case` 병합은
//! 부모(`Gear`/`Item`)가 한다. 여기서는 둘 다 제공한다 —
//! [`GearLevelInfo::create_from_node`] 와 [`parse_level_node`].

use std::collections::BTreeMap;

use wz_core::image::Node;
use wz_db::gear_prop::GearPropType;

use crate::chara_node::{child, get_value_i32, get_value_string};

/// `GearLevelInfo.Range` — `Min`/`Max` 한 쌍.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GearLevelRange {
    pub min: i32,
    pub max: i32,
}

/// `GearLevelInfo`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GearLevelInfo {
    pub level: i32,
    pub bonus_props: BTreeMap<GearPropType, GearLevelRange>,
    pub exp: i32,
    pub point: i32,
    pub dec_point: i32,
    pub hs: Option<String>,
    pub prob: i32,
    pub prob_total: i32,
    pub skills: BTreeMap<i32, i32>,
    pub equipment_skills: BTreeMap<i32, i32>,
}

impl GearLevelInfo {
    /// `GearLevelInfo.CreateFromNode(node)` — `info/N` 한 노드.
    pub fn create_from_node(node: &Node) -> Self {
        let mut info = GearLevelInfo::default();
        for sub in node.object_children() {
            let text = sub.name.as_ref();
            match text {
                "exp" => info.exp = get_value_i32(Some(sub), 0),
                "point" => info.point = get_value_i32(Some(sub), 0),
                "decPoint" => info.dec_point = get_value_i32(Some(sub), 0),
                _ => {
                    // 원본은 `EndsWith("Min"/"Max")` (대소문자 구분) 뒤 3글자를 뗀다.
                    let prefix = if text.ends_with("Min") || text.ends_with("Max") {
                        &text[..text.len() - 3]
                    } else {
                        text
                    };
                    let Some(prop) = GearPropType::parse_ci(prefix) else {
                        continue; // 원본 `catch {}` — 알 수 없는 이름은 무시
                    };
                    let value = get_value_i32(Some(sub), 0);
                    let range = info.bonus_props.entry(prop).or_default();
                    if text.ends_with("Min") {
                        range.min = value;
                    } else if text.ends_with("Max") {
                        range.max = value;
                    } else {
                        range.min = value;
                        range.max = value;
                    }
                }
            }
        }
        info
    }
}

/// `level` 노드의 `fixLevel` (Gear.cs 전용, Item.cs 는 읽지 않는다).
pub fn level_fix_flag(level_node: &Node) -> bool {
    get_value_i32(child(level_node, "fixLevel"), 0) != 0
}

/// `GearLevelInfo` 한 개를 JSON 으로 — CLI/파리티 공용 표현.
///
/// 필드 이름은 C# 하네스(`DumpLevels`)와 같다.
pub fn gear_level_json(level: &GearLevelInfo) -> serde_json::Value {
    serde_json::json!({
        "level": level.level,
        "exp": level.exp,
        "point": level.point,
        "dec_point": level.dec_point,
        "bonus_props": level.bonus_props.iter().map(|(prop, range)| serde_json::json!({
            "value": prop.value(),
            "name": prop.name(),
            "min": range.min,
            "max": range.max,
        })).collect::<Vec<_>>(),
        "hs": level.hs,
        "prob": level.prob,
        "prob_total": level.prob_total,
        "skills": level.skills.iter().map(|(k, v)| serde_json::json!([k, v])).collect::<Vec<_>>(),
        "equipment_skills": level.equipment_skills.iter()
            .map(|(k, v)| serde_json::json!([k, v])).collect::<Vec<_>>(),
    })
}

/// `info/level` 서브트리를 `Gear.cs`/`Item.cs` 와 같은 순서로 조립한다.
///
/// 1. `info/1`, `info/2`, … 를 **연속으로 존재하는 동안** 읽고 `Level` 을
///    노드 이름의 정수 파싱 결과로 덮어쓴다 (`Int32.TryParse`, 실패 시 0).
/// 2. `case/<case>/prob` 을 모두 더해 `ProbTotal` 을 만든다.
/// 3. 각 `case` 에서 `info.Level.ToString()` 이름의 자식을 찾아
///    `hs` / `Skill` / `EquipmentSkill` / `prob` 을 병합한다.
pub fn parse_level_node(level_node: &Node) -> Vec<GearLevelInfo> {
    let mut levels = Vec::new();
    if let Some(info_node) = child(level_node, "info") {
        let mut index = 1;
        while let Some(level_info_node) = child(info_node, &index.to_string()) {
            let mut info = GearLevelInfo::create_from_node(level_info_node);
            info.level = level_info_node.name.parse::<i32>().unwrap_or(0);
            levels.push(info);
            index += 1;
        }
    }

    if let Some(case_node) = child(level_node, "case") {
        let mut prob_total = 0i32;
        for case in case_node.object_children() {
            let prob = get_value_i32(child(case, "prob"), 0);
            prob_total = prob_total.saturating_add(prob);
            for info in &mut levels {
                let Some(case_level) = child(case, &info.level.to_string()) else {
                    continue;
                };
                if let Some(hs) = get_value_string(child(case_level, "hs")) {
                    info.hs = Some(hs);
                }
                if let Some(skills) = child(case_level, "Skill") {
                    merge_skill_map(&mut info.skills, skills);
                }
                if let Some(skills) = child(case_level, "EquipmentSkill") {
                    merge_skill_map(&mut info.equipment_skills, skills);
                }
                info.prob = prob;
            }
        }
        for info in &mut levels {
            info.prob_total = prob_total;
        }
    }

    levels
}

/// `Skill`/`EquipmentSkill` 목록 — `id`/`level` 이 모두 0 이상일 때만 넣는다.
fn merge_skill_map(map: &mut BTreeMap<i32, i32>, node: &Node) {
    for skill in node.object_children() {
        let id = get_value_i32(child(skill, "id"), -1);
        let level = get_value_i32(child(skill, "level"), -1);
        if id >= 0 && level >= 0 {
            map.insert(id, level);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::ImageValue;

    fn leaf(name: &str, value: ImageValue) -> Node {
        let mut node = Node::new(name);
        node.value = Some(value);
        node
    }

    fn parent(name: &str, children: Vec<Node>) -> Node {
        let mut node = Node::new(name);
        node.children = children;
        node
    }

    fn int(name: &str, value: i32) -> Node {
        leaf(name, ImageValue::Int(value))
    }

    #[test]
    fn min_max_and_bare_values_follow_original_order() {
        let info = parent(
            "1",
            vec![
                int("exp", 100),
                int("point", 1),
                int("decPoint", 2),
                int("incSTRMin", 3),
                int("incSTRMax", 9),
                int("incDEX", 4),
                leaf("junk", ImageValue::Int(1)),
            ],
        );
        let parsed = GearLevelInfo::create_from_node(&info);
        assert_eq!(parsed.exp, 100);
        assert_eq!(parsed.point, 1);
        assert_eq!(parsed.dec_point, 2);
        assert_eq!(
            parsed.bonus_props.get(&GearPropType(3)),
            Some(&GearLevelRange { min: 3, max: 9 })
        );
        assert_eq!(
            parsed.bonus_props.get(&GearPropType(5)),
            Some(&GearLevelRange { min: 4, max: 4 })
        );
        assert_eq!(parsed.bonus_props.len(), 2);
    }

    #[test]
    fn case_merges_hs_skills_and_prob_total() {
        let level = parent(
            "level",
            vec![
                int("fixLevel", 1),
                parent(
                    "info",
                    vec![
                        parent("1", vec![int("exp", 10)]),
                        parent("2", vec![int("exp", 20)]),
                    ],
                ),
                parent(
                    "case",
                    vec![
                        parent(
                            "0",
                            vec![
                                int("prob", 40),
                                parent(
                                    "1",
                                    vec![
                                        leaf("hs", ImageValue::Str("h".into())),
                                        parent(
                                            "Skill",
                                            vec![parent("0", vec![int("id", 1), int("level", 2)])],
                                        ),
                                    ],
                                ),
                            ],
                        ),
                        parent(
                            "1",
                            vec![
                                int("prob", 60),
                                parent(
                                    "2",
                                    vec![parent(
                                        "EquipmentSkill",
                                        vec![parent("0", vec![int("id", 9), int("level", 3)])],
                                    )],
                                ),
                            ],
                        ),
                    ],
                ),
            ],
        );
        let levels = parse_level_node(&level);
        assert!(level_fix_flag(&level));
        assert_eq!(levels.len(), 2);
        assert_eq!(levels[0].level, 1);
        assert_eq!(levels[0].hs.as_deref(), Some("h"));
        assert_eq!(levels[0].skills.get(&1), Some(&2));
        assert_eq!(levels[0].prob, 40);
        assert_eq!(levels[0].prob_total, 100);
        assert_eq!(levels[1].level, 2);
        assert_eq!(levels[1].equipment_skills.get(&9), Some(&3));
        assert_eq!(levels[1].prob, 60);
        assert_eq!(levels[1].prob_total, 100);
    }
}
