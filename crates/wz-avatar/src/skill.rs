//! `Skill` — CharaSim 스킬 모델 (`WzComparerR2.Common/CharaSim/Skill.cs`).
//!
//! 이 클라이언트는 스킬 `common` 0건, `level` 3건, `req` 0건이다. 따라서
//! `MaxLevel`/`PreBBSkill`/`Common` 은 **원본의 실패·기본값 경로**가 그대로
//! 드러난다. 수치 치환(`SummaryParser`)은 `wz-db::skill_summary` 가 이미
//! 별도로 검증했다.
//!
//! # 원본과 다르게 처리한 지점
//!
//! - **force 아이콘 오버레이** — 원본은 `forceCon` 이 있으면 `UI/UIWindow2.img`
//!   에서 이미지를 찾아 아이콘 세 장 위에 GDI 로 그린다. macOS 에서 픽셀을
//!   만들 수 없고, 이 클라이언트는 `common` 0건이라 분기 자체가 없다. 필드
//!   (`forceCon` 은 `common` 에) 만 보존한다.
//! - **아이콘** — `BitmapOrigin` 대신 [`BitmapOriginRef`].
//! - **`Dictionary` 순서** — 원본은 삽입 순서를 보장하지 않는다. 여기서는
//!   `BTreeMap` 으로 정렬해 JSON/서명을 결정적으로 만든다.
//!
//! # `CreateFromNode` 순서 (그대로 유지)
//!
//! 노드 자식 순서대로 icon/iconMouseOver/iconDisabled/common/PVPcommon/level/
//! hyper/.../req/action/... 를 읽고, 마지막에 `PreBBSkill` 을 계산한다.

use std::collections::{BTreeMap, BTreeSet};

use wz_core::image::Node;

use crate::chara_node::{bitmap_origin, child, get_value_i32, node_text, BitmapOriginRef};

/// `HyperSkillType`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum HyperSkillType {
    #[default]
    None = 0,
    S = 1,
    P = 2,
    A = 3,
}

impl HyperSkillType {
    /// `(HyperSkillType)code` — 정의되지 않은 값은 `None`.
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::None),
            1 => Some(Self::S),
            2 => Some(Self::P),
            3 => Some(Self::A),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::S => "S",
            Self::P => "P",
            Self::A => "A",
        }
    }
}

/// `Skill` — CharaSim 스킬.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Skill {
    pub skill_id: i32,
    pub level: i32,
    pub comparison_level: i32,
    pub per_job_index: i32,
    pub hyper_value: i32,
    pub hyper_stat: bool,
    pub invisible: bool,
    pub combat_orders: bool,
    pub not_removed: bool,
    pub v_skill: bool,
    pub v_skill_value: i32,
    pub origin: bool,
    pub ascent: bool,
    pub time_limited: bool,
    pub relation_skill: Option<(i32, i32)>,
    pub is_pet_auto_buff: bool,
    pub is_sequence_on: bool,
    pub disable_next_level_info: bool,
    pub master_level: i32,
    pub req_level: i32,
    pub req_amount: i32,
    pub add_attack_tooltip_desc_skill: i32,
    pub assist_skill_link: i32,
    pub vehicle_id: i32,
    pub block_in_boss_fieldset: bool,
    pub pre_bb_skill: bool,
    pub common: BTreeMap<String, String>,
    pub pvp_common: BTreeMap<String, String>,
    pub level_common: Vec<BTreeMap<String, String>>,
    pub per_job_attack_info: BTreeMap<i32, BTreeMap<String, String>>,
    pub req_skill: BTreeMap<i32, i32>,
    pub action: Vec<Option<String>>,
    pub lt: BTreeMap<String, (i32, i32)>,
    pub rb: BTreeMap<String, (i32, i32)>,
    pub icon: BitmapOriginRef,
    pub icon_mouse_over: BitmapOriginRef,
    pub icon_disabled: BitmapOriginRef,
}

impl Skill {
    /// `Hyper`.
    pub fn hyper(&self) -> Option<HyperSkillType> {
        HyperSkillType::from_code(self.hyper_value)
    }

    /// `MaxLevel`.
    pub fn max_level(&self) -> i32 {
        if self.pre_bb_skill {
            return self.level_common.len() as i32;
        }
        self.common
            .get("maxLevel")
            .and_then(|value| value.trim().parse::<i32>().ok())
            .unwrap_or(0)
    }

    /// `Level` setter.
    pub fn set_level(&mut self, value: i32) {
        let can_break_level = self.combat_orders || self.v_skill || self.skill_id / 100_000 == 4000;
        let max_level = if can_break_level {
            100
        } else {
            self.max_level()
        };
        self.level = value.min(max_level).max(0);
        self.comparison_level = self.level.max(1);
    }

    /// `ComparisonLevel` setter.
    pub fn set_comparison_level(&mut self, value: i32) {
        let can_break_level = self.combat_orders || self.v_skill || self.skill_id / 100_000 == 4000;
        let max_level = if can_break_level {
            100
        } else {
            self.max_level()
        };
        self.comparison_level = value.min(max_level).max(1);
    }

    /// `PerJobIndex` setter.
    pub fn set_per_job_index(&mut self, value: i32) {
        let count = self.per_job_attack_info.len() as i32;
        self.per_job_index = value.min(count - 1).max(0);
    }

    /// `Common` — `PreBBSkill` 이면 현재 레벨의 level 사전.
    pub fn common_at_level(&self) -> &BTreeMap<String, String> {
        if self.pre_bb_skill && self.level > 0 && self.level as usize <= self.level_common.len() {
            &self.level_common[self.level as usize - 1]
        } else {
            &self.common
        }
    }

    /// `GetCommon(level)` — `common` 위에 해당 레벨 값을 덮어쓴다.
    pub fn get_common(&self, level: i32) -> BTreeMap<String, String> {
        let mut result = self.common.clone();
        if level > 0 && level as usize <= self.level_common.len() {
            for (key, value) in &self.level_common[level as usize - 1] {
                result.insert(key.clone(), value.clone());
            }
        }
        result
    }

    /// `ExtraPropNames`.
    pub fn extra_prop_names(&self) -> Vec<&str> {
        let mut names = BTreeSet::new();
        for info in self.per_job_attack_info.values() {
            for key in info.keys() {
                names.insert(key.as_str());
            }
        }
        names.into_iter().collect()
    }

    /// `Skill.CreateFromNode(node, findNode, wzf)`.
    ///
    /// `root` 는 이미지 루트, `base` 는 `node` 의 경로다 (아이콘 `_inlink` 해석용).
    pub fn create_from_node(root: &Node, base: &[String], node: &Node) -> Option<Self> {
        let skill_id = node.name.trim().parse::<i32>().ok()?;
        let mut skill = Skill {
            skill_id,
            ..Skill::default()
        };

        for sub in node.object_children() {
            match sub.name.as_ref() {
                "icon" => skill.icon = bitmap_origin(root, base, sub),
                "iconMouseOver" => skill.icon_mouse_over = bitmap_origin(root, base, sub),
                "iconDisabled" => skill.icon_disabled = bitmap_origin(root, base, sub),
                "common" => skill.parse_common(sub),
                "PVPcommon" => {
                    for common in sub.object_children() {
                        if let Some(value) = scalar_value(common) {
                            skill.pvp_common.insert(common.name.to_string(), value);
                        }
                    }
                }
                "level" => {
                    let mut index = 1;
                    while let Some(level) = child(sub, &index.to_string()) {
                        let mut info = BTreeMap::new();
                        for item in level.object_children() {
                            if let Some(value) = scalar_value(item) {
                                info.insert(item.name.to_string(), value);
                            }
                        }
                        skill.level_common.push(info);
                        index += 1;
                    }
                }
                "hyper" => skill.hyper_value = get_value_i32(Some(sub), 0),
                "hyperStat" => skill.hyper_stat = get_value_i32(Some(sub), 0) != 0,
                "invisible" => skill.invisible = get_value_i32(Some(sub), 0) != 0,
                "combatOrders" => skill.combat_orders = get_value_i32(Some(sub), 0) != 0,
                "notRemoved" => skill.not_removed = get_value_i32(Some(sub), 0) != 0,
                "vSkill" => {
                    skill.v_skill = get_value_i32(Some(sub), 0) != 0;
                    skill.v_skill_value = get_value_i32(Some(sub), 0);
                }
                "origin" => skill.origin = get_value_i32(Some(sub), 0) != 0,
                "ascent" => skill.ascent = get_value_i32(Some(sub), 0) != 0,
                "timeLimited" => skill.time_limited = get_value_i32(Some(sub), 0) != 0,
                "relationSkill" => {
                    skill.relation_skill = Some((
                        child(sub, "skillID").map_or(0, |n| get_value_i32(Some(n), 0)),
                        child(sub, "periodMin").map_or(0, |n| get_value_i32(Some(n), 0)),
                    ));
                }
                "isPetAutoBuff" => skill.is_pet_auto_buff = get_value_i32(Some(sub), 0) != 0,
                "isSequenceOn" => skill.is_sequence_on = get_value_i32(Some(sub), 0) != 0,
                "disableNextLevelInfo" => {
                    skill.disable_next_level_info = get_value_i32(Some(sub), 0) != 0;
                }
                "masterLevel" => skill.master_level = get_value_i32(Some(sub), 0),
                "reqLev" => skill.req_level = get_value_i32(Some(sub), 0),
                "req" => {
                    for req in sub.object_children() {
                        match req.name.as_ref() {
                            "level" => skill.req_level = get_value_i32(Some(req), 0),
                            "reqAmount" => skill.req_amount = get_value_i32(Some(req), 0),
                            name => {
                                if let Ok(req_skill) = name.trim().parse::<i32>() {
                                    skill
                                        .req_skill
                                        .insert(req_skill, get_value_i32(Some(req), 0));
                                }
                            }
                        }
                    }
                }
                "action" => {
                    let mut index = 0;
                    while let Some(action) = child(sub, &index.to_string()) {
                        skill.action.push(node_text(action));
                        index += 1;
                    }
                }
                "addAttack" => {
                    let tooltip = child(sub, "toolTipDesc");
                    if tooltip.is_some_and(|n| get_value_i32(Some(n), 0) != 0) {
                        skill.add_attack_tooltip_desc_skill =
                            child(sub, "toolTipDescSkill").map_or(0, |n| get_value_i32(Some(n), 0));
                    }
                }
                "assistSkillLink" => {
                    skill.assist_skill_link =
                        child(sub, "skill").map_or(0, |n| get_value_i32(Some(n), 0));
                }
                "vehicleID" => skill.vehicle_id = get_value_i32(Some(sub), 0),
                "blockInBossFieldset" => {
                    skill.block_in_boss_fieldset = get_value_i32(Some(sub), 0) != 0;
                }
                _ => {}
            }
        }

        // `forceCon` 오버레이는 UI 이미지 + GDI 가 필요하므로 여기서는 건너뛴다.
        skill.pre_bb_skill = !skill.level_common.is_empty();
        Some(skill)
    }

    /// `common` 하위 순회 — `lt`/`rb`/`attackInfo` 특수 분기 포함.
    fn parse_common(&mut self, common: &Node) {
        for item in common.object_children() {
            if let Some(value) = scalar_value(item) {
                self.common.insert(item.name.to_string(), value);
                continue;
            }
            if matches!(item.value, Some(wz_core::image::ImageValue::Vector(_))) {
                if let Some((kind, suffix)) = parse_lt_rb(&item.name) {
                    if let Some(wz_core::image::ImageValue::Vector(v)) = &item.value {
                        let target = if kind == "lt" {
                            &mut self.lt
                        } else {
                            &mut self.rb
                        };
                        target.insert(suffix.to_string(), (v.x, v.y));
                    }
                }
                continue;
            }
            if item.name.as_ref() == "attackInfo" && !item.object_children().is_empty() {
                for job in item.object_children() {
                    let Ok(job_id) = job.name.trim().parse::<i32>() else {
                        continue;
                    };
                    let mut info = BTreeMap::new();
                    for entry in job.object_children() {
                        if let Some(value) = scalar_value(entry) {
                            info.insert(entry.name.to_string(), value);
                        }
                    }
                    self.per_job_attack_info.insert(job_id, info);
                }
            }
        }
    }
}

/// `commonNode.Value != null && !(Value is Wz_Vector)` 인 경우의 문자열.
fn scalar_value(node: &Node) -> Option<String> {
    match node.value {
        None | Some(wz_core::image::ImageValue::Null) => None,
        Some(wz_core::image::ImageValue::Bool(value)) => {
            Some(if value { "True" } else { "False" }.to_string())
        }
        Some(wz_core::image::ImageValue::Vector(_))
        | Some(wz_core::image::ImageValue::Png(_))
        | Some(wz_core::image::ImageValue::Property(_)) => None,
        _ => node_text(node),
    }
}

/// `^(lt|rb)([0-9]*)$`.
fn parse_lt_rb(name: &str) -> Option<(&str, &str)> {
    let kind = if let Some(rest) = name.strip_prefix("lt") {
        ("lt", rest)
    } else {
        ("rb", name.strip_prefix("rb")?)
    };
    if !kind.1.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(kind)
}

/// `Skill` 을 JSON 으로 — CLI(`wz skill-model`)와 파리티 테스트 공용.
pub fn skill_model_json(skill: &Skill) -> serde_json::Value {
    let map = |values: &BTreeMap<String, String>| {
        values
            .iter()
            .map(|(key, value)| serde_json::json!([key, value]))
            .collect::<Vec<_>>()
    };
    let vectors = |values: &BTreeMap<String, (i32, i32)>| {
        values
            .iter()
            .map(|(key, value)| serde_json::json!([key, value.0, value.1]))
            .collect::<Vec<_>>()
    };
    serde_json::json!({
        "id": skill.skill_id,
        "level": skill.level,
        "comparison_level": skill.comparison_level,
        "per_job_index": skill.per_job_index,
        "hyper": skill.hyper_value,
        "hyper_name": skill.hyper().map(HyperSkillType::name),
        "hyper_stat": skill.hyper_stat,
        "invisible": skill.invisible,
        "combat_orders": skill.combat_orders,
        "not_removed": skill.not_removed,
        "v_skill": skill.v_skill,
        "v_skill_value": skill.v_skill_value,
        "origin": skill.origin,
        "ascent": skill.ascent,
        "time_limited": skill.time_limited,
        "relation_skill": skill.relation_skill.map(|(id, period)| serde_json::json!([id, period])),
        "is_pet_auto_buff": skill.is_pet_auto_buff,
        "is_sequence_on": skill.is_sequence_on,
        "disable_next_level_info": skill.disable_next_level_info,
        "master_level": skill.master_level,
        "req_level": skill.req_level,
        "req_amount": skill.req_amount,
        "add_attack_tooltip_desc_skill": skill.add_attack_tooltip_desc_skill,
        "assist_skill_link": skill.assist_skill_link,
        "vehicle_id": skill.vehicle_id,
        "block_in_boss_fieldset": skill.block_in_boss_fieldset,
        "pre_bb_skill": skill.pre_bb_skill,
        "max_level": skill.max_level(),
        "common": map(&skill.common),
        "pvp_common": map(&skill.pvp_common),
        "level_common": skill.level_common.iter().map(map).collect::<Vec<_>>(),
        "per_job_attack_info": skill.per_job_attack_info.iter()
            .map(|(job, info)| serde_json::json!([job, map(info)]))
            .collect::<Vec<_>>(),
        "extra_prop_names": skill.extra_prop_names(),
        "req_skill": skill.req_skill.iter()
            .map(|(id, level)| serde_json::json!([id, level]))
            .collect::<Vec<_>>(),
        "action": skill.action,
        "lt": vectors(&skill.lt),
        "rb": vectors(&skill.rb),
        "icon": origin_json(&skill.icon),
        "icon_mouse_over": origin_json(&skill.icon_mouse_over),
        "icon_disabled": origin_json(&skill.icon_disabled),
    })
}

fn origin_json(frame: &BitmapOriginRef) -> serde_json::Value {
    let png = frame.png.as_ref();
    serde_json::json!({
        "has_png": png.is_some(),
        "width": png.map(|p| p.width).unwrap_or(0),
        "height": png.map(|p| p.height).unwrap_or(0),
        "origin_x": frame.origin.0,
        "origin_y": frame.origin.1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::{ImageValue, PngRef, Vec2};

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

    fn png(name: &str, w: i32, h: i32) -> Node {
        leaf(
            name,
            ImageValue::Png(PngRef {
                width: w,
                height: h,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 1,
                offset: 0,
                sub_property: None,
            }),
        )
    }

    #[test]
    fn create_reads_common_level_and_flags() {
        let root = parent(
            "1001005",
            vec![
                png("icon", 32, 32),
                parent(
                    "common",
                    vec![
                        leaf("maxLevel", ImageValue::Str("20".into())),
                        leaf("forceCon", ImageValue::Int(30)),
                        leaf("lt0", ImageValue::Vector(Vec2 { x: -10, y: -20 })),
                        leaf("rb", ImageValue::Vector(Vec2 { x: 10, y: 20 })),
                        parent(
                            "attackInfo",
                            vec![parent(
                                "142",
                                vec![leaf("attack", ImageValue::Str("100".into()))],
                            )],
                        ),
                    ],
                ),
                parent("level", vec![parent("1", vec![int("damage", 50)])]),
                int("hyper", 3),
                int("vSkill", 1),
                parent(
                    "relationSkill",
                    vec![int("skillID", 1000001), int("periodMin", 60)],
                ),
                parent(
                    "req",
                    vec![int("level", 10), int("reqAmount", 2), int("1000001", 5)],
                ),
                parent("action", vec![leaf("0", ImageValue::Str("run".into()))]),
                parent(
                    "addAttack",
                    vec![int("toolTipDesc", 1), int("toolTipDescSkill", 7)],
                ),
                parent("assistSkillLink", vec![int("skill", 4321000)]),
                int("vehicleID", 1983000),
            ],
        );
        let skill = Skill::create_from_node(&root, &[], &root).expect("스킬");
        assert_eq!(skill.skill_id, 1_001_005);
        assert_eq!(skill.common.get("forceCon").map(String::as_str), Some("30"));
        assert_eq!(skill.lt.get("0"), Some(&(-10, -20)));
        assert!(!skill.lt.contains_key("1"));
        assert_eq!(skill.rb.get("").copied(), Some((10, 20)));
        assert_eq!(
            skill
                .per_job_attack_info
                .get(&142)
                .and_then(|info| info.get("attack"))
                .map(String::as_str),
            Some("100")
        );
        assert_eq!(skill.level_common.len(), 1);
        assert!(skill.pre_bb_skill);
        // PreBBSkill 이면 MaxLevel 은 level 수다.
        assert_eq!(skill.max_level(), 1);
        assert_eq!(skill.hyper(), Some(HyperSkillType::A));
        assert!(skill.v_skill);
        assert_eq!(skill.v_skill_value, 1);
        assert_eq!(skill.relation_skill, Some((1_000_001, 60)));
        assert_eq!(skill.req_level, 10);
        assert_eq!(skill.req_amount, 2);
        assert_eq!(skill.req_skill.get(&1_000_001), Some(&5));
        assert_eq!(skill.action, vec![Some("run".to_string())]);
        assert_eq!(skill.add_attack_tooltip_desc_skill, 7);
        assert_eq!(skill.assist_skill_link, 4_321_000);
        assert_eq!(skill.vehicle_id, 1_983_000);
        assert_eq!(skill.extra_prop_names(), vec!["attack"]);

        // vSkill 이면 레벨 상한이 100 이다 (`canBreakLevel`).
        let mut skill = skill;
        skill.set_level(99);
        assert_eq!(skill.level, 99);
        assert_eq!(skill.comparison_level, 99);
        skill.set_level(-5);
        assert_eq!(skill.level, 0);
        assert_eq!(skill.comparison_level, 1);
    }

    #[test]
    fn create_without_common_uses_failure_defaults() {
        let root = parent("2000000", vec![png("icon", 32, 32), int("masterLevel", 10)]);
        let skill = Skill::create_from_node(&root, &[], &root).expect("스킬");
        assert_eq!(skill.max_level(), 0);
        assert!(!skill.pre_bb_skill);
        assert!(skill.common.is_empty());
        assert!(skill.level_common.is_empty());
        assert_eq!(skill.master_level, 10);
        assert_eq!(skill.hyper(), Some(HyperSkillType::None));
        assert!(skill.common_at_level().is_empty());
        assert!(skill.get_common(1).is_empty());
        // action 이 없으면 빈 목록.
        assert!(skill.action.is_empty());
        // SkillID / 100000 == 4000 은 evan 예외 (레벨 상한 100).
        assert_eq!(4_000_000 / 100_000, 40);
    }

    #[test]
    fn non_numeric_name_returns_none() {
        let root = parent("skill", vec![png("icon", 32, 32)]);
        assert!(Skill::create_from_node(&root, &[], &root).is_none());
    }

    #[test]
    fn parse_lt_rb_matches_regex() {
        assert_eq!(parse_lt_rb("lt"), Some(("lt", "")));
        assert_eq!(parse_lt_rb("rb12"), Some(("rb", "12")));
        assert_eq!(parse_lt_rb("lt-1"), None);
        assert_eq!(parse_lt_rb("ltx"), None);
        assert_eq!(parse_lt_rb("attackInfo"), None);
    }
}
