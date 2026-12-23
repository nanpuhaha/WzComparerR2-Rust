//! EasyComparer 보고서의 툴팁 ID 모으기 입력·출력(#174). `archive.easy_compare`·`unity.easy_compare`
//! 가 함께 쓴다. 모으는 일은 `wz_diff::TooltipCollector`(원본 `GetSkillID` … `GetAchvID`)가 한다.

use std::collections::BTreeMap;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use wz_diff::{TooltipIds, TooltipKinds};

/// 모을 툴팁 종류(원본 비교 창의 "툴팁 출력" 선택).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TooltipKindName {
    /// 아래 모두.
    All,
    Skill,
    Item,
    Gear,
    Map,
    Mob,
    Npc,
    Quest,
    Achievement,
}

impl TooltipKindName {
    /// 직렬화 이름(`skill`·`gear` …). CLI 출력도 이 이름을 쓴다.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Skill => "skill",
            Self::Item => "item",
            Self::Gear => "gear",
            Self::Map => "map",
            Self::Mob => "mob",
            Self::Npc => "npc",
            Self::Quest => "quest",
            Self::Achievement => "achievement",
        }
    }
}

impl FromStr for TooltipKindName {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "all" => Self::All,
            "skill" => Self::Skill,
            "item" => Self::Item,
            "gear" => Self::Gear,
            "map" => Self::Map,
            "mob" => Self::Mob,
            "npc" => Self::Npc,
            "quest" => Self::Quest,
            "achievement" => Self::Achievement,
            other => {
                return Err(format!(
                "툴팁 종류가 아니다: {other} (all·skill·item·gear·map·mob·npc·quest·achievement)"
            ))
            }
        })
    }
}

/// 이름 목록을 종류 선택으로.
#[must_use]
pub fn tooltip_kinds(names: &[TooltipKindName]) -> TooltipKinds {
    let mut k = TooltipKinds::default();
    for name in names {
        match name {
            TooltipKindName::All => k = TooltipKinds::ALL,
            TooltipKindName::Skill => k.skill = true,
            TooltipKindName::Item => k.item = true,
            TooltipKindName::Gear => k.gear = true,
            TooltipKindName::Map => k.map = true,
            TooltipKindName::Mob => k.mob = true,
            TooltipKindName::Npc => k.npc = true,
            TooltipKindName::Quest => k.quest = true,
            TooltipKindName::Achievement => k.achievement = true,
        }
    }
    k
}

/// 모은 툴팁 ID(처음 본 순서). 원본은 이 ID 의 새·옛 툴팁 그림을 `<종류> 툴팁/` 에 저장한다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct EasyTooltipIds {
    pub skill: Vec<i32>,
    pub item: Vec<i32>,
    pub gear: Vec<i32>,
    pub map: Vec<i32>,
    pub mob: Vec<i32>,
    pub npc: Vec<i32>,
    pub quest: Vec<i32>,
    pub achievement: Vec<i32>,
    /// 스킬마다 바뀐 꼬리표(`common` 아래 이름, `attackInfo/…`, 동작 이름). 빈 것은 뺀다.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skill_tags: BTreeMap<i32, Vec<String>>,
    /// 몬스터마다 바뀐 `info` 아래 이름. 빈 것은 뺀다.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mob_tags: BTreeMap<i32, Vec<String>>,
    /// 딜레이가 바뀐 `Character/00002000.img` 동작. 원본은 저장할 때 이 동작을 쓰는 스킬을 더한다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_actions: Vec<String>,
}

impl From<TooltipIds> for EasyTooltipIds {
    fn from(ids: TooltipIds) -> Self {
        let tags = |map: BTreeMap<i32, std::collections::BTreeSet<String>>| {
            map.into_iter()
                .filter(|(_, set)| !set.is_empty())
                .map(|(id, set)| (id, set.into_iter().collect()))
                .collect()
        };
        Self {
            skill: ids.skill.ids().to_vec(),
            item: ids.item.ids().to_vec(),
            gear: ids.gear.ids().to_vec(),
            map: ids.map.ids().to_vec(),
            mob: ids.mob.ids().to_vec(),
            npc: ids.npc.ids().to_vec(),
            quest: ids.quest.ids().to_vec(),
            achievement: ids.achievement.ids().to_vec(),
            skill_tags: tags(ids.skill_tags),
            mob_tags: tags(ids.mob_tags),
            changed_actions: ids.changed_actions.into_iter().collect(),
        }
    }
}

impl EasyTooltipIds {
    /// 한 줄 요약(`스킬 3 · 몬스터 1`). 없으면 빈 문자열.
    #[must_use]
    pub fn summary(&self) -> String {
        [
            ("스킬", self.skill.len()),
            ("아이템", self.item.len()),
            ("장비", self.gear.len()),
            ("맵", self.map.len()),
            ("몬스터", self.mob.len()),
            ("NPC", self.npc.len()),
            ("퀘스트", self.quest.len()),
            ("업적", self.achievement.len()),
            ("바뀐 동작", self.changed_actions.len()),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(name, n)| format!("{name} {n}"))
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::{EasyTooltipIds, TooltipKindName};

    /// `as_str` 는 직렬화 이름·`FromStr` 이 받는 이름과 같다.
    #[test]
    fn kind_names_match_the_serialized_names() {
        for kind in [
            TooltipKindName::All,
            TooltipKindName::Skill,
            TooltipKindName::Item,
            TooltipKindName::Gear,
            TooltipKindName::Map,
            TooltipKindName::Mob,
            TooltipKindName::Npc,
            TooltipKindName::Quest,
            TooltipKindName::Achievement,
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
            assert_eq!(kind.as_str().parse::<TooltipKindName>().unwrap(), kind);
        }
    }

    /// 빈 꼬리표·동작은 응답에서 빠지므로 출력 스키마도 그 셋을 필수로 두지 않는다. 빈 응답이
    /// 스키마의 필수 필드를 모두 담는지 본다.
    #[test]
    fn empty_fields_left_out_of_the_response_are_optional_in_the_schema() {
        let schema = schemars::schema_for!(EasyTooltipIds).to_value();
        let mut required: Vec<&str> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        required.sort_unstable();
        assert_eq!(
            required,
            [
                "achievement",
                "gear",
                "item",
                "map",
                "mob",
                "npc",
                "quest",
                "skill"
            ]
        );
        let response = serde_json::to_value(EasyTooltipIds::default()).unwrap();
        for field in required {
            assert!(response.get(field).is_some(), "{field}");
        }
    }
}
