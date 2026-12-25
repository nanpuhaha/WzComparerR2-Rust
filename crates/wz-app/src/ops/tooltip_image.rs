//! `tooltip.image`: 툴팁 문자열 연산과 같은 문자열을 PNG 로 그린다(#108).
//!
//! 종류마다 `mob.tooltip`·`map.tooltip`·`skill.tooltip`·`quest.tooltip` 과 같은 함수로 문자열을
//! 만들고, 장비는 `info` 노드의 능력치 줄로 만든 뒤, `wz_avatar::render_tooltip_bitmap`(CPU 합성,
//! GPU 불필요)으로 그린다. 경로 여러 개를 한 번에 받아 일괄 저장(`MainForm` 의 툴팁 저장·`모든
//! 툴팁 저장`)을 대신한다. 픽셀은 원본 GDI+ 와 같지 않다(ADR-0008).

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node};
use wz_db::StringLinker;

use super::canvas::{CanvasPixels, PngImage};
use super::model::load_image;
use super::string::string_table;
use super::tooltip::{default_strings, map_tooltip_model, mob_locations, mob_tooltip_model};
use crate::workspace::{self, Located, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, ErrorCode, Needs, OpContext, OpMeta, Operation,
    Surfaces,
};

/// 한 번에 받는 경로 수 상한.
pub const MAX_TOOLTIP_PATHS: usize = 50;

/// 툴팁 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TooltipKind {
    /// 몬스터 이미지(`Mob/8800000.img`).
    Mob,
    /// 맵 이미지(`Map/Map/Map1/100000000.img`).
    Map,
    /// 스킬 노드(`Skill/100.img/skill/1001003`).
    Skill,
    /// 퀘스트 이미지(`Quest/QuestData/1000.img`).
    Quest,
    /// 장비 이미지(`Character/Weapon/01302000.img`).
    Gear,
}

/// `tooltip.image` 입력.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TooltipImageInput {
    /// 데이터 루트 폴더(`String` 과 게임 폰트 `Etc/*.wz` 의 `Font.img` 를 함께 읽는다).
    pub root: String,
    /// 툴팁 종류. `paths` 는 모두 이 종류의 가상 경로다.
    pub kind: TooltipKind,
    /// 가상 경로 1..=50 개. 하나가 실패해도 나머지는 그린다.
    pub paths: Vec<String>,
    /// `String` 이미지들이 있는 가상 경로(기본 `String`).
    #[serde(default = "default_strings")]
    pub strings: String,
}

/// 실패한 경로의 오류.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct TooltipImageError {
    pub code: ErrorCode,
    pub message: String,
}

/// 경로 하나의 결과.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TooltipImageItem {
    /// 정규화된 경로.
    pub path: String,
    /// 그린 제목. 실패하면 없다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 그린 줄.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// 너비(픽셀).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// 높이(픽셀).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// PNG.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub png: Option<Artifact>,
    /// 이 경로가 실패한 이유.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<TooltipImageError>,
}

/// `tooltip.image` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TooltipImageOutput {
    /// 받은 순서대로.
    pub items: Vec<TooltipImageItem>,
}

/// 그린 툴팁 하나.
#[derive(Debug)]
pub struct RenderedTooltip {
    pub title: String,
    pub lines: Vec<String>,
    pub image: PngImage,
}

/// 경로 하나의 결과(정규화된 경로, 그림 또는 오류).
pub type TooltipResult = (String, Result<RenderedTooltip, AppError>);

/// 문자열과 아이콘.
struct TooltipText {
    title: String,
    lines: Vec<String>,
    icon: Option<(u32, u32, Vec<u8>)>,
}

fn child<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == name)
}

/// `node` 의 `icon` 캔버스(링크를 따라간 픽셀). `node_path` 는 이미지 안에서 `node` 의 경로로,
/// `icon` 이 UOL 이면 이 경로를 기준으로 푼다(`chara_node::bitmap_origin` 과 같다).
fn icon_of(
    engine: &Engine,
    ws: &Workspace,
    archive: &std::sync::Arc<wz_core::WzArchive>,
    image_root: &Node,
    node: &Node,
    node_path: &[String],
    cx: &OpContext,
) -> Result<Option<(u32, u32, Vec<u8>)>, AppError> {
    let Some(mut icon) = child(node, "icon") else {
        return Ok(None);
    };
    if let Some(ImageValue::Uol(target)) = &icon.value {
        match wz_avatar::chara_node::resolve_uol(image_root, node_path, target) {
            Some(target) => icon = target,
            None => return Ok(None),
        }
    }
    let Some(ImageValue::Png(png)) = &icon.value else {
        return Ok(None);
    };
    let pixels = CanvasPixels::with_root(
        engine,
        std::sync::Arc::clone(archive),
        image_root,
        Some(ws.root()),
        cx,
    )
    .decode(icon, png)?;
    Ok(Some(pixels))
}

fn not_kind(kind: &str, path: &str) -> AppError {
    AppError::invalid_input(format!("{kind}이(가) 아니다: {path}"))
}

fn tooltip_text(
    engine: &Engine,
    ws: &Workspace,
    linker: &StringLinker,
    kind: TooltipKind,
    path: &str,
    delays: Option<&ActionDelays>,
    cx: &OpContext,
) -> Result<TooltipText, AppError> {
    let root = ws.root();
    match kind {
        TooltipKind::Mob => {
            let (node, _) = load_image(engine, root, path, cx)?;
            let lookup = Some(root)
                .filter(|r| r.is_dir())
                .map(wz_avatar::DataRootLookup::new);
            let lookup = lookup.as_ref().map(|l| l as &dyn wz_avatar::WzLookup);
            let locations = mob_locations(engine, ws, &node, cx)?;
            let (_, tooltip) = mob_tooltip_model(&node, linker, lookup, locations.as_ref())
                .ok_or_else(|| not_kind("몬스터 이미지", path))?;
            let (title, lines) = wz_avatar::mob_tooltip_lines(&tooltip);
            Ok(TooltipText {
                title,
                lines,
                icon: None,
            })
        }
        TooltipKind::Map => {
            let (node, _) = load_image(engine, root, path, cx)?;
            let (_, text) =
                map_tooltip_model(&node, linker).ok_or_else(|| not_kind("맵 이미지", path))?;
            let (title, lines) = wz_avatar::map_tooltip_lines(&text);
            Ok(TooltipText {
                title,
                lines,
                icon: None,
            })
        }
        TooltipKind::Skill => {
            let segments = workspace::split_path(path)?;
            // 이미지 안에서 스킬 노드의 경로(`skill/<ID>`). 아이콘 UOL 의 기준이다.
            let inner: Vec<String> = segments
                .iter()
                .position(|s| s.ends_with(".img"))
                .map(|at| segments[at + 1..].iter().map(|s| (*s).to_owned()).collect())
                .unwrap_or_default();
            let id = match segments.as_slice() {
                [.., image, "skill", id] if image.ends_with(".img") => id.parse::<i32>().ok(),
                _ => None,
            }
            .ok_or_else(|| not_kind("스킬 노드(`<이미지>.img/skill/<ID>`)", path))?;
            let Located::Node { image, node } = ws.resolve(engine, path, cx)? else {
                return Err(not_kind("스킬 노드", path));
            };
            let sr = linker.string_skill.get(&id);
            let name = sr
                .map(|sr| sr.name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "(null)".into());
            let desc = sr.and_then(|sr| sr.desc.clone());
            let tooltip = wz_db::SkillTooltip::from_node(&node, id, name, desc);
            let image_root = workspace::parse(&image)?;
            let icon = icon_of(engine, ws, &image.archive, &image_root, &node, &inner, cx)?;
            // `lines` 첫 줄은 이름이라 제목과 겹친다. 원본처럼 레벨 줄 다음에 설명을 둔다.
            let mut lines: Vec<String> = tooltip.lines.into_iter().skip(1).collect();
            lines.extend(tooltip.desc.filter(|d| !d.is_empty()));
            if let Some(delays) = delays {
                lines.extend(delay_lines(engine, ws, &node, delays, cx)?);
            }
            Ok(TooltipText {
                title: tooltip.name,
                lines,
                icon,
            })
        }
        TooltipKind::Quest => {
            let quest = match quest_info_entry(engine, ws, path, cx)? {
                // 구형 배치: `Quest/QuestInfo.img/<ID>`(원본 `SaveQuestTooltip` 의 대안 경로).
                // 보상은 따로 `Quest/Act.img/<ID>/1` 에 있어, `QuestInfo.img` 와 같은 `Workspace` 경로
                // 해석으로 찾는다(루트의 `Quest.wz` 도 가상 `Quest/` 폴더로 본다).
                Some((image, id)) => {
                    let lookup = WorkspaceLookup::new(engine, ws, cx);
                    let quest = wz_avatar::quest_from_info_node(&image, id, Some(&lookup));
                    // 보상 찾기 중의 취소는 "보상 없음" 으로 보이므로 그림을 만들기 전에 다시 본다.
                    cx.check_cancelled()?;
                    quest
                }
                None => {
                    let (node, _) = load_image(engine, root, path, cx)?;
                    wz_avatar::Quest::create_from_node(&node, &[], &node, None, None)
                }
            }
            .ok_or_else(|| {
                not_kind(
                    "퀘스트 이미지(`<숫자 ID>.img`)나 `QuestInfo.img/<숫자 ID>`",
                    path,
                )
            })?;
            let title = quest.name.clone().unwrap_or_else(|| quest.id.to_string());
            // 요약 첫 줄은 이름이라 제목과 겹친다.
            let mut lines = quest.summary_lines();
            if quest.name.is_some() && !lines.is_empty() {
                lines.remove(0);
            }
            Ok(TooltipText {
                title,
                lines,
                icon: None,
            })
        }
        TooltipKind::Gear => {
            let Located::Image(image) = ws.resolve(engine, path, cx)? else {
                return Err(not_kind("장비 이미지(`<ID>.img`)", path));
            };
            let id = workspace::split_path(path)?
                .last()
                .and_then(|name| name.strip_suffix(".img"))
                .and_then(|id| id.trim().parse::<i32>().ok())
                .ok_or_else(|| not_kind("장비 이미지(`<ID>.img`)", path))?;
            let image_root = workspace::parse(&image)?;
            let info = child(&image_root, "info").ok_or_else(|| not_kind("장비 이미지", path))?;
            let title = linker
                .string_eqp
                .get(&id)
                .map(|sr| sr.name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("{id:08}"));
            let mut lines = wz_avatar::gear_body_lines(info);
            let star = wz_avatar::gear_max_star(info);
            if star > 0 {
                lines.push(format!("최대 스타포스 : {star}"));
            }
            let icon = icon_of(
                engine,
                ws,
                &image.archive,
                &image_root,
                info,
                &["info".to_owned()],
                cx,
            )?;
            Ok(TooltipText { title, lines, icon })
        }
    }
}

/// `Workspace` 의 경로 해석으로 다른 노드를 찾는 [`wz_avatar::WzLookup`]. 루트의 `Quest.wz` 처럼
/// `Workspace` 가 여는 배치를 본다. 거기서 못 찾으면 데이터 루트 폴더의 [`wz_avatar::DataRootLookup`]
/// (그룹 폴더 아래 WZ 팩을 이미지 이름으로 찾는다)로 다시 찾는다. 그래서 `Quest/Act.wz` 처럼 이미지가
/// 따로 팩에 있어(`Workspace` 는 `Quest/Act/` 폴더로 연다) 경로가 맞지 않아도 찾는다.
struct WorkspaceLookup<'a> {
    engine: &'a Engine,
    ws: &'a Workspace,
    cx: &'a OpContext,
    /// 데이터 루트가 폴더일 때만(처음 쓸 때 만든다).
    fallback: std::cell::OnceCell<Option<wz_avatar::DataRootLookup>>,
}

impl<'a> WorkspaceLookup<'a> {
    fn new(engine: &'a Engine, ws: &'a Workspace, cx: &'a OpContext) -> Self {
        Self {
            engine,
            ws,
            cx,
            fallback: std::cell::OnceCell::new(),
        }
    }

    fn fallback(&self) -> Option<&wz_avatar::DataRootLookup> {
        self.fallback
            .get_or_init(|| {
                let root = self.ws.root();
                root.is_dir().then(|| wz_avatar::DataRootLookup::new(root))
            })
            .as_ref()
    }

    fn node(&self, path: &str) -> Option<Node> {
        use wz_avatar::WzLookup as _;
        match self.ws.resolve(self.engine, path, self.cx) {
            Ok(Located::Node { node, .. }) => Some(node),
            Ok(Located::Image(image)) => workspace::parse(&image).ok(),
            // 취소는 호출자가 다시 본다. 다시 찾지 않는다.
            Err(err) if err.code == ErrorCode::Cancelled => None,
            _ => self.fallback()?.find_node(path),
        }
    }
}

impl wz_avatar::WzLookup for WorkspaceLookup<'_> {
    fn find_png(&self, path: &str) -> Option<wz_core::image::PngRef> {
        match self.node(path)?.value {
            Some(ImageValue::Png(png)) => Some(png),
            _ => None,
        }
    }

    fn find_image(&self, path: &str) -> Option<Node> {
        match self.ws.resolve(self.engine, path, self.cx) {
            Ok(Located::Image(image)) => workspace::parse(&image).ok(),
            Err(err) if err.code == ErrorCode::Cancelled => None,
            _ => self.fallback()?.find_image(path),
        }
    }

    fn find_node(&self, path: &str) -> Option<Node> {
        self.node(path)
    }
}

/// 경로가 `…/QuestInfo.img/<ID>` 면 그 이미지의 루트 노드와 ID.
fn quest_info_entry(
    engine: &Engine,
    ws: &Workspace,
    path: &str,
    cx: &OpContext,
) -> Result<Option<(Node, i32)>, AppError> {
    let segments = workspace::split_path(path)?;
    let [.., image_name, id] = segments.as_slice() else {
        return Ok(None);
    };
    let Ok(id) = id.trim().parse::<i32>() else {
        return Ok(None);
    };
    if !image_name.eq_ignore_ascii_case("QuestInfo.img") {
        return Ok(None);
    }
    match ws.resolve(engine, path, cx)? {
        Located::Node { image, .. } => Ok(Some((workspace::parse(&image)?, id))),
        _ => Ok(None),
    }
}

/// 한 데이터 루트의 동작 딜레이(`Character/00002000.img/<동작>`). 처음 물을 때 이미지를 한 번만 읽어
/// 동작 이름마다 딜레이를 적어 둔다(`wz easy-compare` 툴팁 그림처럼 스킬을 많이 그릴 때).
/// 읽지 못하면 그 오류도 적어 두어 스킬마다 다시 읽지 않는다(취소는 적지 않는다).
#[derive(Default)]
pub(crate) struct ActionDelays {
    map: std::cell::OnceCell<Result<std::collections::HashMap<String, i64>, AppError>>,
}

impl ActionDelays {
    fn delay(
        &self,
        engine: &Engine,
        ws: &Workspace,
        name: &str,
        cx: &OpContext,
    ) -> Result<i64, AppError> {
        let map = load_once(&self.map, || load_action_delays(engine, ws, cx))?;
        Ok(map.get(name).copied().unwrap_or(0))
    }
}

/// 한 번 읽어 결과를 `cell` 에 둔다. 읽기 오류도 둬서 다시 읽지 않지만(데이터 루트는 그대로라 다시
/// 읽어도 같다), 취소는 데이터가 아니라 그 호출의 상태라 두지 않는다. 그래서 취소된 뒤 같은 값으로
/// 다시 부르면 처음부터 읽는다. 툴팁 그림의 딜레이 표·장비 분류가 함께 쓴다.
pub(crate) fn load_once<T>(
    cell: &std::cell::OnceCell<Result<T, AppError>>,
    load: impl FnOnce() -> Result<T, AppError>,
) -> Result<&T, AppError> {
    if cell.get().is_none() {
        match load() {
            Err(err) if err.code == ErrorCode::Cancelled => return Err(err),
            loaded => {
                // 한 스레드에서만 쓰므로 위에서 비어 있던 칸이 그대로 비어 있다.
                let _ = cell.set(loaded);
            }
        }
    }
    match cell.get() {
        Some(Ok(value)) => Ok(value),
        Some(Err(err)) => Err(err.clone()),
        None => Err(AppError::internal("한 번 읽은 값을 두지 못했다")),
    }
}

/// `Character/00002000.img` 의 동작마다 딜레이. 이미지가 없으면 빈 표.
fn load_action_delays(
    engine: &Engine,
    ws: &Workspace,
    cx: &OpContext,
) -> Result<std::collections::HashMap<String, i64>, AppError> {
    let image = match ws.resolve(engine, "Character/00002000.img", cx) {
        Ok(Located::Image(image)) => image,
        Ok(_) => return Ok(std::collections::HashMap::new()),
        Err(err) if err.code == ErrorCode::NotFound => return Ok(std::collections::HashMap::new()),
        Err(err) => return Err(err),
    };
    let root = workspace::parse(&image)?;
    Ok(workspace::node_children(&root)
        .map(|action| (action.name.to_string(), action_delay(action)))
        .collect())
}

/// 원본 `SkillTooltipRender2.ShowDelay`: 스킬 `action` 의 동작마다 `[딜레이] <동작>: <ms> ms`.
/// 딜레이는 `Character/00002000.img/<동작>` 프레임 `delay` 절댓값의 합(`CharaSimLoader.GetActionDelay`),
/// 동작이 없으면 0 이다. 레벨마다 다른 `action` 식은 읽지 않는다.
fn delay_lines(
    engine: &Engine,
    ws: &Workspace,
    skill: &Node,
    delays: &ActionDelays,
    cx: &OpContext,
) -> Result<Vec<String>, AppError> {
    let Some(actions) = workspace::named_child(skill, "action") else {
        return Ok(Vec::new());
    };
    let mut lines = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for action in workspace::node_children(actions) {
        let Some(ImageValue::Str(name)) = &action.value else {
            continue;
        };
        if name.is_empty() || seen.contains(&&**name) {
            continue;
        }
        seen.push(name);
        let delay = delays.delay(engine, ws, name, cx)?;
        lines.push(format!("[딜레이] {name}: {delay} ms"));
    }
    Ok(lines)
}

/// 동작 노드의 프레임 `delay` 절댓값 합. 깨진 데이터의 큰 값도 넘치지 않게 포화한다.
fn action_delay(action: &Node) -> i64 {
    workspace::node_children(action)
        .filter_map(|frame| workspace::named_child(frame, "delay"))
        .map(|delay| match &delay.value {
            Some(ImageValue::Short(v)) => i64::from(*v).saturating_abs(),
            Some(ImageValue::Int(v)) => i64::from(*v).saturating_abs(),
            Some(ImageValue::Long(v)) => v.saturating_abs(),
            Some(ImageValue::Str(v)) => v.trim().parse::<i64>().map_or(0, i64::saturating_abs),
            _ => 0,
        })
        .fold(0i64, i64::saturating_add)
}

/// `tooltip.image` 와 `wz tooltip-images` 가 함께 쓰는 렌더. 경로마다 결과를 받은 순서대로 돌려준다.
///
/// # Errors
///
/// 경로 수가 범위를 벗어나거나, 게임 폰트가 없거나, `String` 을 읽지 못하거나, 취소되면
/// [`AppError`]. 경로 하나의 실패는 그 결과에 담는다.
pub fn tooltip_images(
    engine: &Engine,
    input: &TooltipImageInput,
    cx: &OpContext,
) -> Result<Vec<TooltipResult>, AppError> {
    if input.paths.is_empty() || input.paths.len() > MAX_TOOLTIP_PATHS {
        return Err(AppError::invalid_input(format!(
            "paths 는 1..={MAX_TOOLTIP_PATHS} 개다: {}개",
            input.paths.len()
        )));
    }
    let ws = Workspace::open(input.root.as_ref())?;
    ws.require_wz("툴팁 그림")?;
    let font_missing = || {
        AppError::not_found(
            "게임 폰트(`Etc/*.wz` 의 `Font.img/NotoSansMP-Medium`)를 데이터 루트에서 찾지 못했다",
        )
    };
    let linker = string_table(engine, &ws, &input.strings, cx)?;
    let mut out = Vec::with_capacity(input.paths.len());
    for path in &input.paths {
        cx.check_cancelled()?;
        let normalized = workspace::split_path(path)
            .map(|s| s.join("/"))
            .unwrap_or_else(|_| path.clone());
        let result = match tooltip_bitmap(engine, &ws, &linker, input.kind, path, None, cx) {
            Ok(bitmap) => {
                // 그리지 못하는 이유는 폰트가 없는 것뿐이고, 그러면 모든 경로가 실패하므로 연산 오류다.
                let bitmap = bitmap.ok_or_else(font_missing)?;
                let (width, height) = (bitmap.width, bitmap.height);
                Ok(RenderedTooltip {
                    title: bitmap.title,
                    lines: bitmap.lines,
                    image: PngImage {
                        width,
                        height,
                        bytes: wz_image::encode_png_rgba8(width, height, &bitmap.rgba),
                    },
                })
            }
            Err(err) if err.code == ErrorCode::Cancelled => return Err(err),
            Err(err) => Err(err),
        };
        out.push((normalized, result));
    }
    Ok(out)
}

/// 그린 툴팁(RGBA8).
pub(crate) struct TooltipBitmap {
    pub title: String,
    pub lines: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// 경로 하나의 툴팁을 그린다. 게임 폰트가 없으면 `Ok(None)`. `delays` 를 주면 스킬 툴팁에 동작
/// 딜레이 줄을 더한다(원본 비교 툴팁처럼).
pub(crate) fn tooltip_bitmap(
    engine: &Engine,
    ws: &Workspace,
    linker: &StringLinker,
    kind: TooltipKind,
    path: &str,
    delays: Option<&ActionDelays>,
    cx: &OpContext,
) -> Result<Option<TooltipBitmap>, AppError> {
    let mut text = tooltip_text(engine, ws, linker, kind, path, delays, cx)?;
    // 렌더러는 한 줄에 줄바꿈을 그리지 않으므로 여러 줄 설명은 미리 나눈다.
    text.lines = physical_lines(text.lines);
    Ok(
        wz_avatar::render_tooltip_bitmap(ws.root(), &text.title, &text.lines, text.icon).map(
            |(width, height, rgba)| TooltipBitmap {
                title: text.title,
                lines: text.lines,
                width,
                height,
                rgba,
            },
        ),
    )
}

/// 줄바꿈이 든 줄(스킬·퀘스트 설명 등)을 그려질 줄로 나눈다(`map_tooltip_lines` 의 `.lines()` 와 같다).
fn physical_lines(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .flat_map(|line| {
            if line.contains(['\n', '\r']) {
                line.lines().map(str::to_owned).collect()
            } else {
                vec![line]
            }
        })
        .collect()
}

/// `tooltip.image`: 몬스터·맵·스킬·퀘스트·장비 툴팁을 PNG 로(여러 경로 한 번에, GPU 불필요).
#[derive(Debug)]
pub struct TooltipImage;

impl Operation for TooltipImage {
    const NAME: &'static str = "tooltip.image";
    type Input = TooltipImageInput;
    type Output = TooltipImageOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "툴팁 PNG(몬스터·맵·스킬·퀘스트·장비). 문자열 연산과 같은 문자열을 게임 폰트로 CPU 합성한다. 경로 50개까지 한 번에",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: TooltipImageInput,
        cx: &OpContext,
    ) -> Result<TooltipImageOutput, AppError> {
        let mut items = Vec::new();
        for (path, result) in tooltip_images(engine, &input, cx)? {
            items.push(match result {
                Ok(t) => TooltipImageItem {
                    path,
                    png: Some(cx.artifacts().store(&t.image.bytes, "image/png", "png")?),
                    width: Some(t.image.width),
                    height: Some(t.image.height),
                    title: Some(t.title),
                    lines: t.lines,
                    error: None,
                },
                Err(err) => TooltipImageItem {
                    path,
                    title: None,
                    lines: Vec::new(),
                    width: None,
                    height: None,
                    png: None,
                    error: Some(TooltipImageError {
                        code: err.code,
                        message: err.message,
                    }),
                },
            });
        }
        Ok(TooltipImageOutput { items })
    }
}

#[cfg(test)]
mod tests {
    use super::{load_once, physical_lines};
    use crate::{AppError, ErrorCode};

    /// 읽기 오류는 두어 다시 읽지 않고, 취소는 두지 않아 다음 호출이 처음부터 읽는다(#209 리뷰).
    #[test]
    fn load_once_keeps_errors_but_not_cancellation() {
        let cell = std::cell::OnceCell::new();
        let err = load_once::<i32>(&cell, || Err(AppError::cancelled())).unwrap_err();
        assert_eq!(err.code, ErrorCode::Cancelled);
        assert!(cell.get().is_none());
        assert_eq!(*load_once(&cell, || Ok(7)).unwrap(), 7);
        assert_eq!(*load_once(&cell, || panic!("다시 읽었다")).unwrap(), 7);

        let broken = std::cell::OnceCell::new();
        let first = load_once::<i32>(&broken, || Err(AppError::internal("깨짐"))).unwrap_err();
        let again = load_once::<i32>(&broken, || panic!("다시 읽었다")).unwrap_err();
        assert_eq!(first.message, again.message);
    }

    #[test]
    fn multiline_descriptions_become_separate_lines() {
        let lines = vec![
            "[마스터 레벨 : 20]".to_owned(),
            "첫 줄\n둘째 줄\r\n셋째 줄".to_owned(),
        ];
        assert_eq!(
            physical_lines(lines),
            ["[마스터 레벨 : 20]", "첫 줄", "둘째 줄", "셋째 줄"]
        );
    }
}
