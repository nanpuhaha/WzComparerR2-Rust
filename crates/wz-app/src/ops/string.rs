//! `string.lookup` — `String.wz` 이름표(아이템·장비·스킬·맵·몬스터·NPC)를 ID나 이름으로 찾는다.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_db::linker::{StringLinker, StringResult};
use wz_db::Arena;

use crate::workspace::{self, Located, Workspace};
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 1000;

fn default_limit() -> usize {
    DEFAULT_LIMIT
}

fn default_path() -> String {
    "String".to_owned()
}

/// 이름표 종류. `String.wz` 의 이미지 묶음과 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StringKind {
    /// 소비·설치·기타·캐시·펫 아이템(`Consume.img` 등).
    Item,
    /// 장비(`Eqp.img`).
    Eqp,
    /// 스킬(`Skill.img`).
    Skill,
    /// 맵(`Map.img`).
    Map,
    /// 몬스터(`Mob.img`).
    Mob,
    /// NPC(`Npc.img`).
    Npc,
}

impl StringKind {
    const ALL: [Self; 6] = [
        Self::Item,
        Self::Eqp,
        Self::Skill,
        Self::Map,
        Self::Mob,
        Self::Npc,
    ];

    fn table(self, linker: &StringLinker) -> &BTreeMap<i32, StringResult> {
        match self {
            Self::Item => &linker.string_item,
            Self::Eqp => &linker.string_eqp,
            Self::Skill => &linker.string_skill,
            Self::Map => &linker.string_map,
            Self::Mob => &linker.string_mob,
            Self::Npc => &linker.string_npc,
        }
    }
}

/// `string.lookup` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookupInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// `String` 이미지들이 있는 가상 경로(기본 `String`). 루트가 `String.wz` 파일 하나면 `""`.
    #[serde(default = "default_path")]
    pub path: String,
    /// 찾을 종류. 없으면 item → eqp → skill → map → mob → npc 순서로 모두 본다. `id`·`name_contains`
    /// 없이 이것만 주면 그 종류를 ID 순서로 `limit` 개까지 준다.
    #[serde(default)]
    pub kind: Option<StringKind>,
    /// 이 ID 하나만 찾는다.
    #[serde(default)]
    pub id: Option<i32>,
    /// 이름에 이 문자열이 들어 있는 것을 찾는다(대소문자 무시).
    #[serde(default)]
    pub name_contains: Option<String>,
    /// 최대 결과 수(1~1000, 기본 50).
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: usize,
}

/// 찾은 이름표 하나.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct StringMatch {
    /// 종류.
    pub kind: StringKind,
    /// ID.
    pub id: i32,
    /// 이름.
    pub name: String,
    /// 설명.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    /// 거리 이름(맵).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub street_name: Option<String>,
    /// 맵 이름(맵).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_name: Option<String>,
    /// `String` 안 위치(`Eqp.img/Eqp/Weapon/1302000`).
    pub full_path: String,
}

/// `string.lookup` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct LookupOutput {
    /// 찾은 이름표(종류 순서, 종류 안에서는 ID 순서).
    pub matches: Vec<StringMatch>,
    /// limit 에 닿아 더 있을 수 있으면 true.
    pub truncated: bool,
}

/// `string.lookup`: ID나 이름으로 이름표 찾기.
#[derive(Debug)]
pub struct StringLookup;

impl Operation for StringLookup {
    const NAME: &'static str = "string.lookup";
    type Input = LookupInput;
    type Output = LookupOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "String.wz 이름표(아이템·장비·스킬·맵·몬스터·NPC)를 ID나 이름으로 찾기",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(engine: &Engine, input: LookupInput, cx: &OpContext) -> Result<LookupOutput, AppError> {
        if input.limit == 0 || input.limit > MAX_LIMIT {
            return Err(AppError::invalid_input(format!(
                "limit 는 1~{MAX_LIMIT} 이어야 한다: {}",
                input.limit
            )));
        }
        let needle = input.name_contains.as_ref().map(|n| n.to_lowercase());
        let whole_kind = input.kind.is_some() && needle.is_none();
        if input.id.is_none() && !whole_kind && needle.as_deref().is_none_or(str::is_empty) {
            return Err(AppError::invalid_input(
                "id 나 name_contains 가 필요하다(kind 만 주면 그 종류를 ID 순서로 모두)",
            ));
        }
        let ws = Workspace::open(input.root.as_ref())?;
        ws.require_wz("string.lookup")?;
        let linker = string_table(engine, &ws, &input.path, cx)?;

        let kinds: Vec<StringKind> = input.kind.map_or(StringKind::ALL.to_vec(), |k| vec![k]);
        let mut matches = Vec::new();
        let mut truncated = false;
        'kinds: for kind in kinds {
            let table = kind.table(&linker);
            let hits: Box<dyn Iterator<Item = (&i32, &StringResult)>> = match input.id {
                Some(id) => Box::new(table.get_key_value(&id).into_iter()),
                None => Box::new(table.iter()),
            };
            for (&id, sr) in hits {
                if let Some(needle) = &needle {
                    if !sr.name.to_lowercase().contains(needle.as_str()) {
                        continue;
                    }
                }
                if matches.len() == input.limit {
                    truncated = true;
                    break 'kinds;
                }
                matches.push(StringMatch {
                    kind,
                    id,
                    name: sr.name.clone(),
                    desc: sr.desc.clone(),
                    street_name: sr.street_name.clone(),
                    map_name: sr.map_name.clone(),
                    full_path: sr.full_path.clone(),
                });
            }
        }
        cx.check_cancelled()?;
        Ok(LookupOutput { matches, truncated })
    }
}

/// `path` 아래 이미지들로 문자열 테이블을 만든다. 같은 파일이면 [`Engine`] 이 들고 있던 것을 쓴다.
pub(crate) fn string_table(
    engine: &Engine,
    ws: &Workspace,
    path: &str,
    cx: &OpContext,
) -> Result<Arc<StringLinker>, AppError> {
    let at = ws.resolve(engine, path, cx)?;
    if !matches!(at, Located::Dir(_)) {
        return Err(AppError::invalid_input(format!(
            "path 는 String 이미지들이 있는 디렉터리여야 한다: {path}"
        )));
    }
    let images = workspace::dir_images(engine, &at, cx)?;
    if images.is_empty() {
        return Err(AppError::not_found(format!(
            "`{path}` 아래에 이미지가 없다"
        )));
    }
    let mut archives: Vec<Arc<wz_core::WzArchive>> = Vec::new();
    for (_, image) in &images {
        if !archives.iter().any(|a| Arc::ptr_eq(a, &image.archive)) {
            archives.push(Arc::clone(&image.archive));
        }
    }
    let key = format!(
        "{}\u{0}{}",
        ws.root().display(),
        workspace::split_path(path)?.join("/")
    );
    engine.string_table(&key, &archives, || {
        let mut arena = Arena::with_root("");
        let root = arena.root();
        for (name, image) in &images {
            cx.check_cancelled()?;
            let node = workspace::parse(image)?;
            let entry = arena.add_node(root, name.as_str(), None);
            arena.ingest_image(entry, &node);
        }
        let mut linker = StringLinker::new();
        linker.load_string_wz(&arena, root);
        Ok(linker)
    })
}
