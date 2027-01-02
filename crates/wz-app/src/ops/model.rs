//! `mob.model`·`npc.model`·`map.model`·`skill.model`·`item.model`·`gear.model` — 도메인 모델(#64).
//!
//! 원본 `Mob`/`Npc`/`Map`/`Skill.CreateFromNode` 의 이식(`wz-avatar`)을 그대로 부른다. CLI 의
//! `wz mob-model` 등도 같은 함수([`image_model`]·[`skill_models`])를 쓴다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use wz_core::image::Node;
use wz_unity::classic::ClassicSource;

use crate::workspace::{self, Located, UnityAt, Workspace};
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

/// 이미지 하나가 곧 모델 하나인 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageModel {
    /// 몬스터(`Mob/<id>.img`).
    Mob,
    /// NPC(`Npc/<id>.img`).
    Npc,
    /// 맵(`Map/Map/Map<n>/<id>.img`).
    Map,
}

impl ImageModel {
    fn label(self) -> &'static str {
        match self {
            Self::Mob => "몬스터",
            Self::Npc => "NPC",
            Self::Map => "맵",
        }
    }
}

/// `Mob`·`Npc`·`Skill` 폴더(또는 그 팩)가 함께 있는 데이터 루트. 링크(`info/link`)를 다른 이미지에서 찾을 때 쓴다.
/// `path` 가 그런 폴더면 그것, 아니면 위로 올라가며 찾는다(`wz mob-model` 과 같다).
#[must_use]
pub fn chara_data_root(engine: &Engine, path: &Path, cx: &OpContext) -> Option<PathBuf> {
    data_root_with(engine, path, &["Mob", "Npc", "Skill"], cx)
}

/// `folders` 를 실제 폴더로든 `Packs` 의 트리로든 모두 가진 가장 가까운 폴더. 팩은 파일 이름이
/// 폴더 이름과 다를 수 있어 트리를 본다. 폴더가 모두 있으면 팩을 읽지 않는다.
fn data_root_with(
    engine: &Engine,
    path: &Path,
    folders: &[&str],
    cx: &OpContext,
) -> Option<PathBuf> {
    path.ancestors()
        .find(|dir| {
            folders.iter().all(|folder| {
                dir.join(folder).is_dir()
                    || engine
                        .packs(dir, cx)
                        .is_ok_and(|packs| packs.may_have_dir(folder))
            })
        })
        .map(Path::to_path_buf)
}

/// 이미지 루트 노드(`name` 이 `<id>.img`)에서 모델 JSON. 그 종류의 이미지가 아니면 `None`.
///
/// `lookup` 은 `info/link` 등 다른 이미지를 찾는 데 쓴다. 여러 이미지를 차례로 처리하면 같은
/// [`wz_avatar::DataRootLookup`] 을 넘겨 그 캐시(아카이브·인덱스·파싱한 이미지)를 살린다.
#[must_use]
pub fn image_model(
    kind: ImageModel,
    image: &Node,
    lookup: Option<&dyn wz_avatar::WzLookup>,
) -> Option<Value> {
    match kind {
        ImageModel::Mob => wz_avatar::Mob::create_from_node(image, &[], image, lookup)
            .map(|mob| wz_avatar::mob_model_json(&mob)),
        ImageModel::Npc => wz_avatar::Npc::create_from_node(image, &[], image, lookup)
            .map(|npc| wz_avatar::npc_model_json(&npc)),
        ImageModel::Map => wz_avatar::MapModel::create_from_node(image, &[], image, lookup)
            .map(|map| wz_avatar::map_model_json(&map)),
    }
}

/// 스킬북 이미지(`100.img`)의 `skill/<id>` 모델들. `only` 가 있으면 그 ID 하나만, `limit` 개까지.
/// 돌려주는 둘째 값은 `limit` 에 걸려 남은 것이 있었는지다.
#[must_use]
pub fn skill_models(image: &Node, only: Option<&str>, limit: usize) -> (Vec<Value>, bool) {
    let mut out = Vec::new();
    let Some(skills) = image
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "skill")
    else {
        return (out, false);
    };
    for node in skills.object_children() {
        if only.is_some_and(|id| node.name.as_ref() != id) {
            continue;
        }
        let base = ["skill".to_owned(), node.name.to_string()];
        let Some(skill) = wz_avatar::Skill::create_from_node(image, &base, node) else {
            continue;
        };
        if out.len() == limit {
            return (out, true);
        }
        out.push(wz_avatar::skill_model_json(&skill));
    }
    (out, false)
}

/// `Item`·`Etc` 폴더가 함께 있는 데이터 루트. 장비의 `ItemOption.img` 등을 읽을 때 쓴다.
/// `path` 가 그런 폴더면 그것, 아니면 위로 올라가며 찾는다(`wz gear-model` 과 같다).
#[must_use]
pub fn item_data_root(engine: &Engine, path: &Path, cx: &OpContext) -> Option<PathBuf> {
    data_root_with(engine, path, &["Item", "Etc"], cx)
}

/// 이미지 안의 아이템 후보: 이름이 ID 인 이미지(`5000000.img`)에 `info` 가 있으면 이미지 자체,
/// 아니면 이미지의 자식들(`0200.img/02000000` …).
fn item_candidates(image: &Node) -> Vec<(&Node, Vec<String>)> {
    let single = image
        .name
        .strip_suffix(".img")
        .is_some_and(|id| id.parse::<i32>().is_ok())
        && image
            .object_children()
            .iter()
            .any(|c| c.name.as_ref() == "info");
    if single {
        vec![(image, Vec::new())]
    } else {
        image
            .object_children()
            .iter()
            .map(|node| (node, vec![node.name.to_string()]))
            .collect()
    }
}

/// 아이템 이미지의 `Item` 모델들. `only` 가 있으면 그 노드 이름(`02000000`, 이미지 자체면
/// `5000000.img` 의 `5000000`) 하나만, `limit` 개까지. 둘째 값은 `limit` 에 걸려 남은 것이 있었는지다.
#[must_use]
pub fn item_models(image: &Node, only: Option<&str>, limit: usize) -> (Vec<Value>, bool) {
    let mut out = Vec::new();
    for (node, base) in item_candidates(image) {
        let name = node.name.strip_suffix(".img").unwrap_or(&node.name);
        if only.is_some_and(|id| name != id) {
            continue;
        }
        let Some(item) = wz_avatar::Item::create_from_node(image, &base, node) else {
            continue;
        };
        if out.len() == limit {
            return (out, true);
        }
        out.push(wz_avatar::item_model_json(&item));
    }
    (out, false)
}

/// 장비 모델에 필요한 데이터 루트의 표(`ItemOption.img` 등, 운명 무기, 아스트라 보조무기).
/// 여러 장비를 처리할 때 한 번만 읽는다.
#[derive(Debug, Default)]
pub struct GearContext {
    deps: wz_avatar::GearDeps,
    destiny: BTreeMap<i32, Vec<i32>>,
    astra: BTreeMap<i32, wz_avatar::AstraSubWeaponInfo>,
}

impl GearContext {
    /// 데이터 루트에서 읽는다. 없으면 빈 표다(그 분기는 건너뛴다).
    #[must_use]
    pub fn load(data_root: Option<&Path>) -> Self {
        let Some(root) = data_root else {
            return Self::default();
        };
        Self {
            deps: wz_avatar::GearDeps::load(root),
            destiny: wz_avatar::load_destiny_weapons(root),
            astra: wz_avatar::load_astra_sub_weapons(root),
        }
    }
}

/// 장비 이미지(`01302000.img`)의 `Gear` 모델. 장비가 아니면 `None`.
#[must_use]
pub fn gear_model(image: &Node, cx: &GearContext) -> Option<Value> {
    wz_avatar::Gear::create_from_node(image, &[], image, &cx.deps)
        .map(|gear| wz_avatar::gear_model_json(&gear, &cx.destiny, &cx.astra))
}

/// 모델이 다른 이미지(`info/link` 등)를 찾을 곳.
pub(crate) enum ModelLookup {
    None,
    /// WZ 데이터 루트(`Mob`·`Npc`·`Skill` 폴더가 있는 곳).
    DataRoot(PathBuf),
    /// Classic World(Unity) 폴더. 링크 이미지도 같은 카탈로그에서 찾는다.
    Unity(Arc<ClassicSource>),
}

impl ModelLookup {
    /// 모델 빌더에 넘길 찾기. `slot` 은 그 값을 담아 둘 자리다.
    fn as_lookup<'a, 'e: 'a>(
        &self,
        engine: &'e Engine,
        cx: &'e OpContext,
        slot: &'a mut Option<Box<dyn wz_avatar::WzLookup + 'e>>,
    ) -> Option<&'a dyn wz_avatar::WzLookup> {
        *slot = match self {
            Self::None => None,
            Self::DataRoot(root) => Some(Box::new(workspace::data_root_lookup(engine, root, cx))),
            Self::Unity(source) => Some(Box::new(UnityLookup {
                source: Arc::clone(source),
            })),
        };
        slot.as_deref().map(|lookup| lookup as _)
    }
}

/// Classic World(Unity) 카탈로그에서 다른 이미지를 찾는다(`DataRootLookup` 의 Unity 판).
/// 마디·정보는 픽셀 없이 WZJS 트리로 답하고, 그림 크기는 프레임을 고를 때(`find_image`)나
/// 캔버스 하나를 물을 때(`find_png`)만 푼다.
struct UnityLookup {
    source: Arc<ClassicSource>,
}

impl UnityLookup {
    /// `Mob/0100100.img/stand/0` → (이미지 위치, 이미지 안 경로).
    fn locate<'p>(&self, path: &'p str) -> Option<(UnityAt, Vec<&'p str>)> {
        let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        let i = parts.iter().position(|p| p.ends_with(".img"))?;
        let at = super::unity_ws::resolve(Arc::clone(&self.source), &parts[..=i].join("/")).ok()?;
        Some((at, parts[i + 1..].to_vec()))
    }

    /// 픽셀 없는 트리에서 `rest` 마디(같은 이름이면 첫 것).
    fn node(at: &UnityAt, rest: &[&str]) -> Option<Node> {
        let mut root = super::unity_ws::image_tree(at).ok()??;
        super::unity_ws::keep_first_siblings(&mut root);
        let mut cur = &root;
        for part in rest {
            cur = workspace::named_child(cur, part)?;
        }
        Some(cur.clone())
    }
}

impl wz_avatar::WzLookup for UnityLookup {
    fn find_png(&self, path: &str) -> Option<wz_core::image::PngRef> {
        let (at, rest) = self.locate(path)?;
        let mut node = Self::node(&at, &rest)?;
        let full = std::iter::once(at.path.as_str())
            .chain(rest.iter().copied())
            .collect::<Vec<_>>()
            .join("/");
        super::unity_ws::size_canvas(&at.source, &full, &mut node);
        match node.value {
            Some(wz_core::image::ImageValue::Png(png)) => Some(png),
            _ => None,
        }
    }

    fn find_image(&self, path: &str) -> Option<Node> {
        let (at, rest) = self.locate(path)?;
        if !rest.is_empty() {
            return None;
        }
        super::unity_ws::image_tree_sized(&at).ok()?
    }

    fn find_node(&self, path: &str) -> Option<Node> {
        let (at, rest) = self.locate(path)?;
        Self::node(&at, &rest)
    }
}

/// 데이터 루트 `root` 의 이미지 `path`(`Map/Map/Map1/100000000.img`)를 파싱한다.
///
/// # Errors
///
/// 경로가 없거나 이미지가 아니거나 읽지 못하면 [`AppError`].
pub fn read_image(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
) -> Result<Node, AppError> {
    load_image(engine, root, path, cx).map(|(node, _)| node)
}

/// 가상 경로의 이미지를 읽고 루트 이름을 `<id>.img` 로 맞춘다(모델은 이름에서 ID 를 읽는다).
/// Classic World(Unity) 데이터 루트면 WZJS 이미지를 같은 노드 트리로 옮긴다(픽셀은 풀지 않아
/// 캔버스는 0×0 표지, 같은 이름 형제는 첫 것만).
pub(crate) fn load_image(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
) -> Result<(Node, ModelLookup), AppError> {
    load_image_with(engine, root, path, cx, false)
}

/// `sized` 면 Unity 캔버스에 그림 크기를 채운다(몬스터·NPC 모델의 프레임 고르기용).
fn load_image_with(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
    sized: bool,
) -> Result<(Node, ModelLookup), AppError> {
    let ws = Workspace::open(root)?;
    let not_image = || AppError::invalid_input(format!("이미지(`<id>.img`) 경로가 아니다: {path}"));
    let (mut node, lookup) = match ws.resolve(engine, path, cx)? {
        Located::Image(image) => (
            workspace::parse(&image)?,
            chara_data_root(engine, ws.root(), cx).map_or(ModelLookup::None, ModelLookup::DataRoot),
        ),
        // Classic World(Unity) WZJS 이미지도 같은 노드로 읽는다(#173).
        Located::Unity(at) => {
            let node = if sized {
                super::unity_ws::image_tree_sized(&at)?
            } else {
                super::unity_ws::image_tree(&at)?.map(|mut node| {
                    super::unity_ws::keep_first_siblings(&mut node);
                    node
                })
            };
            (
                node.ok_or_else(not_image)?,
                ModelLookup::Unity(Arc::clone(&at.source)),
            )
        }
        _ => return Err(not_image()),
    };
    let name = workspace::split_path(path)?.last().copied().unwrap_or("");
    node.name = name.into();
    cx.check_cancelled()?;
    Ok((node, lookup))
}

/// 모델 연산 입력(몬스터·NPC·맵).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageModelInput {
    /// 데이터 루트 폴더 또는 WZ 파일. 데이터 루트면 `info/link` 를 다른 이미지에서 따라간다.
    pub root: String,
    /// 이미지 가상 경로(`Mob/8645262.img`, `Npc/0002000.img`, `Map/Map/Map1/100000000.img`).
    pub path: String,
}

/// 모델 연산 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ImageModelOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 모델 필드 전부(`wz mob-model` 등의 한 항목과 같다).
    pub model: Value,
}

fn run_image_model(
    kind: ImageModel,
    engine: &Engine,
    input: &ImageModelInput,
    cx: &OpContext,
) -> Result<ImageModelOutput, AppError> {
    // 맵 모델은 정보만 읽으니 Unity 그림을 풀지 않는다. 몬스터·NPC 는 프레임 크기로 고른다.
    let sized = !matches!(kind, ImageModel::Map);
    let (node, lookup) = load_image_with(engine, input.root.as_ref(), &input.path, cx, sized)?;
    let mut slot = None;
    let lookup = lookup.as_lookup(engine, cx, &mut slot);
    let model = image_model(kind, &node, lookup).ok_or_else(|| {
        AppError::invalid_input(format!(
            "{} 이미지가 아니다(이름이 ID 가 아니거나 필요한 노드가 없다): {}",
            kind.label(),
            input.path
        ))
    })?;
    cx.check_cancelled()?;
    Ok(ImageModelOutput {
        path: workspace::split_path(&input.path)?.join("/"),
        model,
    })
}

fn model_meta(summary: &'static str) -> OpMeta {
    OpMeta {
        summary,
        effect: Effect::ReadOnly,
        cost: Cost::Seconds,
        surfaces: Surfaces::ALL,
        needs: Needs::default(),
    }
}

/// `mob.model`.
#[derive(Debug)]
pub struct MobModel;

impl Operation for MobModel {
    const NAME: &'static str = "mob.model";
    type Input = ImageModelInput;
    type Output = ImageModelOutput;

    fn meta() -> OpMeta {
        model_meta("몬스터 이미지의 모델(Mob.CreateFromNode: 레벨·HP·속성·액션 …)")
    }

    fn run(
        engine: &Engine,
        input: ImageModelInput,
        cx: &OpContext,
    ) -> Result<ImageModelOutput, AppError> {
        run_image_model(ImageModel::Mob, engine, &input, cx)
    }
}

/// `npc.model`.
#[derive(Debug)]
pub struct NpcModel;

impl Operation for NpcModel {
    const NAME: &'static str = "npc.model";
    type Input = ImageModelInput;
    type Output = ImageModelOutput;

    fn meta() -> OpMeta {
        model_meta("NPC 이미지의 모델(Npc.CreateFromNode: 링크·액션·대사 …)")
    }

    fn run(
        engine: &Engine,
        input: ImageModelInput,
        cx: &OpContext,
    ) -> Result<ImageModelOutput, AppError> {
        run_image_model(ImageModel::Npc, engine, &input, cx)
    }
}

/// `map.model`.
#[derive(Debug)]
pub struct MapModel;

impl Operation for MapModel {
    const NAME: &'static str = "map.model";
    type Input = ImageModelInput;
    type Output = ImageModelOutput;

    fn meta() -> OpMeta {
        model_meta("맵 이미지의 모델(Map.CreateFromNode: 이름표·포탈·생명체·제한 …)")
    }

    fn run(
        engine: &Engine,
        input: ImageModelInput,
        cx: &OpContext,
    ) -> Result<ImageModelOutput, AppError> {
        run_image_model(ImageModel::Map, engine, &input, cx)
    }
}

/// `skill.model` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillModelInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 스킬북 이미지 가상 경로(`Skill/100.img`).
    pub path: String,
    /// 이 스킬 ID(`1001003`) 하나만.
    #[serde(default)]
    pub id: Option<String>,
    /// 최대 개수(1~5000, 기본 200).
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 5000))]
    pub limit: usize,
}

fn default_limit() -> usize {
    200
}

/// `skill.model` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SkillModelOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 스킬 모델들(`wz skill-model` 의 `skills` 와 같다).
    pub skills: Vec<Value>,
    /// `limit` 에 걸려 더 있으면 true.
    pub truncated: bool,
}

/// `skill.model`.
#[derive(Debug)]
pub struct SkillModel;

impl Operation for SkillModel {
    const NAME: &'static str = "skill.model";
    type Input = SkillModelInput;
    type Output = SkillModelOutput;

    fn meta() -> OpMeta {
        model_meta("스킬북 이미지의 스킬 모델(Skill.CreateFromNode). id 로 하나만, limit 개까지")
    }

    fn run(
        engine: &Engine,
        input: SkillModelInput,
        cx: &OpContext,
    ) -> Result<SkillModelOutput, AppError> {
        if !(1..=5000).contains(&input.limit) {
            return Err(AppError::invalid_input(format!(
                "limit 는 1~5000 이어야 한다: {}",
                input.limit
            )));
        }
        let (node, _) = load_image(engine, input.root.as_ref(), &input.path, cx)?;
        let (skills, truncated) = skill_models(&node, input.id.as_deref(), input.limit);
        if let Some(id) = &input.id {
            if skills.is_empty() {
                return Err(AppError::not_found(format!(
                    "스킬이 없다: {}/skill/{id}",
                    input.path
                )));
            }
        }
        cx.check_cancelled()?;
        Ok(SkillModelOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            skills,
            truncated,
        })
    }
}

/// `item.model` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemModelInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 아이템 이미지 가상 경로(`Item/Consume/0200.img`, `Item/Pet/5000000.img`).
    pub path: String,
    /// 이 아이템 ID(`02000000`) 하나만.
    #[serde(default)]
    pub id: Option<String>,
    /// 최대 개수(1~5000, 기본 200).
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 5000))]
    pub limit: usize,
}

/// `item.model` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ItemModelOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 아이템 모델들(`wz items-model` 의 `items` 와 같다).
    pub items: Vec<Value>,
    /// `limit` 에 걸려 더 있으면 true.
    pub truncated: bool,
}

/// `item.model`.
#[derive(Debug)]
pub struct ItemModel;

impl Operation for ItemModel {
    const NAME: &'static str = "item.model";
    type Input = ItemModelInput;
    type Output = ItemModelOutput;

    fn meta() -> OpMeta {
        model_meta("아이템 이미지의 Item 모델(Item.CreateFromNode). id 로 하나만, limit 개까지")
    }

    fn run(
        engine: &Engine,
        input: ItemModelInput,
        cx: &OpContext,
    ) -> Result<ItemModelOutput, AppError> {
        if !(1..=5000).contains(&input.limit) {
            return Err(AppError::invalid_input(format!(
                "limit 는 1~5000 이어야 한다: {}",
                input.limit
            )));
        }
        let (node, _) = load_image(engine, input.root.as_ref(), &input.path, cx)?;
        let (items, truncated) = item_models(&node, input.id.as_deref(), input.limit);
        if items.is_empty() {
            return Err(match &input.id {
                Some(id) => AppError::not_found(format!("아이템이 없다: {}/{id}", input.path)),
                None => AppError::invalid_input(format!("아이템 이미지가 아니다: {}", input.path)),
            });
        }
        cx.check_cancelled()?;
        Ok(ItemModelOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            items,
            truncated,
        })
    }
}

/// `gear.model`.
#[derive(Debug)]
pub struct GearModel;

impl Operation for GearModel {
    const NAME: &'static str = "gear.model";
    type Input = ImageModelInput;
    type Output = ImageModelOutput;

    fn meta() -> OpMeta {
        model_meta(
            "장비 이미지의 Gear 모델(Gear.CreateFromNode: 요구치·옵션·잠재·강화 …). \
             데이터 루트면 ItemOption 등도 읽는다",
        )
    }

    fn run(
        engine: &Engine,
        input: ImageModelInput,
        cx: &OpContext,
    ) -> Result<ImageModelOutput, AppError> {
        let ws = Workspace::open(input.root.as_ref())?;
        let (node, _) = load_image(engine, input.root.as_ref(), &input.path, cx)?;
        let gear_cx = GearContext::load(item_data_root(engine, ws.root(), cx).as_deref());
        cx.check_cancelled()?;
        let model = gear_model(&node, &gear_cx).ok_or_else(|| {
            AppError::invalid_input(format!(
                "장비 이미지가 아니다(이름이 장비 ID 가 아니다): {}",
                input.path
            ))
        })?;
        Ok(ImageModelOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            model,
        })
    }
}
