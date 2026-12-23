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
    /// 설명(`[LV.n] ` + `desc` 에 `ReplaceDescTags`(`#cosmetic_EULO#`·`#t<ID>#`)를 하고 `autodesc` 를
    /// 이어 붙인 것, 서식 토큰 포함).
    pub desc: String,
    /// 제목 아래 속성 태그(`GetItemAttributeString`).
    pub top_attributes: Vec<String>,
    /// 설명 아래 줄. 원본 순서대로 교환 가능·포인트·제작서 기간·횟수·캐시 안내·정액제·펫 주문서·
    /// 성향 경험치, 그다음 `desc_leftalign`·경험치 아이템·제작서 사용 제한조건.
    pub bottom_attributes: Vec<String>,
    /// 사용 기간 줄(`consumableFrom`·`endUseDate`).
    pub expire_lines: Vec<String>,
    /// 생명의 물 줄(`noRevive`).
    pub no_revive_lines: Vec<String>,
    /// 요구 레벨(`info/reqLevel`, 원본 `ItemPropType.reqLevel`). 없으면 0.
    pub req_level: i64,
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
    ws.require_wz("툴팁 그림")?;
    let bitmap = item_tooltip_bitmap(
        engine,
        &ws,
        path,
        || string_table(engine, &ws, strings, cx),
        cx,
    )?;
    let (width, height) = (bitmap.width, bitmap.height);
    Ok(RenderedItemTooltip {
        path: bitmap.path,
        id: bitmap.id,
        text: bitmap.text,
        image: PngImage {
            width,
            height,
            bytes: wz_image::encode_png_rgba8(width, height, &bitmap.rgba),
        },
    })
}

/// [`item_tooltip_bitmap`] 결과(RGBA8).
pub(crate) struct ItemTooltipBitmap {
    pub path: String,
    pub id: String,
    pub text: ItemTooltipText,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// 열어 둔 데이터 루트에서 아이템 툴팁을 RGBA 로 그린다. `linker` 는 경로가 아이템인 것을 확인한
/// 뒤에 부른다(아이템이 아니면 `String` 을 읽지 않고 `invalid_input`).
pub(crate) fn item_tooltip_bitmap(
    engine: &Engine,
    ws: &Workspace,
    path: &str,
    linker: impl FnOnce() -> Result<std::sync::Arc<StringLinker>, AppError>,
    cx: &OpContext,
) -> Result<ItemTooltipBitmap, AppError> {
    let segments = workspace::split_path(path)?;
    let not_item = || {
        AppError::invalid_input(format!(
            "아이템 경로(`<이미지>.img/<ID>` 또는 펫처럼 이미지 자체가 아이템인 `<ID>.img`)가 아니다: {path}"
        ))
    };
    let last = segments.last().copied().unwrap_or("");
    // 펫(`Item/Pet/5000000.img`)처럼 이미지 자체가 아이템이면 `None`, 아니면 이미지 안 노드 이름.
    // ID 는 원본(`parse_item_id`)처럼 공백을 지우고 읽지만, 노드는 원래 이름으로 찾는다
    // (실데이터에 `02439339 ` 같은 이름이 있다).
    let (id_text, child) = match last.to_ascii_lowercase().strip_suffix(".img") {
        Some(_) => (last[..last.len() - 4].to_owned(), None),
        None => {
            // `<이미지>.img/<ID>` 모양이어야 한다(`info/level/info/1` 같은 숫자 속성은 아이템이 아니다).
            let in_image = segments.len() >= 2
                && segments[segments.len() - 2]
                    .to_ascii_lowercase()
                    .ends_with(".img");
            if !in_image {
                return Err(not_item());
            }
            (last.to_owned(), Some(last.to_owned()))
        }
    };
    let id: i32 = id_text.trim().parse().map_err(|_| not_item())?;
    let image = match ws.resolve(engine, path, cx)? {
        Located::Node { image, .. } if child.is_some() => image,
        Located::Image(image) if child.is_none() => image,
        _ => return Err(not_item()),
    };
    let linker = linker()?;
    cx.check_cancelled()?;

    let image_root = workspace::parse(&image)?;
    let (node, info_path) = match &child {
        Some(name) => resolve_item(&image_root, name).ok_or_else(|| {
            AppError::not_found(format!("아이템 노드의 UOL 을 풀지 못했다: {path}"))
        })?,
        // 이미지 자체가 아이템이면 `info` 가 있어야 한다(`model.rs` 의 `item_candidates` 와 같은 기준).
        None if image_root
            .object_children()
            .iter()
            .any(|c| c.name.as_ref() == "info") =>
        {
            (image_root.clone(), vec!["info".to_owned()])
        }
        None => return Err(not_item()),
    };
    let text = item_tooltip_text(&node, id, &linker);
    let icon = match icon_canvas(&image_root, &node, &info_path) {
        Some((canvas, png)) => {
            let (w, h, rgba) = CanvasPixels::with_root(
                engine,
                std::sync::Arc::clone(&image.archive),
                &image_root,
                Some(ws.root()),
                cx,
            )
            .decode(canvas, png)?;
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
        req_level: text.req_level,
    };
    let (width, height, rgba) =
        wz_avatar::render_item_tooltip(ws.root(), &spec).ok_or_else(|| {
            AppError::not_found(
            "게임 폰트(`Etc/*.wz` 의 `Font.img/NotoSansMP-Medium`)를 데이터 루트에서 찾지 못했다",
        )
        })?;
    cx.check_cancelled()?;
    Ok(ItemTooltipBitmap {
        path: segments.join("/"),
        id: id_text,
        text,
        width,
        height,
        rgba,
    })
}

/// 원본 `ItemTooltipRender2.RenderItem` 이 그리는 문자열을 부분별로 모은다.
///
/// 다른 WZ 이미지를 함께 읽어야 하는 부분(펫 명령어·펫 스킬 요약, 코어 스펙, 샘플·데미지 스킨
/// 미리보기, 닉네임 태그)은 아직 넣지 않는다.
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
    let mut props = wz_db::item_int_props(item);
    // 원본 `Item.CreateFromNode` 처럼 `info/exp/minLev`·`maxLev` 를 `exp_minLev`·`exp_maxLev`
    // 로 편다(`wz_avatar::Item::parse_info` 와 같은 규칙).
    if let Some(exp) = item
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "info")
        .and_then(|info| {
            info.object_children()
                .iter()
                .find(|c| c.name.as_ref() == "exp")
        })
    {
        let nested = wz_db::item_int_props(exp);
        for key in ["minLev", "maxLev"] {
            if let Some(v) = nested.get(key) {
                props.insert(format!("exp_{key}"), *v);
            }
        }
    }
    // `ReplaceDescTags`: `#cosmetic_EULO#` 를 `spec/cosmetic` 장비 이름으로, `#t<ID>#` 를 이름으로.
    let cosmetic_id = item
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "spec")
        .and_then(|spec| {
            spec.object_children()
                .iter()
                .find(|c| c.name.as_ref() == "cosmetic")
        })
        .and_then(|c| match &c.value {
            Some(ImageValue::Int(v)) => Some(*v),
            Some(ImageValue::Short(v)) => Some(i32::from(*v)),
            Some(ImageValue::Str(s) | ImageValue::Uol(s)) => s.trim().parse().ok(),
            _ => None,
        })
        .unwrap_or(0);
    let cosmetic_name = linker
        .string_eqp
        .get(&cosmetic_id)
        .map(|sr| sr.name.clone());
    let replace = |text: &str| {
        wz_db::replace_desc_tags_full(text, &name_of, cosmetic_id, cosmetic_name.as_deref())
    };
    let mut desc = String::new();
    if let Some(level) = props.get("lv").copied().filter(|lv| *lv > 0) {
        desc.push_str(&format!("[LV.{level}] "));
    }
    desc.push_str(sr.and_then(|sr| sr.desc.as_deref()).unwrap_or(""));
    let mut desc = replace(&desc);
    if let Some(auto) = sr
        .and_then(|sr| sr.auto_desc.as_deref())
        .filter(|s| !s.is_empty())
    {
        if !desc.is_empty() {
            desc.push_str("\\n");
        }
        desc.push_str(auto);
    }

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
    // 제작서(`spec/recipeValidDay`·`spec/recipeUseCount`): 포인트 다음, 상자·캐시 줄 앞.
    if let Some(recipe) = wz_db::RecipeSpec::from_item(item) {
        bottom.extend(recipe.lines());
    }
    let no_revive_line = "#c생명의 물을 사용할 수 없습니다.#";
    bottom.extend(
        wz_db::cash_tag_lines(id, &props)
            .into_iter()
            .filter(|line| line != no_revive_line),
    );
    // 성향 경험치(`charismaEXP` 등): 캐시·생명의 물 줄 다음, `desc_leftalign` 앞.
    bottom.extend(wz_db::incline_line(&props));
    // 아이콘 아래 왼쪽 정렬 설명(`desc_leftalign`).
    if let Some(left) = sr
        .and_then(|sr| sr.values.get("desc_leftalign"))
        .filter(|s| !s.is_empty())
    {
        bottom.push(replace(left));
    }
    // 경험치 아이템(`exp_minLev`·`exp_maxLev`): `desc_leftalign` 아래, 같은 아이템의
    // `info/cantAccountSharable/tooltip` 을 덧붙인다.
    bottom.extend(wz_db::exp_restriction_lines(
        props.get("exp_minLev").copied().unwrap_or(0),
        props.get("exp_maxLev").copied().unwrap_or(0),
        wz_db::cant_account_sharable_tooltip(item).as_deref(),
    ));
    // 제작서 `< 사용 제한조건 >`(`spec/recipe`·`reqSkill`·`reqSkillLevel`): 원본은 별도 구분선 아래
    // 맨 끝에 그린다. `reqSkill` 이 없으면 첫 레시피 ID 를 만 단위로 내린 값이 스킬 ID 다.
    if let Some(req) = wz_db::RecipeRequirement::from_item(item) {
        let skill = req
            .req_skill
            .unwrap_or_else(|| req.recipes[0] / 10_000 * 10_000);
        let name = i32::try_from(skill)
            .ok()
            .and_then(|skill| linker.string_skill.get(&skill))
            .map(|sr| sr.name.as_str());
        bottom.extend(req.lines(name));
    }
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
        req_level: props.get("reqLevel").copied().unwrap_or(0),
    }
}

/// 이미지의 `id` 자식(아이템)과 그 `info` 를 UOL 을 풀어 돌려준다(원본 `Item.CreateFromNode` 처럼
/// 아이템 노드 자체와 `info` 가 UOL 일 수 있다). 돌려주는 아이템은 `info` 를 푼 노드로 바꾼 사본이고,
/// 둘째 값은 푼 `info` 의 이미지 안 경로다(아이콘 UOL 의 기준).
fn resolve_item(image_root: &Node, id: &str) -> Option<(Node, Vec<String>)> {
    use wz_avatar::chara_node::resolve_uol_path;
    let child = |node: &Node, name: &str| {
        node.object_children()
            .iter()
            .find(|c| c.name.as_ref() == name)
            .cloned()
    };
    let mut item = child(image_root, id)?;
    let mut item_path = vec![id.to_owned()];
    if let Some(ImageValue::Uol(target)) = &item.value {
        let (resolved, path) = resolve_uol_path(image_root, &[], target)?;
        item = resolved.clone();
        item_path = path;
    }
    let mut info_path = item_path.clone();
    info_path.push("info".to_owned());
    if let Some(info) = child(&item, "info") {
        if let Some(ImageValue::Uol(target)) = &info.value {
            let (resolved, path) = resolve_uol_path(image_root, &item_path, target)?;
            let mut resolved = resolved.clone();
            resolved.name = info.name.clone();
            info_path = path;
            let children = match &mut item.value {
                Some(ImageValue::Property(p)) => &mut std::sync::Arc::make_mut(p).children,
                _ => &mut item.children,
            };
            if let Some(slot) = children.iter_mut().find(|c| c.name.as_ref() == "info") {
                *slot = resolved;
            }
        }
    }
    Some((item, info_path))
}

/// `info/icon`, 없으면 `info/iconRaw` 캔버스. UOL 이면 이미지 안에서 푼다(원본
/// `BitmapOrigin.CreateFromNode` 처럼 origin 도 푼 노드의 것을 쓴다). `info_path` 는 `info` 의
/// 이미지 안 경로다.
fn icon_canvas<'a>(
    image_root: &'a Node,
    item: &'a Node,
    info_path: &[String],
) -> Option<(&'a Node, &'a wz_core::image::PngRef)> {
    let child = |node: &'a Node, name: &str| {
        node.object_children()
            .iter()
            .find(|c| c.name.as_ref() == name)
    };
    let info = child(item, "info")?;
    ["icon", "iconRaw"].into_iter().find_map(|name| {
        let node = child(info, name)?;
        match &node.value {
            Some(ImageValue::Png(png)) => Some((node, png)),
            Some(ImageValue::Uol(target)) => {
                let target = wz_avatar::chara_node::resolve_uol(image_root, info_path, target)?;
                match &target.value {
                    Some(ImageValue::Png(png)) => Some((target, png)),
                    _ => None,
                }
            }
            _ => None,
        }
    })
}

fn default_skin() -> i32 {
    2000
}

/// `avatar.render` 의 장비 한 개.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AvatarItem {
    /// 아이템 ID(`1302000`, 머리 `30000`, 얼굴 `20000`).
    pub id: i32,
    /// 슬롯(`Cap`·`Coat`·`Weapon`·`Hair`·`Face` …). 생략하면 ID 로 정한다.
    #[serde(default)]
    pub slot: Option<String>,
}

/// `avatar.render` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AvatarRenderInput {
    /// 데이터 루트 폴더(`Character/_Canvas/_Canvas_000.wz` 를 읽는다).
    pub root: String,
    /// 피부(몸 이미지 `0000<skin>.img`, 기본 2000).
    #[serde(default = "default_skin")]
    pub skin: i32,
    /// 착용 장비·머리·얼굴.
    #[serde(default)]
    pub items: Vec<AvatarItem>,
    /// 몸 동작(`stand1`·`walk1` …). 생략하면 `stand1`.
    #[serde(default)]
    pub action: Option<String>,
    /// 동작의 프레임 번호(기본 0). `action` 없이 주면 `stand1` 의 프레임이다.
    #[serde(default)]
    pub frame: Option<usize>,
}

/// 합성한 파트 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct AvatarRenderPart {
    /// 파트 이름(`body`·`head`·`cap` …).
    pub slot: String,
    /// 아바타 좌표의 왼쪽 위.
    pub x: i32,
    /// 아바타 좌표의 왼쪽 위.
    pub y: i32,
    /// 너비.
    pub width: u32,
    /// 높이.
    pub height: u32,
}

/// `avatar.render` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct AvatarRenderOutput {
    /// 너비(픽셀).
    pub width: u32,
    /// 높이(픽셀).
    pub height: u32,
    /// 이미지 왼쪽 위의 아바타 좌표(발 밑 기준점이 원점).
    pub origin_x: i32,
    /// 이미지 왼쪽 위의 아바타 좌표.
    pub origin_y: i32,
    /// 그린 순서대로의 파트.
    pub parts: Vec<AvatarRenderPart>,
    /// PNG.
    pub png: Artifact,
}

/// `avatar.render`: 몸·머리·장비를 합성한 아바타 한 프레임(PNG, GPU 불필요).
#[derive(Debug)]
pub struct AvatarRender;

impl Operation for AvatarRender {
    const NAME: &'static str = "avatar.render";
    type Input = AvatarRenderInput;
    type Output = AvatarRenderOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary:
                "아바타 한 프레임(PNG). 몸·머리·장비 파트를 GUI 와 같은 위치로, 원본 zmap 순서로 CPU 합성한다",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        _engine: &Engine,
        input: AvatarRenderInput,
        cx: &OpContext,
    ) -> Result<AvatarRenderOutput, AppError> {
        let avatar = render_avatar(&input, cx)?;
        let png = cx
            .artifacts()
            .store(&avatar.image.bytes, "image/png", "png")?;
        Ok(AvatarRenderOutput {
            width: avatar.image.width,
            height: avatar.image.height,
            origin_x: avatar.origin.0,
            origin_y: avatar.origin.1,
            parts: avatar.parts,
            png,
        })
    }
}

/// [`render_avatar`] 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedAvatar {
    /// PNG.
    pub image: PngImage,
    /// 이미지 왼쪽 위의 아바타 좌표.
    pub origin: (i32, i32),
    /// 그린 순서대로의 파트.
    pub parts: Vec<AvatarRenderPart>,
}

/// 장비 슬롯. 머리(3xxxx·4xxxx·6xxxx)와 얼굴(2xxxx·5xxxx)은 `item_id_to_slot` 에 없어 여기서 정한다.
fn avatar_slot(item: &AvatarItem) -> Result<String, AppError> {
    if let Some(slot) = item.slot.as_deref().filter(|s| !s.is_empty()) {
        if wz_avatar::slot_dir_name(slot).is_none() {
            return Err(AppError::invalid_input(format!("모르는 슬롯이다: {slot}")));
        }
        return Ok(slot.to_owned());
    }
    match item.id / 10000 {
        2 | 5 => return Ok("Face".to_owned()),
        3 | 4 | 6 => return Ok("Hair".to_owned()),
        _ => {}
    }
    wz_avatar::item_id_to_slot(item.id)
        .map(str::to_owned)
        .ok_or_else(|| {
            AppError::invalid_input(format!(
                "ID 로 슬롯을 정하지 못했다: {} (`slot` 을 주어야 한다)",
                item.id
            ))
        })
}

/// 알파가 곱해진 RGBA8 을 straight alpha 로 되돌린다. 알파 0·255 픽셀은 그대로다.
pub fn unpremultiply(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a == 0 || a == 255 {
            continue;
        }
        for c in &mut px[..3] {
            *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
        }
    }
}

/// 아바타 한 프레임을 CPU 로 합성한다. `wz avatar-render` 와 `avatar.render` 가 쓴다.
///
/// 파트는 `wz_avatar::load_avatar_with_equipment_and_mix`(GUI 아바타 패널과 같은 로더)가 정한
/// 위치에, 원본 `AvatarCanvas` 의 zmap 순서(`wz_avatar::draw_order`)로 겹치고
/// (`wz_avatar::compose`), PNG 용으로 straight alpha 로 되돌린다([`unpremultiply`]).
///
/// # Errors
///
/// 슬롯을 정하지 못하면 `invalid_input`, `Character/_Canvas/_Canvas_000.wz` 나 몸 이미지가 없으면
/// `not_found`, 취소되면 `cancelled`.
pub fn render_avatar(
    input: &AvatarRenderInput,
    cx: &OpContext,
) -> Result<RenderedAvatar, AppError> {
    let root = Path::new(&input.root);
    if !root.is_dir() {
        return Err(AppError::not_found(format!(
            "데이터 루트 폴더가 없다: {}",
            input.root
        )));
    }
    let equipment = input
        .items
        .iter()
        .map(|item| Ok((avatar_slot(item)?, item.id)))
        .collect::<Result<Vec<_>, AppError>>()?;
    // 로더는 동작을 줄 때만 `body_frame` 을 읽는다. 동작 없이 프레임만 주면 기본 동작
    // `stand1` 의 그 프레임을 그린다.
    let action = input
        .action
        .clone()
        .filter(|a| !a.is_empty())
        .or_else(|| input.frame.map(|_| "stand1".to_owned()));
    let mix = wz_avatar::MixOptions {
        body_action: action,
        body_frame: input.frame,
        ..wz_avatar::MixOptions::default()
    };
    cx.check_cancelled()?;
    let loaded = wz_avatar::load_avatar_with_equipment_and_mix(root, input.skin, &equipment, &mix)
        .ok_or_else(|| {
            AppError::not_found(format!(
                "`Character/_Canvas/_Canvas_000.wz` 에서 몸 이미지 `{:08}.img` 를 찾지 못했다",
                input.skin
            ))
        })?;
    cx.check_cancelled()?;
    // 원본처럼 zmap 순서(뒤에서 앞으로)로 겹친다. 장비를 준 순서와 무관하다.
    let ordered: Vec<&wz_avatar::AvatarPart> = wz_avatar::draw_order(&loaded.zmap, &loaded.parts)
        .into_iter()
        .map(|i| &loaded.parts[i])
        .collect();
    let sources: Vec<wz_avatar::LayerSource<'_>> = ordered
        .iter()
        .map(|p| wz_avatar::LayerSource {
            rgba: &p.rgba,
            width: p.width,
            height: p.height,
            pos: p.position,
            alpha: 255,
        })
        .collect();
    let (min, _, _) =
        wz_avatar::bounding_box(&sources).ok_or_else(|| AppError::not_found("그릴 파트가 없다"))?;
    let mut composed = wz_avatar::compose(&sources)
        .map_err(|err| AppError::new(crate::ErrorCode::CorruptData, err.to_string()))?;
    // `compose` 는 대상 RGB 를 알파가 곱해진 값으로 쌓는다(오라클 합성기 계약). PNG 는
    // straight alpha 라 반투명 부분이 두 번 어두워지지 않게 되돌린다.
    unpremultiply(&mut composed.rgba);
    cx.check_cancelled()?;
    Ok(RenderedAvatar {
        image: PngImage {
            width: composed.width,
            height: composed.height,
            bytes: wz_image::encode_png_rgba8(composed.width, composed.height, &composed.rgba),
        },
        origin: (min.x, min.y),
        parts: ordered
            .iter()
            .map(|p| AvatarRenderPart {
                slot: p.slot.clone(),
                x: p.position.x,
                y: p.position.y,
                width: p.width,
                height: p.height,
            })
            .collect(),
    })
}
