//! `RecipeTooltipRender.cs` 의 **텍스트 블록**만 옮긴 것.
//!
//! 원본 `RenderRecipe` 는 GDI 로 다음 문자열을 그린다.
//!
//! ```text
//! 제작아이템 - <MainTargetItemID 의 이름 또는 ID>
//! 제작결과
//!   <target name 또는 ID> x <count>            <probWeight>%
//! 제작재료
//!   <recipe name 또는 ID> x <count>
//! ```
//!
//! - 제목은 `MainTargetItemID != 0` 일 때만 `" - ..."` 가 붙는다.
//! - 이름 조회는 `GetSRByItemID`: `itemID / 1000000 == 1` 이면 `StringEqp`,
//!   2~5 면 `StringItem`, 그 외는 **조회하지 않는다** (`null` → ID 문자열).
//! - `probWeight` 는 정수 + `%`.
//! - `ShowObjectID` 는 `RecipeID.ToString("d8")` 를 좌상단에 그리지만 이는
//!   텍스트 블록이 아니라 별도 오버레이다. 여기서는 [`recipe_object_id`] 로
//!   같은 문자열만 제공한다.
//!
//! GDI 색/폰트/정렬/배경은 옮기지 않았다.

use wz_db::linker::StringLinker;

use crate::recipe::{Recipe, RecipeItemInfo};

/// 한 줄 + 오른쪽 정렬 확률 문자열.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeTooltipLine {
    pub text: String,
    /// `"<probWeight>%"`.
    pub prob: String,
}

/// `RecipeTooltipRender` 의 텍스트.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeTooltip {
    pub title: String,
    pub target_label: String,
    pub target_lines: Vec<RecipeTooltipLine>,
    pub material_label: String,
    pub material_lines: Vec<String>,
}

/// `GetSRByItemID` — 장비(1xxxxxx)는 `StringEqp`, 소비/설치/기타/캐시
/// (2~5xxxxxx)는 `StringItem`, 나머지는 조회하지 않는다.
pub fn item_name(linker: Option<&StringLinker>, item_id: i32) -> Option<String> {
    let linker = linker?;
    let class = item_id / 1_000_000;
    let result = if class == 1 {
        linker.string_eqp.get(&item_id)
    } else if (2..=5).contains(&class) {
        linker.string_item.get(&item_id)
    } else {
        None
    };
    result.map(|entry| entry.name.clone())
}

/// `Recipe.RecipeID.ToString("d8")`.
pub fn recipe_object_id(recipe: &Recipe) -> String {
    format!("{:08}", recipe.recipe_id)
}

/// `RecipeTooltipRender` 텍스트 — 이름 조회는 [`StringLinker`].
pub fn recipe_tooltip_with_linker(recipe: &Recipe, linker: Option<&StringLinker>) -> RecipeTooltip {
    recipe_tooltip_with(recipe, &|id| item_name(linker, id))
}

/// `RecipeTooltipRender` 텍스트 — 이름 조회를 클로저로 주입한다.
pub fn recipe_tooltip_with(
    recipe: &Recipe,
    item_name: &dyn Fn(i32) -> Option<String>,
) -> RecipeTooltip {
    let mut title = String::from("제작아이템");
    let main_target = recipe.main_target_item_id();
    if main_target != 0 {
        title.push_str(" - ");
        match item_name(main_target) {
            Some(name) => title.push_str(&name),
            None => title.push_str(&main_target.to_string()),
        }
    }

    let target_lines = recipe
        .target_items
        .iter()
        .map(|item| RecipeTooltipLine {
            text: item_line(item, item_name),
            prob: format!("{}%", item.prob_weight),
        })
        .collect();

    let material_lines = recipe
        .recipe_items
        .iter()
        .map(|item| item_line(item, item_name))
        .collect();

    RecipeTooltip {
        title,
        target_label: "제작결과".to_string(),
        target_lines,
        material_label: "제작재료".to_string(),
        material_lines,
    }
}

fn item_line(item: &RecipeItemInfo, item_name: &dyn Fn(i32) -> Option<String>) -> String {
    let name = item_name(item.item_id).unwrap_or_else(|| item.item_id.to_string());
    format!("{} x {}", name, item.count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{RecipeItemInfo, RecipePropType};

    fn recipe() -> Recipe {
        Recipe {
            recipe_id: 92_030_000,
            target_items: vec![
                RecipeItemInfo {
                    item_id: 1_302_000,
                    count: 1,
                    prob_weight: 100,
                },
                RecipeItemInfo {
                    item_id: 40_000_000,
                    count: 2,
                    prob_weight: 0,
                },
            ],
            recipe_items: vec![RecipeItemInfo {
                item_id: 4_000_000,
                count: 3,
                prob_weight: 0,
            }],
            props: [(RecipePropType::ReqSkillLevel, 1)].into_iter().collect(),
        }
    }

    #[test]
    fn item_name_only_uses_eqp_and_item_ranges() {
        let mut linker = StringLinker::default();
        let eqp = wz_db::linker::StringResult {
            name: "검".to_string(),
            ..Default::default()
        };
        linker.string_eqp.insert(1_302_000, eqp);
        let item = wz_db::linker::StringResult {
            name: "물약".to_string(),
            ..Default::default()
        };
        linker.string_item.insert(4_000_000, item);

        assert_eq!(item_name(Some(&linker), 1_302_000).as_deref(), Some("검"));
        assert_eq!(item_name(Some(&linker), 4_000_000).as_deref(), Some("물약"));
        assert_eq!(item_name(Some(&linker), 40_000_000), None);
        assert_eq!(item_name(None, 1_302_000), None);
    }

    #[test]
    fn title_and_lines_match_renderer_text() {
        let mut linker = StringLinker::default();
        let eqp = wz_db::linker::StringResult {
            name: "검".to_string(),
            ..Default::default()
        };
        linker.string_eqp.insert(1_302_000, eqp);
        let item = wz_db::linker::StringResult {
            name: "물약".to_string(),
            ..Default::default()
        };
        linker.string_item.insert(4_000_000, item);

        let tooltip = recipe_tooltip_with_linker(&recipe(), Some(&linker));
        assert_eq!(tooltip.title, "제작아이템 - 검");
        assert_eq!(tooltip.target_label, "제작결과");
        assert_eq!(tooltip.material_label, "제작재료");
        assert_eq!(tooltip.target_lines[0].text, "검 x 1");
        assert_eq!(tooltip.target_lines[0].prob, "100%");
        assert_eq!(tooltip.target_lines[1].text, "40000000 x 2");
        assert_eq!(tooltip.material_lines, vec!["물약 x 3"]);
        assert_eq!(recipe_object_id(&recipe()), "92030000");
    }

    #[test]
    fn missing_linker_falls_back_to_ids() {
        let tooltip = recipe_tooltip_with_linker(&recipe(), None);
        assert_eq!(tooltip.title, "제작아이템 - 1302000");
        assert_eq!(tooltip.target_lines[0].text, "1302000 x 1");
    }
}
