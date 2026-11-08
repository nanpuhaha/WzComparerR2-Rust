//! `Addition` / `AdditionType` — 장비 추가 속성.
//!
//! 원본 `WzComparerR2.Common/CharaSim/Addition.cs`, `AdditionType.cs`.
//!
//! ```text
//! info/addition/
//!   hideDesc : int            ← gear 쪽에서만 사용
//!   <type>/                   ← boss, critical, elemboost, hpmpchange,
//!     con/                      mobcategory, mobdie, skill, statinc
//!       job|level|craft|weekDay
//!     <prop> : 값
//! ```
//!
//! `Props` 는 원본과 같이 **문자열→문자열**이다 (`Convert.ToString(value)`).

use std::collections::BTreeMap;

use wz_core::image::Node;
use wz_db::gear_prop::GearPropType;
use wz_db::get_mob_category_name;

use crate::chara_node::{child, get_value_i32, get_value_string, node_text};
use crate::gear_tooltip::gear_prop_line;
use crate::job_name::get_job_name;

/// `AdditionType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AdditionType {
    Skill = 1,
    MobCategory = 2,
    ElemBoost = 3,
    HpmpChange = 4,
    Critical = 5,
    MobDie = 6,
    Boss = 7,
    StatInc = 8,
}

impl AdditionType {
    /// 원본 이름 (`Enum.GetValues` 순서와 같다).
    pub const ALL: [AdditionType; 8] = [
        Self::Skill,
        Self::MobCategory,
        Self::ElemBoost,
        Self::HpmpChange,
        Self::Critical,
        Self::MobDie,
        Self::Boss,
        Self::StatInc,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Skill => "skill",
            Self::MobCategory => "mobcategory",
            Self::ElemBoost => "elemboost",
            Self::HpmpChange => "hpmpchange",
            Self::Critical => "critical",
            Self::MobDie => "mobdie",
            Self::Boss => "boss",
            Self::StatInc => "statinc",
        }
    }

    /// `type.ToString() == node.Text` — 정확 일치.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
}

/// `Addition`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Addition {
    pub addition_type: Option<AdditionType>,
    /// 원본 `ConType` (`(GearPropType)0` 은 `None`).
    pub con_type: Option<GearPropType>,
    pub con_value: Vec<i32>,
    pub props: BTreeMap<String, String>,
}

impl Addition {
    /// `Addition.CreateFromNode(node)`.
    ///
    /// 노드 이름이 `AdditionType` 이름과 정확히 일치할 때만 만든다.
    pub fn create_from_node(node: &Node) -> Option<Self> {
        let addition_type = AdditionType::from_name(node.name.as_ref())?;
        let mut addition = Addition {
            addition_type: Some(addition_type),
            ..Default::default()
        };

        for sub in node.object_children() {
            if sub.name.as_ref() == "con" {
                // 원본은 `addValueFunc` 를 con 자식 루프 **밖**에서 한 번 정하고
                // weekDay 를 만나면 바꾼다. 그래서 순서에 따라 이후 자식도
                // weekDay 파서를 쓴다 — 그대로 재현한다.
                let mut use_weekday = false;
                for con in sub.object_children() {
                    match con.name.as_ref() {
                        "job" => addition.con_type = Some(GearPropType::REQ_JOB),
                        "level" => addition.con_type = Some(GearPropType::REQ_LEVEL),
                        "craft" => addition.con_type = Some(GearPropType::REQ_CRAFT),
                        "weekDay" => {
                            addition.con_type = Some(GearPropType::REQ_WEEK_DAY);
                            use_weekday = true;
                        }
                        // 원본은 `lv` 등 알 수 없는 키에서 ConType 을 0 으로 되돌리고
                        // `continue` 한다 (값도 넣지 않는다).
                        _ => {
                            addition.con_type = None;
                            continue;
                        }
                    }

                    let values = con.object_children();
                    if values.is_empty() {
                        if use_weekday {
                            add_weekday(&mut addition.con_value, con);
                        } else {
                            addition.con_value.push(get_value_i32(Some(con), 0));
                        }
                    } else {
                        for value in values {
                            if use_weekday {
                                add_weekday(&mut addition.con_value, value);
                            } else {
                                addition.con_value.push(get_value_i32(Some(value), 0));
                            }
                        }
                    }
                }
            } else {
                // 원본 `Props.Add` 는 중복 키에서 예외다. 실데이터에는 중복이 없어
                // `insert` (마지막 값)로 둔다.
                addition
                    .props
                    .insert(sub.name.to_string(), node_text(sub).unwrap_or_default());
            }
        }

        Some(addition)
    }

    /// `Addition.GetPropString()` — 설명 문자열 (없으면 `None`).
    pub fn get_prop_string(&self) -> Option<String> {
        match self.addition_type? {
            AdditionType::Boss => {
                let mut sb = String::from("보스 공격 시, ");
                if let Some(prob) = self.props.get("prob") {
                    sb.push_str(prob);
                    sb.push_str("%의 확률로 ");
                }
                sb.push_str(self.props.get("damage")?);
                sb.push_str("%의 데미지 추가");
                Some(sb)
            }
            AdditionType::Critical => {
                let mut sb = String::new();
                if let Some(value) = self.props.get("prob") {
                    sb.push_str(&format!("크리티컬 확률 {value}%\r\n"));
                }
                if let Some(value) = self.props.get("damage") {
                    sb.push_str(&format!("크리티컬 데미지 {value}%증가\r\n"));
                }
                if sb.len() > 2 {
                    sb.truncate(sb.len() - 2);
                }
                Some(sb)
            }
            AdditionType::ElemBoost => {
                let value = self.props.get("elemVol")?;
                let mut chars = value.chars();
                let first = chars.next()?;
                let elem = match first {
                    'I' => "얼음",
                    'F' => "불",
                    'L' => "전기",
                    other => return Some(format!("{other}속성 효과 {}% 강화", chars.as_str())),
                };
                Some(format!("{elem}속성 효과 {}% 강화", chars.as_str()))
            }
            AdditionType::HpmpChange => {
                let mut sb = String::from("每10秒恢复");
                if let Some(value) = self.props.get("hpChangePerTime") {
                    sb.push_str("HP ");
                    sb.push_str(value);
                }
                Some(sb)
            }
            AdditionType::MobCategory => {
                let category = self.props.get("category")?.parse::<i32>().ok()?;
                let name = get_mob_category_name(category).unwrap_or("");
                Some(format!(
                    "{name} 몬스터 공격 시, {}% 추가 데미지",
                    self.props.get("damage")?
                ))
            }
            AdditionType::MobDie => {
                let mut sb = String::new();
                if let Some(value) = self.props.get("hpIncOnMobDie") {
                    sb.push_str(&format!("몬스터 사망 시 HP {value} 회복\n"));
                }
                if let Some(value) = self.props.get("hpIncRatioOnMobDie") {
                    sb.push_str(&format!(
                        "몬스터 사망 시 {}%의 확률로 데미지의 {value}%의 HP 회복 ( 단 최대 HP의 10%를 넘을 수 없다. )\n",
                        self.props.get("hpRatioProp")?
                    ));
                }
                if let Some(value) = self.props.get("mpIncOnMobDie") {
                    sb.push_str(&format!("몬스터 사망 시 MP {value} 회복\n"));
                }
                if let Some(value) = self.props.get("mpIncRatioOnMobDie") {
                    sb.push_str(&format!(
                        "몬스터 사망 시 {}%의 확률로 데미지의 {value}%의 MP 회복 ( 단 최대 MP의 10%를 넘을 수 없다. )\n",
                        self.props.get("hpRatioProp")?
                    ));
                }
                if !sb.is_empty() {
                    sb.push_str("일부 지역에서는 기능이 제한될 수 있다.");
                    Some(sb)
                } else {
                    None
                }
            }
            AdditionType::Skill => match self.props.get("id")?.parse::<i32>().ok()? {
                90001001 => Some("확률적으로 기절 효과 추가".to_string()),
                90001002 => Some("확률적으로 슬로우 효과 추가".to_string()),
                90001003 => Some("확률적으로 독 효과 추가".to_string()),
                90001004 => Some("확률적으로 암흑 효과 추가".to_string()),
                90001005 => Some("확률적으로 봉인 효과 추가".to_string()),
                90001006 => Some("확률적으로 결빙 효과 추가".to_string()),
                _ => None,
            },
            AdditionType::StatInc => {
                // 원본은 `Enum.Parse` (대소문자 구분) 로 키를 해석하고 값 순으로 정렬한다.
                let mut props: Vec<GearPropType> = self
                    .props
                    .keys()
                    .filter_map(|key| GearPropType::parse_exact(key))
                    .collect();
                props.sort();
                let mut sb = String::new();
                for prop in props {
                    let name = prop.name()?;
                    let value = self.props.get(name)?.parse::<i64>().ok()?;
                    if let Some(text) = gear_prop_line(name, value) {
                        if !text.is_empty() {
                            sb.push_str(&text);
                            sb.push('\n');
                        }
                    }
                }
                if sb.is_empty() {
                    None
                } else {
                    Some(sb)
                }
            }
        }
    }

    /// `Addition.GetConString()` — 발동 조건 문자열 (없으면 `None`).
    pub fn get_con_string(&self) -> Option<String> {
        let con_type = self.con_type?;
        if con_type == GearPropType::REQ_JOB {
            let names: Vec<String> = self
                .con_value
                .iter()
                .map(|id| {
                    get_job_name(*id)
                        .map(str::to_string)
                        .unwrap_or_else(|| id.to_string())
                })
                .collect();
            Some(format!("직업이 {}일 때", names.join(" 또는 ")))
        } else if con_type == GearPropType::REQ_LEVEL {
            Some(format!("레벨 {} 이상일 때", self.con_value.first()?))
        } else if con_type == GearPropType::REQ_CRAFT {
            Some(String::new())
        } else if con_type == GearPropType::REQ_WEEK_DAY {
            let names: Vec<String> = self
                .con_value
                .iter()
                .map(|day| get_week_day_string(*day))
                .collect();
            Some(format!("{}일 때", names.join(", ")))
        } else {
            None
        }
    }
}

/// `addWeekDay` — `Enum.Parse(DayOfWeek, value, true)`. 실패는 조용히 건너뛴다.
fn add_weekday(values: &mut Vec<i32>, node: &Node) {
    let Some(text) = get_value_string(Some(node)) else {
        return;
    };
    if let Some(day) = parse_day_of_week(&text) {
        values.push(day);
    }
}

/// `System.DayOfWeek` 이름 (대소문자 무시) → 0..6.
pub fn parse_day_of_week(text: &str) -> Option<i32> {
    const NAMES: [&str; 7] = [
        "sunday",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
    ];
    NAMES
        .iter()
        .position(|name| name.eq_ignore_ascii_case(text.trim()))
        .map(|index| index as i32)
}

/// `Addition.GetWeekDayString`.
pub fn get_week_day_string(week_day: i32) -> String {
    match week_day {
        0 => "일요일".to_string(),
        1 => "월요일".to_string(),
        2 => "화요일".to_string(),
        3 => "수요일".to_string(),
        4 => "목요일".to_string(),
        5 => "금요일".to_string(),
        6 => "토요일".to_string(),
        other => format!("周{other}"),
    }
}

/// `Addition.getPersonalityLevel(totalExp, out lastExp)` — 원본 private.
///
/// 현재 호출자는 없지만(원본도 주석 처리) 계산 규칙을 보존한다.
pub fn get_personality_level(total_exp: i32) -> (i32, i32) {
    let mut total_exp = total_exp;
    let mut cur_exp = 0i32;
    let mut level = 0i32;
    loop {
        cur_exp = if level == 0 {
            20
        } else if level < 10 {
            (f64::from(cur_exp) * 1.3).round() as i32
        } else if level < 20 {
            (f64::from(cur_exp) * 1.1).round() as i32
        } else if level < 30 {
            (f64::from(cur_exp) * 1.03).round() as i32
        } else if level < 70 {
            (f64::from(cur_exp) * 1.015).round() as i32
        } else if level < 100 {
            (f64::from(cur_exp) * 1.003).round() as i32
        } else {
            return (100, 0);
        };
        if total_exp - cur_exp <= 0 {
            return (level, total_exp);
        }
        total_exp -= cur_exp;
        level += 1;
    }
}

/// `info/addition` 노드 전체. `hideDesc` 는 별도 플래그다.
pub fn parse_addition_node(addition_node: &Node) -> (bool, Vec<Addition>) {
    let mut hide_desc = false;
    let mut additions = Vec::new();
    for sub in addition_node.object_children() {
        if sub.name.as_ref() == "hideDesc" {
            hide_desc = true;
        } else if let Some(addition) = Addition::create_from_node(sub) {
            additions.push(addition);
        }
    }
    (hide_desc, additions)
}

/// `Gear.cs` 의 `Additions.Sort((a, b) => (int)a.Type - (int)b.Type)`.
///
/// 정렬은 `Addition.CreateFromNode` 가 아니라 **Gear 조립부**의 책임이라
/// 파서와 분리한다 (`Item.cs` 는 정렬하지 않는다).
pub fn sort_additions(additions: &mut [Addition]) {
    additions.sort_by_key(|a| a.addition_type.map(|t| t as i32).unwrap_or(0));
}

/// `info` 노드에서 `addition` 을 찾아 파싱한다.
pub fn parse_additions_from_info(info_node: &Node) -> Option<(bool, Vec<Addition>)> {
    child(info_node, "addition").map(parse_addition_node)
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

    fn text(name: &str, value: &str) -> Node {
        leaf(name, ImageValue::Str(value.into()))
    }

    #[test]
    fn con_uses_last_known_type_and_weekday_parser() {
        let node = parent(
            "statinc",
            vec![
                int("incSTR", 5),
                int("incDEX", 3),
                int("incPAD", 2),
                parent(
                    "con",
                    vec![parent(
                        "weekDay",
                        vec![text("0", "saturday"), text("1", "sunday")],
                    )],
                ),
            ],
        );
        let addition = Addition::create_from_node(&node).unwrap();
        assert_eq!(addition.addition_type, Some(AdditionType::StatInc));
        assert_eq!(addition.con_type, Some(GearPropType::REQ_WEEK_DAY));
        assert_eq!(addition.con_value, vec![6, 0]);
        assert_eq!(
            addition.get_con_string().as_deref(),
            Some("토요일, 일요일일 때")
        );
        // 값 순 정렬: incDEX(5) → incPAD(23) → incSTR(3)? 값 순서는 3,5,23.
        assert_eq!(
            addition.get_prop_string().as_deref(),
            Some("STR : +5\nDEX : +3\n공격력 : +2\n")
        );
    }

    #[test]
    fn unknown_con_key_clears_type_and_adds_nothing() {
        let node = parent("skill", vec![parent("con", vec![int("lv", 30)])]);
        let addition = Addition::create_from_node(&node).unwrap();
        assert_eq!(addition.con_type, None);
        assert!(addition.con_value.is_empty());
        assert_eq!(addition.get_con_string(), None);
    }

    #[test]
    fn boss_and_critical_texts_match_original() {
        let boss = Addition::create_from_node(&parent(
            "boss",
            vec![text("prob", "50"), text("damage", "10")],
        ))
        .unwrap();
        assert_eq!(
            boss.get_prop_string().as_deref(),
            Some("보스 공격 시, 50%의 확률로 10%의 데미지 추가")
        );

        let critical = Addition::create_from_node(&parent(
            "critical",
            vec![text("prob", "5"), text("damage", "20")],
        ))
        .unwrap();
        assert_eq!(
            critical.get_prop_string().as_deref(),
            Some("크리티컬 확률 5%\r\n크리티컬 데미지 20%증가")
        );
    }

    #[test]
    fn mobdie_joins_lines_with_lf() {
        let addition = Addition::create_from_node(&parent(
            "mobdie",
            vec![
                text("hpIncOnMobDie", "10"),
                text("hpRatioProp", "20"),
                text("hpIncRatioOnMobDie", "5"),
            ],
        ))
        .unwrap();
        assert_eq!(
            addition.get_prop_string().as_deref(),
            Some(
                "몬스터 사망 시 HP 10 회복\n몬스터 사망 시 20%의 확률로 데미지의 5%의 HP 회복 ( 단 최대 HP의 10%를 넘을 수 없다. )\n일부 지역에서는 기능이 제한될 수 있다."
            )
        );
    }
}
