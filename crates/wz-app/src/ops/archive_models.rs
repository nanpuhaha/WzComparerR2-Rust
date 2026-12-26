//! `archive.models` — WZ 파일 하나의 이미지를 차례로 읽어 도메인 모델을 모은다(#235).
//!
//! `mob.model` 등은 이미지 하나씩이라, 파일 전체를 내는 `wz mob-model` 류가 데몬을 쓰면 이미지마다
//! 왕복하고 링크 캐시도 매번 버린다. 이 연산은 한 호출에서 같은 아카이브·링크 캐시로 끝까지 돈다.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wz_core::dirtree::{node_type, DirBlock};
use wz_core::WzArchive;

use super::model::{
    chara_data_root, gear_model, image_model, item_data_root, item_models, skill_models,
    GearContext, ImageModel,
};
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

/// 모델 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModelKind {
    /// 몬스터(`mob.model`).
    Mob,
    /// NPC(`npc.model`).
    Npc,
    /// 맵(`map.model`).
    Map,
    /// 스킬북의 스킬들(`skill.model`).
    Skill,
    /// 아이템들(`item.model`).
    Item,
    /// 장비(`gear.model`).
    Gear,
}

/// `archive.models` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchiveModelsInput {
    /// WZ 파일 경로(`Data/Mob/_Canvas/_Canvas_000.wz`).
    pub path: String,
    /// 모델 종류.
    pub kind: ModelKind,
    /// 이 이미지만(`8800000.img` 또는 파일 안 경로 `Sub/8800000.img`).
    #[serde(default)]
    pub image: Option<String>,
    /// 최대 모델 수(기본 200).
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// 끝까지 모두. `limit` 은 보지 않는다. 결과가 수십 MB 일 수 있다.
    #[serde(default)]
    pub all: bool,
}

fn default_limit() -> usize {
    200
}

/// `archive.models` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ArchiveModelsOutput {
    /// 이미지 순서대로 `{ "image": 이름, "<종류>": 모델 }`. 종류 이름은 `mob`·`npc`·`map`·`gear` 이고,
    /// 스킬·아이템은 이미지마다 `skills`·`items` 배열이다. 그 종류가 아닌 이미지는 없다.
    pub rows: Vec<Value>,
    /// `limit` 에 닿아 더 있을 수 있으면 true.
    pub truncated: bool,
}

/// `archive.models`.
#[derive(Debug)]
pub struct ArchiveModels;

impl Operation for ArchiveModels {
    const NAME: &'static str = "archive.models";
    const FILESYSTEM_FIELDS: &'static [&'static str] = &["path"];
    type Input = ArchiveModelsInput;
    type Output = ArchiveModelsOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "WZ 파일 하나의 모든 이미지에서 몬스터·NPC·맵·스킬·아이템·장비 모델을 모은다. 이미지 하나면 mob.model 등",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ArchiveModelsInput,
        cx: &OpContext,
    ) -> Result<ArchiveModelsOutput, AppError> {
        let limit = if input.all { usize::MAX } else { input.limit };
        archive_models(
            engine,
            input.path.as_ref(),
            input.kind,
            input.image.as_deref(),
            limit,
            cx,
        )
    }
}

/// `archive.models` 와 `wz mob-model`·`npc-model`·`map-model`·`skill-model`·`items-model`·`gear-model` 이
/// 함께 쓰는 모으기. `image` 는 파일 안 경로나 마지막 이름이고, 결과의 `image` 는 준 그대로다.
///
/// # Errors
///
/// 파일을 열지 못하거나, (`limit` 이 0 이 아닌데) `image` 가 없거나, 이미지를 읽지 못하거나, 취소되면 [`AppError`].
pub fn archive_models(
    engine: &Engine,
    path: &Path,
    kind: ModelKind,
    image: Option<&str>,
    limit: usize,
    cx: &OpContext,
) -> Result<ArchiveModelsOutput, AppError> {
    if path.is_dir() {
        return Err(AppError::invalid_input(format!(
            "WZ 파일 경로여야 한다: {}",
            path.display()
        )));
    }
    let archive = engine.archive(path, 0)?;
    let entries = image_entries(&archive)?;
    cx.check_cancelled()?;
    if limit == 0 {
        // 하나도 내지 않으므로 `image` 를 찾지 않는다(예전 `--limit 0` 과 같다).
        return Ok(ArchiveModelsOutput {
            rows: Vec::new(),
            truncated: true,
        });
    }
    // 데이터 루트는 위 폴더에서 찾는다. 상대 경로면 작업 폴더에 따라 달라지므로 절대 경로로 본다.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    // 이미지마다 새로 만들지 않고 하나를 살려 캐시를 나눈다.
    let lookup = matches!(kind, ModelKind::Mob | ModelKind::Npc | ModelKind::Map)
        .then(|| chara_data_root(engine, &path, cx).map(wz_avatar::DataRootLookup::new))
        .flatten();
    let lookup = lookup.as_ref().map(|l| l as &dyn wz_avatar::WzLookup);
    // 장비 표도 한 번만 읽는다.
    let gear_cx = if kind == ModelKind::Gear {
        GearContext::load(item_data_root(engine, &path, cx).as_deref())
    } else {
        GearContext::default()
    };

    let images: Vec<(&str, u64)> = match image {
        Some(name) => vec![(name, find(&entries, name)?)],
        None => entries
            .iter()
            .map(|(name, at)| (name.as_str(), *at))
            .collect(),
    };
    let mut remaining = limit;
    let mut rows = Vec::new();
    for (name, offset) in images {
        if remaining == 0 {
            return Ok(ArchiveModelsOutput {
                rows,
                truncated: true,
            });
        }
        cx.check_cancelled()?;
        let mut node = archive.parse_image_at(offset)?;
        // 모델은 루트 이름(`<id>.img`)에서 ID 를 읽는다.
        node.name = Arc::from(last_segment(name));
        let row = |model: Value, key: &str| json!({ "image": name, key: model });
        let single = |kind| image_model(kind, &node, lookup);
        let (model, key, truncated) = match kind {
            ModelKind::Mob => (single(ImageModel::Mob), "mob", false),
            ModelKind::Npc => (single(ImageModel::Npc), "npc", false),
            ModelKind::Map => (single(ImageModel::Map), "map", false),
            ModelKind::Gear => (gear_model(&node, &gear_cx), "gear", false),
            ModelKind::Skill | ModelKind::Item => {
                let (key, (models, truncated)) = if kind == ModelKind::Skill {
                    ("skills", skill_models(&node, None, remaining))
                } else {
                    ("items", item_models(&node, None, remaining))
                };
                remaining -= models.len();
                if !models.is_empty() {
                    rows.push(row(Value::Array(models), key));
                }
                (None, key, truncated)
            }
        };
        if let Some(model) = model {
            rows.push(row(model, key));
            remaining -= 1;
        }
        if truncated {
            return Ok(ArchiveModelsOutput {
                rows,
                truncated: true,
            });
        }
    }
    cx.check_cancelled()?;
    Ok(ArchiveModelsOutput {
        rows,
        truncated: false,
    })
}

/// 파일 안 이미지의 (경로, 위치). 하위 디렉터리 블록은 디렉터리 엔트리 순서대로 이어진다.
fn image_entries(archive: &WzArchive) -> Result<Vec<(String, u64)>, AppError> {
    fn collect(
        block: &DirBlock,
        blocks: &mut std::slice::Iter<'_, DirBlock>,
        prefix: &str,
        out: &mut Vec<(String, u64)>,
    ) {
        for entry in &block.entries {
            let Some(name) = entry.name.as_deref() else {
                continue;
            };
            let full = if prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{prefix}/{name}")
            };
            if entry.node_type == node_type::DIRECTORY {
                if let Some(sub) = blocks.next() {
                    collect(sub, blocks, &full, out);
                }
            } else if let Some(offset) = entry.offset {
                out.push((full, offset));
            }
        }
    }
    let tree = archive.read_tree()?;
    let mut entries = Vec::new();
    collect(&tree.root, &mut tree.blocks.iter(), "", &mut entries);
    Ok(entries)
}

/// 파일 안 경로나 마지막 이름이 `name` 인 첫 이미지의 위치.
fn find(entries: &[(String, u64)], name: &str) -> Result<u64, AppError> {
    entries
        .iter()
        .find(|(entry, _)| entry == name || last_segment(entry) == name)
        .map(|(_, offset)| *offset)
        .ok_or_else(|| AppError::not_found(format!("이미지를 찾을 수 없습니다: {name}")))
}

fn last_segment(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
