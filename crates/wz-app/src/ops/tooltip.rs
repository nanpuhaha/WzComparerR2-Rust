//! `item.tooltip` — 아이템 툴팁 문자열(이름·설명·속성 태그, `ItemTooltipRender2`)(#64).

use serde::{Deserialize, Serialize};

use super::string::string_table;
use crate::workspace::{self, Located, Workspace};
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

fn default_strings() -> String {
    "String".to_owned()
}

/// `item.tooltip` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemTooltipInput {
    /// 데이터 루트 폴더.
    pub root: String,
    /// 아이템 노드의 가상 경로(`Item/Consume/0200.img/02000000`).
    pub path: String,
    /// `String` 이미지들이 있는 가상 경로(기본 `String`).
    #[serde(default = "default_strings")]
    pub strings: String,
}

/// `item.tooltip` 출력(`wz item-tooltip --json` 과 같다).
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ItemTooltipOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 아이템 ID(노드 이름 그대로, `02000000`).
    pub id: String,
    /// 이름(`String` 에 없으면 빈 문자열).
    pub name: String,
    /// 설명.
    pub desc: String,
    /// 자동 설명(`autodesc`).
    pub auto_desc: String,
    /// 속성 태그(거래 불가·교환 가능 …), 원본과 같은 순서.
    pub attributes: Vec<String>,
}

/// `item.tooltip`: 아이템 노드의 툴팁 문자열.
#[derive(Debug)]
pub struct ItemTooltip;

impl Operation for ItemTooltip {
    const NAME: &'static str = "item.tooltip";
    type Input = ItemTooltipInput;
    type Output = ItemTooltipOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary:
                "아이템 툴팁 문자열(이름·설명·자동 설명·속성 태그). String 이미지와 함께 읽는다",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ItemTooltipInput,
        cx: &OpContext,
    ) -> Result<ItemTooltipOutput, AppError> {
        let ws = Workspace::open(input.root.as_ref())?;
        let segments = workspace::split_path(&input.path)?;
        let id = segments.last().copied().unwrap_or("").to_owned();
        let Located::Node { node, .. } = ws.resolve(engine, &input.path, cx)? else {
            return Err(AppError::invalid_input(format!(
                "아이템 노드(`<이미지>.img/<ID>`) 경로가 아니다: {}",
                input.path
            )));
        };
        let linker = string_table(engine, &ws, &input.strings, cx)?;
        cx.check_cancelled()?;
        let view = wz_db::build_item_tooltip(&node, &id, &linker).ok_or_else(|| {
            AppError::invalid_input(format!("노드 이름이 아이템 ID 가 아니다: {id}"))
        })?;
        Ok(ItemTooltipOutput {
            path: segments.join("/"),
            id: view.id,
            name: view.name,
            desc: view.desc,
            auto_desc: view.auto_desc,
            attributes: view.attributes,
        })
    }
}
