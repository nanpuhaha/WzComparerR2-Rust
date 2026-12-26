//! `node.query` — 이름 패턴과 속성 조건으로 노드를 찾는다(`wz query`, `wz-db` 질의 규칙)(#64).
//!
//! 조건 문법은 `wz query --prop` 과 같다: `info/reqLevel>=100`, `info/islot=Cp`,
//! `info/lt!=(0,0)`. 숫자면 수 비교, 괄호로 감싼 두 수면 벡터 비교, 그 밖은 문자열(`=`/`==` 은 같음,
//! 다른 비교는 포함)이다.

use serde::{Deserialize, Serialize};
use wz_db::{
    execute_query_until, Arena, NodeId, NumericComparisonMode, QueryRule, QueryValueType,
    StringComparisonMode, ValueRule, DEFAULT_MAX_RESULTS,
};

use crate::workspace::{self, Located, Workspace};
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

/// 값 패턴의 타입: 수로 읽히면 수, `(x,y)` 면 벡터, 아니면 문자열.
#[must_use]
pub fn infer_value_type(pat: &str) -> QueryValueType {
    if pat.parse::<f64>().is_ok() {
        QueryValueType::Number
    } else if pat.starts_with('(') && pat.ends_with(')') {
        QueryValueType::Vector
    } else {
        QueryValueType::String
    }
}

/// `info/reqLevel>=100` 같은 속성 조건 하나. 비교 기호가 없으면 `None`.
#[must_use]
pub fn parse_prop_filter(spec: &str) -> Option<ValueRule> {
    let ops: [(&str, NumericComparisonMode); 6] = [
        ("<=", NumericComparisonMode::LessOrEqual),
        (">=", NumericComparisonMode::GreaterOrEqual),
        ("!=", NumericComparisonMode::NotEqual),
        ("==", NumericComparisonMode::Equal),
        ("<", NumericComparisonMode::LessThan),
        (">", NumericComparisonMode::GreaterThan),
    ];
    for (op, num_cmp) in ops {
        if let Some((path, pat)) = spec.split_once(op) {
            let pat = pat.trim();
            let path = path.trim();
            return Some(match infer_value_type(pat) {
                QueryValueType::Number => ValueRule::with_numeric(path, num_cmp, pat),
                QueryValueType::String => {
                    let str_cmp = if num_cmp == NumericComparisonMode::Equal {
                        StringComparisonMode::Equals
                    } else {
                        StringComparisonMode::Contains
                    };
                    ValueRule::with_string(path, str_cmp, pat)
                }
                QueryValueType::Vector => {
                    ValueRule::with_vector(path, num_cmp == NumericComparisonMode::Equal, pat)
                }
            });
        }
    }
    let (path, pat) = spec.split_once('=')?;
    let pat = pat.trim();
    let path = path.trim();
    Some(match infer_value_type(pat) {
        QueryValueType::Number => ValueRule::with_numeric(path, NumericComparisonMode::Equal, pat),
        QueryValueType::String => ValueRule::with_string(path, StringComparisonMode::Equals, pat),
        QueryValueType::Vector => ValueRule::with_vector(path, true, pat),
    })
}

/// 가상 경로 아래를 `wz-db` Arena 로 옮긴다. 디렉터리는 하위까지, 이미지는 파싱해서 넣는다.
/// 파싱하지 못한 이미지는 이름만 남긴다(`Arena::from_archive` 와 같다).
struct ArenaBuilder {
    arena: Arena,
    /// 이미 들어간 실제 폴더(정규화 경로). 폴더 링크가 돌아 들어오는 순환을 끊는다(`node.search` 와 같다).
    seen_dirs: std::collections::HashSet<std::path::PathBuf>,
    images: usize,
    max_images: usize,
    truncated: bool,
}

impl ArenaBuilder {
    fn image(&mut self, parent: NodeId, image: &workspace::ImageRef) {
        if self.images >= self.max_images {
            self.truncated = true;
            return;
        }
        self.images += 1;
        if let Ok(node) = workspace::parse(image) {
            self.arena.ingest_image_with_metadata(parent, &node);
        }
    }

    /// Classic World(Unity): WZJS 이미지·마디는 WZ 노드로 옮겨 넣고, 폴더·소리 묶음·프리팹·시트
    /// 마디는 이름만 넣고 내려간다.
    fn unity(
        &mut self,
        parent: NodeId,
        at: &crate::workspace::UnityAt,
        cx: &OpContext,
    ) -> Result<(), AppError> {
        cx.check_cancelled()?;
        let image =
            at.item.as_ref().is_some_and(|i| i.kind == "image") && super::unity_ws::is_wzjs(at);
        if image {
            if self.images >= self.max_images {
                self.truncated = true;
                return Ok(());
            }
            self.images += 1;
        }
        if let Some((mut node, _)) = super::unity_ws::wzjs_subtree(at)? {
            super::unity_ws::keep_first_siblings(&mut node);
            self.arena.ingest_image_with_metadata(parent, &node);
            return Ok(());
        }
        for next in super::unity_ws::child_ats(at)? {
            if self.truncated {
                return Ok(());
            }
            // WZ 디렉터리처럼 항목 이름 마디 아래에 이미지 루트를 넣는다(`Arena::descend_image`).
            let name = next
                .item
                .as_ref()
                .map(|i| i.name.clone())
                .unwrap_or_default();
            let id = self.arena.add_node(parent, name.as_str(), None);
            self.unity(id, &next, cx)?;
        }
        Ok(())
    }

    fn dir(
        &mut self,
        engine: &Engine,
        parent: NodeId,
        at: &Located,
        cx: &OpContext,
    ) -> Result<(), AppError> {
        if let Located::Dir(dir) = at {
            if let Some(fs_dir) = dir.fs_dir() {
                let real = std::fs::canonicalize(fs_dir)
                    .map_err(|err| AppError::internal(format!("{}: {err}", fs_dir.display())))?;
                if !self.seen_dirs.insert(real) {
                    // 이미 본 폴더(링크)다. 이 디렉터리에 합쳐진 아카이브 내용만 본다.
                    let parts_only = Located::Dir(dir.without_fs());
                    return self.dir(engine, parent, &parts_only, cx);
                }
            }
        }
        // 같은 이름의 이미지가 여럿이어도 엔트리마다 자기 이미지를 넣는다(`Arena::from_archive` 와 같다).
        for entry in workspace::dir_entries(at)? {
            cx.check_cancelled()?;
            if self.truncated {
                return Ok(());
            }
            let id = self.arena.add_node(parent, entry.name.as_str(), None);
            // 읽지 않을 이미지 때문에 아카이브(팩)를 열지 않는다.
            if entry.is_image() && self.images >= self.max_images {
                self.truncated = true;
                return Ok(());
            }
            match entry.open(engine, cx)? {
                Some(sub @ Located::Dir(_)) => self.dir(engine, id, &sub, cx)?,
                Some(Located::Image(image)) => self.image(id, &image),
                _ => {}
            }
        }
        Ok(())
    }
}

/// [`query_nodes`] 결과.
#[derive(Debug)]
pub struct QueryOutcome {
    /// 찾은 노드.
    pub results: Vec<wz_db::QueryResult>,
    /// limit 이나 이미지 상한에 닿아 덜 찾았을 수 있으면 true.
    pub truncated: bool,
}

/// 가상 경로 아래에서 모든 조건을 만족하는 노드를 찾는다(`wz query` 와 같은 `wz-db` 규칙).
/// `name` 은 범위 바로 아래 항목 이름(포함 비교)을 거르고, 맞는 항목과 그 아래 모든 노드를
/// 조건으로 본다. 경로는 `path` 기준이다.
/// `max_images` 개를 넘는 이미지는 읽지 않고 `truncated` 로 알린다.
///
/// # Errors
///
/// 경로가 없거나 읽지 못하면 오류. 취소되면 [`crate::ErrorCode::Cancelled`].
#[allow(clippy::too_many_arguments)]
pub fn query_nodes(
    engine: &Engine,
    ws: &Workspace,
    path: &str,
    name: &str,
    values: Vec<ValueRule>,
    limit: usize,
    max_images: usize,
    cx: &OpContext,
) -> Result<QueryOutcome, AppError> {
    let at = ws.resolve(engine, path, cx)?;
    let mut builder = ArenaBuilder {
        arena: Arena::with_root(""),
        seen_dirs: std::collections::HashSet::new(),
        images: 0,
        max_images,
        truncated: false,
    };
    let root = builder.arena.root();
    match &at {
        Located::Dir(_) => builder.dir(engine, root, &at, cx)?,
        Located::Image(image) => builder.image(root, image),
        Located::Node { node, .. } => {
            builder.arena.ingest_image_with_metadata(root, node);
        }
        Located::Unity(unity) => builder.unity(root, unity, cx)?,
    }
    cx.check_cancelled()?;
    let mut rule = QueryRule::target(StringComparisonMode::Contains, name);
    rule.search_descendants = true;
    rule.values = values;
    // 질의 중에도 취소를 본다(노드마다 플래그 하나를 읽는다).
    let exec = execute_query_until(&builder.arena, root, &[rule], limit, &|| cx.is_cancelled());
    cx.check_cancelled()?;
    Ok(QueryOutcome {
        results: exec.results,
        truncated: exec.limit_reached || builder.truncated,
    })
}

fn default_limit() -> usize {
    100
}

/// `node.query` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NodeQueryInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 찾을 범위의 가상 경로(디렉터리·이미지·노드). 기본은 루트 전체.
    #[serde(default)]
    pub path: String,
    /// 범위 바로 아래 항목(디렉터리·이미지·노드) 이름에 들어 있어야 하는 문자열(대소문자 구분).
    /// 비우면 모두. 맞는 항목과 그 아래 모든 노드를 `props` 로 거른다(`wz query --name` 과 같다).
    #[serde(default)]
    pub name: String,
    /// 노드 아래 속성 조건들(모두 만족): `info/reqLevel>=100`, `info/islot=Cp`. 비우면 모든 노드.
    #[serde(default)]
    pub props: Vec<String>,
    /// 최대 결과 수(1~5000, 기본 100).
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 5000))]
    pub limit: usize,
    /// 읽을 이미지 수 상한(1~5000, 기본 200). 넘으면 `truncated`.
    #[serde(default = "default_max_images")]
    #[schemars(range(min = 1, max = 5000))]
    pub max_images: usize,
    /// 범위 안 이미지를 모두 읽는다(`wz query` 와 같다). `max_images` 로 멈추지 않지만 준 값은
    /// 이때도 범위 안이어야 한다. 데이터 루트 전체면 아주 오래 걸린다.
    #[serde(default)]
    pub all_images: bool,
}

fn default_max_images() -> usize {
    200
}

/// 찾은 노드 하나.
// CLI 가 데몬 응답을 다시 읽으므로 역직렬화도 한다(#235).
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QueryMatch {
    /// 범위 기준 경로.
    pub path: String,
    /// 노드 값(문자열로). 값이 없으면 빈 문자열.
    pub value: String,
}

impl From<wz_db::QueryResult> for QueryMatch {
    fn from(result: wz_db::QueryResult) -> Self {
        Self {
            path: result.path,
            value: result.value,
        }
    }
}

/// `node.query` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct NodeQueryOutput {
    /// 찾은 노드(트리 순서).
    pub results: Vec<QueryMatch>,
    /// limit·max_images 에 닿아 더 있을 수 있으면 true.
    pub truncated: bool,
}

/// `node.query`.
#[derive(Debug)]
pub struct NodeQuery;

impl Operation for NodeQuery {
    const NAME: &'static str = "node.query";
    type Input = NodeQueryInput;
    type Output = NodeQueryOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "이름 패턴과 속성 조건(info/reqLevel>=100 등)으로 노드 찾기. 범위 안 이미지를 모두 읽는다",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: NodeQueryInput,
        cx: &OpContext,
    ) -> Result<NodeQueryOutput, AppError> {
        for (name, value) in [("limit", input.limit), ("max_images", input.max_images)] {
            if !(1..=DEFAULT_MAX_RESULTS).contains(&value) {
                return Err(AppError::invalid_input(format!(
                    "{name} 은 1~{DEFAULT_MAX_RESULTS} 이다: {value}"
                )));
            }
        }
        let mut values = Vec::with_capacity(input.props.len());
        for spec in &input.props {
            values.push(parse_prop_filter(spec).ok_or_else(|| {
                AppError::invalid_input(format!(
                    "속성 조건에 비교 기호(=, ==, !=, <, <=, >, >=)가 없다: {spec}"
                ))
            })?);
        }
        let ws = Workspace::open(input.root.as_ref())?;
        let outcome = query_nodes(
            engine,
            &ws,
            &input.path,
            &input.name,
            values,
            input.limit,
            if input.all_images {
                usize::MAX
            } else {
                input.max_images
            },
            cx,
        )?;
        Ok(NodeQueryOutput {
            results: outcome.results.into_iter().map(QueryMatch::from).collect(),
            truncated: outcome.truncated,
        })
    }
}
