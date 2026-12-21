//! 렌더 연산(#97). `item.tooltip_image` 는 CPU 합성(`wz_avatar::render_item_tooltip`)이라 GPU
//! 없이 돈다.

use std::path::Path;

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node};
use wz_db::StringLinker;

use super::canvas::{CanvasPixels, PngImage};
use super::string::string_table;
use crate::workspace::{self, Located, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces,
};

fn default_strings() -> String {
    "String".to_owned()
}

/// `item.tooltip_image` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemTooltipImageInput {
    /// 데이터 루트 폴더. 게임 폰트(`Etc/*.wz` 의 `Font.img/NotoSansMP-Medium`)도 여기서 읽는다.
    pub root: String,
    /// 아이템 노드의 가상 경로(`Item/Consume/0200.img/02000000`).
    pub path: String,
    /// `String` 이미지들이 있는 가상 경로(기본 `String`).
    #[serde(default = "default_strings")]
    pub strings: String,
}

/// 툴팁 이미지에 그린 문자열(원본 `ItemTooltipRender2` 의 부분별).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ItemTooltipText {
    /// 제목(이름. 313xxxx·501xxxx 는 ` (OFF)` 가 붙고, `String` 에 없으면 `(null)`).
    pub title: String,
    /// 설명(`desc` 의 `#t<ID>#` 를 이름으로 바꾸고 `autodesc` 를 이어 붙인 것, 서식 토큰 포함).
    pub desc: String,
    /// 제목 아래 속성 태그(`GetItemAttributeString`).
    pub top_attributes: Vec<String>,
    /// 설명 아래 줄(교환 가능·포인트·캐시 안내·정액제·펫 주문서).
    pub bottom_attributes: Vec<String>,
    /// 사용 기간 줄(`consumableFrom`·`endUseDate`).
    pub expire_lines: Vec<String>,
    /// 생명의 물 줄(`noRevive`).
    pub no_revive_lines: Vec<String>,
}

/// `item.tooltip_image` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ItemTooltipImageOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 아이템 ID(노드 이름 그대로).
    pub id: String,
    /// 너비(픽셀).
    pub width: u32,
    /// 높이(픽셀).
    pub height: u32,
    /// 그린 문자열.
    pub text: ItemTooltipText,
    /// PNG. 작으면 응답 안에, 크면 산출물 디렉터리의 파일로.
    pub png: Artifact,
}

/// `item.tooltip_image`: 아이템 툴팁을 PNG 로 그린다.
#[derive(Debug)]
pub struct ItemTooltipImage;

impl Operation for ItemTooltipImage {
    const NAME: &'static str = "item.tooltip_image";
    type Input = ItemTooltipImageInput;
    type Output = ItemTooltipImageOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "아이템 툴팁 이미지(PNG). 이름·속성·설명·기간·아이콘을 게임 폰트로 그린다(GPU 불필요)",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ItemTooltipImageInput,
        cx: &OpContext,
    ) -> Result<ItemTooltipImageOutput, AppError> {
        let rendered =
            item_tooltip_image(engine, input.root.as_ref(), &input.path, &input.strings, cx)?;
        let png = cx
            .artifacts()
            .store(&rendered.image.bytes, "image/png", "png")?;
        Ok(ItemTooltipImageOutput {
            path: rendered.path,
            id: rendered.id,
            width: rendered.image.width,
            height: rendered.image.height,
            text: rendered.text,
            png,
        })
    }
}

/// [`item_tooltip_image`] 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedItemTooltip {
    /// 정규화된 경로.
    pub path: String,
    /// 아이템 ID(노드 이름 그대로).
    pub id: String,
    /// 그린 문자열.
    pub text: ItemTooltipText,
    /// PNG.
    pub image: PngImage,
}

/// 아이템 노드의 툴팁 이미지. `wz item-tooltip-image` 와 `item.tooltip_image` 가 쓴다.
///
/// 아이콘은 `info/icon`(없으면 `info/iconRaw`)을 캔버스 링크를 따라 푼다.
///
/// # Errors
///
/// 경로가 아이템 노드가 아니면 `invalid_input`, `String` 이나 게임 폰트가 없으면 `not_found`,
/// 취소되면 `cancelled`.
pub fn item_tooltip_image(
    engine: &Engine,
    root: &Path,
    path: &str,
    strings: &str,
    cx: &OpContext,
) -> Result<RenderedItemTooltip, AppError> {
    let ws = Workspace::open(root)?;
    let segments = workspace::split_path(path)?;
    let id_text = segments.last().copied().unwrap_or("").to_owned();
    let not_item = || {
        AppError::invalid_input(format!(
            "아이템 노드(`<이미지>.img/<ID>`) 경로가 아니다: {path}"
        ))
    };
    let Located::Node { image, node } = ws.resolve(engine, path, cx)? else {
        return Err(not_item());
    };
    let id: i32 = id_text.parse().map_err(|_| not_item())?;
    let linker = string_table(engine, &ws, strings, cx)?;
    cx.check_cancelled()?;

    let text = item_tooltip_text(&node, id, &linker);
    let icon = match icon_canvas(&node) {
        Some((canvas, png)) => {
            let (w, h, rgba) =
                CanvasPixels::for_image(engine, &image, Some(ws.root()), cx).decode(canvas, png)?;
            let origin = match wz_image::node_property(canvas, "origin") {
                Some(ImageValue::Vector(v)) => (v.x, v.y),
                _ => (0, 0),
            };
            Some(((w, h, rgba), origin))
        }
        None => None,
    };
    cx.check_cancelled()?;
    let (icon, origin) = match icon {
        Some((pixels, origin)) => (Some(pixels), origin),
        None => (None, (0, 0)),
    };
    let spec = wz_avatar::ItemTooltipSpec {
        title: &text.title,
        desc: &text.desc,
        top_attributes: &text.top_attributes,
        bottom_attributes: &text.bottom_attributes,
        expire_lines: &text.expire_lines,
        no_revive_lines: &text.no_revive_lines,
        icon,
        origin,
    };
    let (width, height, rgba) =
        wz_avatar::render_item_tooltip(ws.root(), &spec).ok_or_else(|| {
            AppError::not_found(
            "게임 폰트(`Etc/*.wz` 의 `Font.img/NotoSansMP-Medium`)를 데이터 루트에서 찾지 못했다",
        )
        })?;
    cx.check_cancelled()?;
    Ok(RenderedItemTooltip {
        path: segments.join("/"),
        id: id_text,
        text,
        image: PngImage {
            width,
            height,
            bytes: wz_image::encode_png_rgba8(width, height, &rgba),
        },
    })
}

/// 원본 `ItemTooltipRender2.RenderItem` 이 그리는 문자열을 부분별로 모은다.
#[must_use]
pub fn item_tooltip_text(item: &Node, id: i32, linker: &StringLinker) -> ItemTooltipText {
    let sr = linker.string_item.get(&id);
    let mut title = sr.map_or_else(
        || "(null)".to_owned(),
        |sr| sr.name.replace(['\r', '\n'], ""),
    );
    if matches!(id / 10000, 313 | 501) {
        title.push_str(" (OFF)");
    }

    let name_of = |link: i32| {
        linker
            .string_item
            .get(&link)
            .or_else(|| linker.string_eqp.get(&link))
            .map(|sr| sr.name.clone())
    };
    let mut desc =
        wz_db::replace_desc_tags(sr.and_then(|sr| sr.desc.as_deref()).unwrap_or(""), &name_of);
    if let Some(auto) = sr
        .and_then(|sr| sr.auto_desc.as_deref())
        .filter(|s| !s.is_empty())
    {
        if !desc.is_empty() {
            desc.push_str("\\n");
        }
        desc.push_str(auto);
    }

    let props = wz_db::item_int_props(item);
    let info = item
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "info");
    let info_text = |key: &str| {
        info.and_then(|info| {
            info.object_children()
                .iter()
                .find(|c| c.name.as_ref() == key)
                .and_then(|c| match &c.value {
                    Some(ImageValue::Str(s) | ImageValue::Uol(s)) => Some(s.to_string()),
                    _ => None,
                })
        })
    };

    let mut bottom = Vec::new();
    bottom.extend(wz_db::trade_available_line(&props));
    bottom.extend(wz_db::point_cost_line(
        props.get("pointCost").copied().unwrap_or(0),
    ));
    let no_revive_line = "#c생명의 물을 사용할 수 없습니다.#";
    bottom.extend(
        wz_db::cash_tag_lines(id, &props)
            .into_iter()
            .filter(|line| line != no_revive_line),
    );
    let no_revive_lines = if props.get("noRevive").copied().unwrap_or(0) > 0 {
        vec![no_revive_line.to_owned()]
    } else {
        Vec::new()
    };

    ItemTooltipText {
        title,
        desc,
        top_attributes: wz_db::item_attribute_lines(item, id),
        bottom_attributes: bottom,
        expire_lines: wz_db::expire_date_lines(
            info_text("consumableFrom").as_deref(),
            info_text("endUseDate").as_deref(),
        ),
        no_revive_lines,
    }
}

/// `info/icon`, 없으면 `info/iconRaw` 캔버스.
fn icon_canvas(item: &Node) -> Option<(&Node, &wz_core::image::PngRef)> {
    let info = item
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "info")?;
    ["icon", "iconRaw"].into_iter().find_map(|name| {
        let node = info
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == name)?;
        match &node.value {
            Some(ImageValue::Png(png)) => Some((node, png)),
            _ => None,
        }
    })
}
