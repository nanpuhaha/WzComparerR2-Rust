//! 툴팁 문자열 연산(#64): `item.tooltip`(`ItemTooltipRender2`), `mob.tooltip`(`MobTooltipRenderer`),
//! `map.tooltip`(`MapTooltipRenderer`), `skill.tooltip`(`SkillTooltipRender2` 머리글),
//! `quest.tooltip`(`QuestTooltipRenderer` 핵심 문자열).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wz_core::image::Node;
use wz_db::StringLinker;

use super::model::load_image;
use super::string::string_table;
use crate::workspace::{self, Located, Workspace};
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

pub(super) fn default_strings() -> String {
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
        ws.require_wz("item.tooltip")?;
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

/// 몬스터·맵 툴팁 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageTooltipInput {
    /// 데이터 루트 폴더(`String`·`Etc` 를 함께 읽는다).
    pub root: String,
    /// 이미지 가상 경로(`Mob/8800000.img`, `Map/Map/Map1/100000000.img`).
    pub path: String,
    /// `String` 이미지들이 있는 가상 경로(기본 `String`).
    #[serde(default = "default_strings")]
    pub strings: String,
}

/// 몬스터·맵 툴팁 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ImageTooltipOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 툴팁 문자열(`wz mob-tooltip`·`wz map-tooltips --json` 의 한 항목과 같다).
    pub tooltip: Value,
}

/// 몬스터 이미지(`8800000.img`)의 `MobTooltipRenderer` 문자열: 이름·ID·스탯 블록·등장 위치.
///
/// 이름과 맵 이름은 `linker` 에서 찾는다. `locations` 는 호출자가 찾은
/// `Etc/MobLocation.img/<id>` 노드다(없으면 등장 위치가 비어 있다). `lookup` 은 `info/link` 용이다.
/// 몬스터가 아니면 `None`.
#[must_use]
pub fn mob_tooltip_json(
    image: &Node,
    linker: &StringLinker,
    lookup: Option<&dyn wz_avatar::WzLookup>,
    locations: Option<&Node>,
) -> Option<Value> {
    let (id, tooltip) = mob_tooltip_model(image, linker, lookup, locations)?;
    Some(json!({
        "id": id,
        "name": tooltip.name,
        "id_text": tooltip.id_text,
        "blocks": tooltip.blocks,
        "locations": tooltip.locations,
    }))
}

/// [`mob_tooltip_json`] 의 모델: 몬스터 ID 와 `MobTooltipRenderer` 문자열.
pub(crate) fn mob_tooltip_model(
    image: &Node,
    linker: &StringLinker,
    lookup: Option<&dyn wz_avatar::WzLookup>,
    locations: Option<&Node>,
) -> Option<(i32, wz_avatar::MobTooltip)> {
    let mob = wz_avatar::Mob::create_from_node(image, &[], image, lookup)?;
    let mut entries: Vec<wz_avatar::MobLocationEntry> = Vec::new();
    if let Some(node) = locations {
        for child in node.object_children() {
            let map_id = wz_avatar::chara_node::get_value_i32(Some(child), -1);
            entries.push((child.name.to_string(), (map_id >= 0).then_some(map_id)));
        }
    }
    let mob_name = |id: i32| linker.string_mob.get(&id).map(|sr| sr.name.clone());
    let map_name = |id: i32| linker.string_map.get(&id).map(|sr| sr.name.clone());
    Some((
        mob.id,
        wz_avatar::mob_tooltip(&mob, &mob_name, &entries, &map_name),
    ))
}

/// 몬스터 이미지의 등장 위치 노드(`Etc/MobLocation.img/<id>`). 나뉜 `Etc/*.wz` 와 예전 `Etc.wz` 를
/// 모두 읽는다. 없으면 `None`.
pub(crate) fn mob_locations(
    engine: &Engine,
    ws: &Workspace,
    image: &Node,
    cx: &OpContext,
) -> Result<Option<Node>, AppError> {
    let Some(id) = image
        .name
        .strip_suffix(".img")
        .and_then(|id| id.parse::<i32>().ok())
    else {
        return Ok(None);
    };
    match ws.resolve(engine, &format!("Etc/MobLocation.img/{id}"), cx) {
        Ok(Located::Node { node, .. }) => Ok(Some(node)),
        Ok(_) => Ok(None),
        Err(err) if err.code == crate::ErrorCode::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// 맵 이미지(`100000000.img`)의 `MapTooltipRenderer` 문자열: 거리·맵 이름·설명·BGM·몬스터·NPC.
///
/// 이름표는 맵 ID, 없으면 `info/link` 대상의 것을 쓴다. 맵이 아니면 `None`.
#[must_use]
pub fn map_tooltip_json(image: &Node, linker: &StringLinker) -> Option<Value> {
    let (map, text) = map_tooltip_model(image, linker)?;
    Some(json!({
        "id": map.map_id,
        "link": map.link,
        "barrier": map.barrier,
        "barrier_arc": map.barrier_arc,
        "barrier_aut": map.barrier_aut,
        "map_mark": map.map_mark,
        "bgm": map.bgm,
        "street": text.street,
        "map_name": text.map_name,
        "id_text": text.id_text,
        "desc": text.desc,
        "bgm_text": text.bgm,
        "mobs": text.mobs,
        "npcs": text.npcs,
    }))
}

/// [`map_tooltip_json`] 의 모델: 맵 모델과 `MapTooltipRenderer` 문자열.
pub(crate) fn map_tooltip_model(
    image: &Node,
    linker: &StringLinker,
) -> Option<(wz_avatar::MapModel, wz_avatar::MapTooltipText)> {
    let map = wz_avatar::MapModel::create_from_node(image, &[], image, None)?;
    let sr = linker
        .string_map
        .get(&map.map_id)
        .or_else(|| map.link.and_then(|link| linker.string_map.get(&link)));
    let street = sr.and_then(|sr| sr.street_name.clone());
    let map_name = sr.and_then(|sr| sr.map_name.clone());
    let desc = sr
        .and_then(|sr| sr.values.get("mapDesc").cloned())
        .filter(|s| !s.is_empty());
    let text = map.text(
        street,
        map_name,
        desc,
        &|id| linker.string_mob.get(&id).map(|sr| sr.name.clone()),
        &|id| linker.string_npc.get(&id).map(|sr| sr.name.clone()),
    );
    Some((map, text))
}

fn image_tooltip_meta(summary: &'static str) -> OpMeta {
    OpMeta {
        summary,
        effect: Effect::ReadOnly,
        cost: Cost::Heavy,
        surfaces: Surfaces::ALL,
        needs: Needs::default(),
    }
}

/// `mob.tooltip`.
#[derive(Debug)]
pub struct MobTooltip;

impl Operation for MobTooltip {
    const NAME: &'static str = "mob.tooltip";
    type Input = ImageTooltipInput;
    type Output = ImageTooltipOutput;

    fn meta() -> OpMeta {
        image_tooltip_meta(
            "몬스터 툴팁 문자열(이름·스탯 블록·속성·등장 위치). String·Etc/MobLocation 과 함께 읽는다",
        )
    }

    fn run(
        engine: &Engine,
        input: ImageTooltipInput,
        cx: &OpContext,
    ) -> Result<ImageTooltipOutput, AppError> {
        let ws = Workspace::open(input.root.as_ref())?;
        ws.require_wz("몬스터·NPC 툴팁")?;
        let (node, _) = load_image(engine, input.root.as_ref(), &input.path, cx)?;
        let linker = string_table(engine, &ws, &input.strings, cx)?;
        // `info/link` 는 받은 데이터 루트에서 바로 찾는다. 캐릭터 모델용 `chara_data_root` 처럼
        // `Npc`·`Skill` 폴더까지 요구하지 않는다(`wz mob-tooltip --data` 와 같다).
        let lookup = Some(ws.root())
            .filter(|root| root.is_dir())
            .map(wz_avatar::DataRootLookup::new);
        let lookup = lookup
            .as_ref()
            .map(|lookup| lookup as &dyn wz_avatar::WzLookup);
        // 등장 위치는 작업 공간 가상 경로로 찾는다. 나뉜 `Etc/*.wz` 와 예전 `Etc.wz` 를 모두 읽는다.
        let locations = mob_locations(engine, &ws, &node, cx)?;
        let tooltip =
            mob_tooltip_json(&node, &linker, lookup, locations.as_ref()).ok_or_else(|| {
                AppError::invalid_input(format!(
                    "몬스터 이미지가 아니다(이름이 ID 가 아니거나 필요한 노드가 없다): {}",
                    input.path
                ))
            })?;
        cx.check_cancelled()?;
        Ok(ImageTooltipOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            tooltip,
        })
    }
}

/// `map.tooltip`.
#[derive(Debug)]
pub struct MapTooltip;

impl Operation for MapTooltip {
    const NAME: &'static str = "map.tooltip";
    type Input = ImageTooltipInput;
    type Output = ImageTooltipOutput;

    fn meta() -> OpMeta {
        image_tooltip_meta(
            "맵 툴팁 문자열(거리·맵 이름·설명·BGM·몬스터·NPC). String 과 함께 읽는다",
        )
    }

    fn run(
        engine: &Engine,
        input: ImageTooltipInput,
        cx: &OpContext,
    ) -> Result<ImageTooltipOutput, AppError> {
        let ws = Workspace::open(input.root.as_ref())?;
        ws.require_wz("몬스터·NPC 툴팁")?;
        let (node, _) = load_image(engine, input.root.as_ref(), &input.path, cx)?;
        let linker = string_table(engine, &ws, &input.strings, cx)?;
        let tooltip = map_tooltip_json(&node, &linker).ok_or_else(|| {
            AppError::invalid_input(format!(
                "맵 이미지가 아니다(이름이 9자리 맵 ID 가 아니다): {}",
                input.path
            ))
        })?;
        cx.check_cancelled()?;
        Ok(ImageTooltipOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            tooltip,
        })
    }
}

/// 스킬 노드(`Skill/100.img/skill/1001003`)의 `SkillTooltipRender2` 머리글 문자열: 이름·마스터 레벨·
/// 선행 스킬·설명(과 1레벨 요약)·줄. 이름이 없으면 `(null)`.
#[must_use]
pub fn skill_tooltip_json(skill: &Node, id: i32, linker: &StringLinker) -> Value {
    let sr = linker.string_skill.get(&id);
    let name = sr
        .map(|sr| sr.name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "(null)".into());
    let desc = sr.and_then(|sr| sr.desc.clone());
    let tooltip = wz_db::SkillTooltip::from_node(skill, id, name, desc.clone());
    let desc_summary = desc.as_deref().map(|d| wz_db::parse_skill_summary(d, 1));
    json!({
        "id": id,
        "name": tooltip.name,
        "max_level": tooltip.max_level,
        "pre_bb": tooltip.pre_bb,
        "hyper_stat": tooltip.hyper_stat,
        "req_level": tooltip.req_level,
        "req_skills": tooltip.req_skills,
        "desc": desc,
        "desc_summary": desc_summary,
        "lines": tooltip.lines,
    })
}

/// `skill.tooltip` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillTooltipInput {
    /// 데이터 루트 폴더.
    pub root: String,
    /// 스킬 노드의 가상 경로(`Skill/100.img/skill/1001003`).
    pub path: String,
    /// `String` 이미지들이 있는 가상 경로(기본 `String`).
    #[serde(default = "default_strings")]
    pub strings: String,
}

/// `skill.tooltip`.
#[derive(Debug)]
pub struct SkillTooltip;

impl Operation for SkillTooltip {
    const NAME: &'static str = "skill.tooltip";
    type Input = SkillTooltipInput;
    type Output = ImageTooltipOutput;

    fn meta() -> OpMeta {
        image_tooltip_meta(
            "스킬 툴팁 머리글 문자열(이름·마스터 레벨·선행 스킬·설명·요약). String 이미지와 함께 읽는다",
        )
    }

    fn run(
        engine: &Engine,
        input: SkillTooltipInput,
        cx: &OpContext,
    ) -> Result<ImageTooltipOutput, AppError> {
        let ws = Workspace::open(input.root.as_ref())?;
        ws.require_wz("skill.tooltip")?;
        let segments = workspace::split_path(&input.path)?;
        let not_skill = || {
            AppError::invalid_input(format!(
                "스킬 노드(`<이미지>.img/skill/<ID>`) 경로가 아니다: {}",
                input.path
            ))
        };
        // `<이미지>.img/skill/<숫자 ID>` 자리만 받는다. `SkillTooltip::from_node` 는 없는 필드를
        // 기본값으로 채우므로 `life/0` 같은 숫자 노드도 툴팁처럼 보이게 만든다.
        let id = match segments.as_slice() {
            [.., image, "skill", id] if image.ends_with(".img") => id.parse::<i32>().ok(),
            _ => None,
        }
        .ok_or_else(not_skill)?;
        let Located::Node { node, .. } = ws.resolve(engine, &input.path, cx)? else {
            return Err(not_skill());
        };
        let linker = string_table(engine, &ws, &input.strings, cx)?;
        cx.check_cancelled()?;
        Ok(ImageTooltipOutput {
            path: segments.join("/"),
            tooltip: skill_tooltip_json(&node, id, &linker),
        })
    }
}

/// 퀘스트 이미지(`1000.img`)의 `QuestTooltipRenderer` 핵심 문자열: 이름·설명·레벨 제한·수요·
/// 완료 조건·보상과 요약 줄. 이름이 `<id>.img` 가 아니면 `None`.
#[must_use]
pub fn quest_tooltip_json(image: &Node) -> Option<Value> {
    let quest = wz_avatar::Quest::create_from_node(image, &[], image, None, None)?;
    let lines = quest.summary_lines();
    Some(json!({
        "id": quest.id,
        "name": quest.name,
        "desc": quest.desc,
        "blocked": quest.blocked,
        "lvmin": quest.lvmin,
        "lvmax": quest.lvmax,
        "lv_limit": quest.lv_limit,
        "recommend_except": quest.recommend_except,
        "demand_base": quest.demand_base,
        "check1_npc": quest.check1_npc_id,
        "check1_items": quest.check1_items,
        "check1_infoex": quest.check1_infoex,
        "act1_reward": quest.act1_reward,
        "lines": lines,
    }))
}

/// `quest.tooltip` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuestTooltipInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 퀘스트 이미지 가상 경로(`Quest/QuestData/1000.img`).
    pub path: String,
}

/// `quest.tooltip`.
#[derive(Debug)]
pub struct QuestTooltip;

impl Operation for QuestTooltip {
    const NAME: &'static str = "quest.tooltip";
    type Input = QuestTooltipInput;
    type Output = ImageTooltipOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "퀘스트 툴팁 문자열(이름·설명·레벨 제한·완료 조건·보상과 요약 줄)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: QuestTooltipInput,
        cx: &OpContext,
    ) -> Result<ImageTooltipOutput, AppError> {
        let (node, _) = load_image(engine, input.root.as_ref(), &input.path, cx)?;
        let tooltip = quest_tooltip_json(&node).ok_or_else(|| {
            AppError::invalid_input(format!(
                "퀘스트 이미지(`<숫자 ID>.img`)가 아니다: {}",
                input.path
            ))
        })?;
        Ok(ImageTooltipOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            tooltip,
        })
    }
}
