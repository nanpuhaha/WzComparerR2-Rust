//! `mob.model`·`npc.model`·`map.model`·`skill.model` — 도메인 모델(#64).
//!
//! 원본 `Mob`/`Npc`/`Map`/`Skill.CreateFromNode` 의 이식(`wz-avatar`)을 그대로 부른다. CLI 의
//! `wz mob-model` 등도 같은 함수([`image_model`]·[`skill_models`])를 쓴다.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use wz_core::image::Node;

use crate::workspace::{self, Located, Workspace};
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

/// `Mob`·`Npc`·`Skill` 폴더가 함께 있는 데이터 루트. 링크(`info/link`)를 다른 이미지에서 찾을 때 쓴다.
/// `path` 가 그런 폴더면 그것, 아니면 위로 올라가며 찾는다(`wz mob-model` 과 같다).
#[must_use]
pub fn chara_data_root(path: &Path) -> Option<PathBuf> {
    path.ancestors().find_map(|dir| {
        (dir.join("Mob").is_dir() && dir.join("Npc").is_dir() && dir.join("Skill").is_dir())
            .then(|| dir.to_path_buf())
    })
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

/// 가상 경로의 이미지를 읽고 루트 이름을 `<id>.img` 로 맞춘다(모델은 이름에서 ID 를 읽는다).
fn load_image(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
) -> Result<(Node, Option<PathBuf>), AppError> {
    let ws = Workspace::open(root)?;
    let Located::Image(image) = ws.resolve(engine, path, cx)? else {
        return Err(AppError::invalid_input(format!(
            "이미지(`<id>.img`) 경로가 아니다: {path}"
        )));
    };
    let mut node = workspace::parse(&image)?;
    let name = workspace::split_path(path)?.last().copied().unwrap_or("");
    node.name = name.into();
    cx.check_cancelled()?;
    Ok((node, chara_data_root(ws.root())))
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
    let (node, data_root) = load_image(engine, input.root.as_ref(), &input.path, cx)?;
    let lookup = data_root.map(wz_avatar::DataRootLookup::new);
    let lookup = lookup
        .as_ref()
        .map(|lookup| lookup as &dyn wz_avatar::WzLookup);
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
