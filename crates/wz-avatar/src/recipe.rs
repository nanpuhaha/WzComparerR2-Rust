//! `Recipe` — CharaSim 제작 레시피 모델
//! (`WzComparerR2.Common/CharaSim/Recipe.cs`).
//!
//! 이 클라이언트에는 `Skill/Recipe_*.img` 가 0건이라 실데이터 검증은 불가능하다.
//! 모델과 파싱 규칙은 합성 fixture 로 C# 과 전 필드 대조한다
//! (`docs/data-availability.md`).
//!
//! # `CreateFromNode`
//!
//! 1. 노드 텍스트 `Int32.TryParse` → `RecipeID` (실패 시 `None`)
//! 2. `target/0..` — item/count/probWeight
//! 3. `recipe/0..` — item/count
//! 4. 그 외 자식 이름이 `RecipePropType` 이면 `Convert.ToInt32(Value)`

use wz_core::image::{ImageValue, Node};

use crate::chara_node::{child, get_value_i32};

/// `RecipePropType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i32)]
pub enum RecipePropType {
    ReqSkillLevel = 1,
    ReqSkillProficiency = 2,
    CoolTimeSec = 3,
    IntFatigability = 4,
    IncSkillMasterProficiency = 5,
    ProbMod = 6,
}

impl RecipePropType {
    /// `Enum.TryParse<RecipePropType>(text)`.
    ///
    /// C# 은 기본적으로 **대소문자 구분**이고, 숫자 문자열도 받는다.
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "reqSkillLevel" | "1" => Self::ReqSkillLevel,
            "reqSkillProficiency" | "2" => Self::ReqSkillProficiency,
            "coolTimeSec" | "3" => Self::CoolTimeSec,
            "intFatigability" | "4" => Self::IntFatigability,
            "incSkillMasterProficiency" | "5" => Self::IncSkillMasterProficiency,
            "probMod" | "6" => Self::ProbMod,
            _ => return None,
        })
    }

    pub fn code(self) -> i32 {
        self as i32
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ReqSkillLevel => "reqSkillLevel",
            Self::ReqSkillProficiency => "reqSkillProficiency",
            Self::CoolTimeSec => "coolTimeSec",
            Self::IntFatigability => "intFatigability",
            Self::IncSkillMasterProficiency => "incSkillMasterProficiency",
            Self::ProbMod => "probMod",
        }
    }
}

/// `RecipeItemInfo`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecipeItemInfo {
    pub item_id: i32,
    pub count: i32,
    pub prob_weight: i32,
}

/// `Recipe` — CharaSim 제작 레시피.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipe {
    pub recipe_id: i32,
    pub target_items: Vec<RecipeItemInfo>,
    pub recipe_items: Vec<RecipeItemInfo>,
    pub props: std::collections::BTreeMap<RecipePropType, i32>,
}

impl Recipe {
    /// `MainTargetItemID`.
    pub fn main_target_item_id(&self) -> i32 {
        self.target_items.first().map_or(0, |item| item.item_id)
    }

    /// `Recipe.CreateFromNode(node)`.
    pub fn create_from_node(node: &Node) -> Option<Self> {
        let recipe_id = node.name.trim().parse::<i32>().ok()?;
        let mut recipe = Recipe {
            recipe_id,
            ..Recipe::default()
        };

        for sub in node.object_children() {
            match sub.name.as_ref() {
                "target" => {
                    let mut index = 0;
                    while let Some(item) = child(sub, &index.to_string()) {
                        let mut info = RecipeItemInfo::default();
                        for prop in item.object_children() {
                            match prop.name.as_ref() {
                                "item" => info.item_id = get_value_i32(Some(prop), 0),
                                "count" => info.count = get_value_i32(Some(prop), 0),
                                "probWeight" => info.prob_weight = get_value_i32(Some(prop), 0),
                                _ => {}
                            }
                        }
                        recipe.target_items.push(info);
                        index += 1;
                    }
                }
                "recipe" => {
                    let mut index = 0;
                    while let Some(item) = child(sub, &index.to_string()) {
                        let mut info = RecipeItemInfo::default();
                        for prop in item.object_children() {
                            match prop.name.as_ref() {
                                "item" => info.item_id = get_value_i32(Some(prop), 0),
                                "count" => info.count = get_value_i32(Some(prop), 0),
                                _ => {}
                            }
                        }
                        recipe.recipe_items.push(info);
                        index += 1;
                    }
                }
                name => {
                    if let Some(prop_type) = RecipePropType::parse(name) {
                        // 원본 `try { Props.Add(type, Convert.ToInt32(Value)) }
                        // finally {}` — 변환 불가는 예외로 끝난다.
                        if let Some(value) = convert_i32(sub) {
                            recipe.props.insert(prop_type, value);
                        }
                    }
                }
            }
        }

        Some(recipe)
    }
}

/// `Convert.ToInt32(value)` — 변환 불가면 `None`.
fn convert_i32(node: &Node) -> Option<i32> {
    match &node.value {
        None | Some(ImageValue::Null) => Some(0),
        Some(ImageValue::Property(_)) => None,
        Some(ImageValue::Int(value)) => Some(*value),
        Some(ImageValue::Short(value)) => Some(i32::from(*value)),
        Some(ImageValue::Uint(value)) => Some(*value as i32),
        Some(ImageValue::Long(value)) => Some(i32::try_from(*value).ok()?),
        Some(ImageValue::Float(_)) | Some(ImageValue::Double(_)) => {
            Some(crate::chara_node::get_value_i32(Some(node), 0))
        }
        Some(ImageValue::Str(text)) | Some(ImageValue::Uol(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

/// `Recipe` 를 JSON 으로 — CLI(`wz recipe-model`)와 파리티 테스트 공용.
pub fn recipe_model_json(recipe: &Recipe) -> serde_json::Value {
    serde_json::json!({
        "id": recipe.recipe_id,
        "main_target_item_id": recipe.main_target_item_id(),
        "target_items": recipe.target_items.iter()
            .map(|item| item_json(item, true))
            .collect::<Vec<_>>(),
        "recipe_items": recipe.recipe_items.iter()
            .map(|item| item_json(item, false))
            .collect::<Vec<_>>(),
        "props": recipe.props.iter().map(|(prop, value)| serde_json::json!({
            "value": prop.code(),
            "name": prop.name(),
            "v": value,
        })).collect::<Vec<_>>(),
    })
}

fn item_json(item: &RecipeItemInfo, with_weight: bool) -> serde_json::Value {
    if with_weight {
        serde_json::json!({
            "item": item.item_id,
            "count": item.count,
            "prob_weight": item.prob_weight,
        })
    } else {
        serde_json::json!({
            "item": item.item_id,
            "count": item.count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn create_reads_targets_recipe_and_props() {
        let root = parent(
            "92030000",
            vec![
                parent(
                    "target",
                    vec![
                        parent(
                            "0",
                            vec![
                                int("item", 1302000),
                                int("count", 1),
                                int("probWeight", 100),
                            ],
                        ),
                        parent("1", vec![int("item", 1302001), int("count", 2)]),
                    ],
                ),
                parent(
                    "recipe",
                    vec![parent("0", vec![int("item", 4000000), int("count", 10)])],
                ),
                int("reqSkillLevel", 1),
                int("coolTimeSec", 30),
                int("probMod", -5),
                int("notAProp", 1),
            ],
        );
        let recipe = Recipe::create_from_node(&root).expect("레시피");
        assert_eq!(recipe.recipe_id, 92_030_000);
        assert_eq!(recipe.main_target_item_id(), 1_302_000);
        assert_eq!(recipe.target_items.len(), 2);
        assert_eq!(recipe.target_items[1].prob_weight, 0);
        assert_eq!(recipe.recipe_items[0].item_id, 4_000_000);
        assert_eq!(recipe.recipe_items[0].count, 10);
        assert_eq!(recipe.props.get(&RecipePropType::ReqSkillLevel), Some(&1));
        assert_eq!(recipe.props.get(&RecipePropType::CoolTimeSec), Some(&30));
        assert_eq!(recipe.props.get(&RecipePropType::ProbMod), Some(&-5));
        assert_eq!(recipe.props.len(), 3);
    }

    #[test]
    fn prop_type_parse_is_case_sensitive_and_accepts_numbers() {
        assert_eq!(
            RecipePropType::parse("reqSkillLevel"),
            Some(RecipePropType::ReqSkillLevel)
        );
        assert_eq!(RecipePropType::parse("6"), Some(RecipePropType::ProbMod));
        assert_eq!(RecipePropType::parse("ReqSkillLevel"), None);
        assert_eq!(RecipePropType::parse("7"), None);
        assert_eq!(RecipePropType::parse("unknown"), None);
    }

    #[test]
    fn numeric_name_only() {
        let root = parent("recipe", vec![int("reqSkillLevel", 1)]);
        assert!(Recipe::create_from_node(&root).is_none());
        assert!(Recipe::create_from_node(&parent("123abc", vec![])).is_none());
    }

    #[test]
    fn empty_recipe_has_zero_main_target() {
        let recipe = Recipe::create_from_node(&parent("1", vec![])).expect("레시피");
        assert_eq!(recipe.main_target_item_id(), 0);
        assert!(recipe.target_items.is_empty());
        assert!(recipe.recipe_items.is_empty());
        assert!(recipe.props.is_empty());
    }
}
