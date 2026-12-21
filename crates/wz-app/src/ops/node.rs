//! `node.*` — 가상 경로로 노드를 읽는다.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wz_core::image::{ImageValue, Node};

use crate::workspace::{self, Child, Located, NodeKind, Workspace};
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

/// 목록 한 번에 돌려주는 기본·최대 개수.
const DEFAULT_LIMIT: usize = 200;
const MAX_LIMIT: usize = 5000;

fn default_limit() -> usize {
    DEFAULT_LIMIT
}

fn check_limit(limit: usize) -> Result<usize, AppError> {
    if limit == 0 || limit > MAX_LIMIT {
        return Err(AppError::invalid_input(format!(
            "limit 은 1~{MAX_LIMIT} 이어야 한다: {limit}"
        )));
    }
    Ok(limit)
}

/// `node.list` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 가상 경로(`Character/Weapon`). 비우면 루트.
    #[serde(default)]
    pub path: String,
    /// 최대 개수(1~5000, 기본 200).
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// 이전 응답의 `next_cursor`.
    #[serde(default)]
    pub cursor: Option<String>,
}

/// `node.list` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ListOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 이 경로의 종류.
    pub kind: NodeKind,
    /// 자식 전체 수.
    pub total: usize,
    /// 이번에 돌려준 자식.
    pub children: Vec<Child>,
    /// 뒤에 더 있으면 true.
    pub truncated: bool,
    /// 다음 쪽을 받을 커서.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// `node.list`: 디렉터리·이미지·속성 노드의 자식 목록.
#[derive(Debug)]
pub struct NodeList;

impl Operation for NodeList {
    const NAME: &'static str = "node.list";
    type Input = ListInput;
    type Output = ListOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "가상 경로의 자식 목록(디렉터리·이미지·속성). limit/cursor 로 나눠 받는다",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(engine: &Engine, input: ListInput, cx: &OpContext) -> Result<ListOutput, AppError> {
        let limit = check_limit(input.limit)?;
        let start = match &input.cursor {
            None => 0,
            Some(c) => c
                .parse::<usize>()
                .map_err(|_| AppError::invalid_input(format!("잘못된 cursor: {c}")))?,
        };
        let ws = Workspace::open(input.root.as_ref())?;
        let at = ws.resolve(engine, &input.path, cx)?;
        let all = workspace::children(&at)?;
        let total = all.len();
        let end = start.saturating_add(limit).min(total);
        let children = all
            .into_iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect();
        let truncated = end < total;
        Ok(ListOutput {
            path: normalized(&input.path)?,
            kind: kind_of(&at),
            total,
            children,
            truncated,
            next_cursor: truncated.then(|| end.to_string()),
        })
    }
}

/// `node.get` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 가상 경로(`Character/Weapon/01302000.img/info/icon`).
    pub path: String,
    /// 하위 노드를 몇 단계까지 값과 함께 펼칠지(0~8, 기본 1).
    #[serde(default = "default_depth")]
    pub depth: usize,
    /// 펼칠 노드 수 상한(기본 500, 최대 5000).
    #[serde(default = "default_max_nodes")]
    pub max_nodes: usize,
}

fn default_depth() -> usize {
    1
}

fn default_max_nodes() -> usize {
    500
}

/// 노드 하나와 (펼친 경우) 자식.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct NodeView {
    /// 이름.
    pub name: String,
    /// 종류.
    pub kind: NodeKind,
    /// 값 타입(속성 노드만).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_type: Option<String>,
    /// 값(속성 노드만). 캔버스·소리는 크기 같은 정보만 담는다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// 자식 수.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child_count: Option<usize>,
    /// 펼친 자식. `depth` 에 닿았거나 노드 상한을 넘으면 없다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<NodeView>>,
}

/// `node.get` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct GetOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 노드.
    pub node: NodeView,
    /// 노드 상한 때문에 덜 펼쳤으면 true.
    pub truncated: bool,
}

/// `node.get`: 노드 하나의 값과 하위 트리.
#[derive(Debug)]
pub struct NodeGet;

impl Operation for NodeGet {
    const NAME: &'static str = "node.get";
    type Input = GetInput;
    type Output = GetOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "가상 경로 노드의 값과 depth 단계까지의 하위 노드",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(engine: &Engine, input: GetInput, cx: &OpContext) -> Result<GetOutput, AppError> {
        if input.depth > 8 {
            return Err(AppError::invalid_input(format!(
                "depth 는 0~8 이어야 한다: {}",
                input.depth
            )));
        }
        let mut budget = check_limit(input.max_nodes)?;
        let ws = Workspace::open(input.root.as_ref())?;
        let at = ws.resolve(engine, &input.path, cx)?;
        let path = normalized(&input.path)?;
        let name = path.rsplit('/').next().unwrap_or_default().to_owned();
        let mut truncated = false;
        let node = match &at {
            Located::Dir(_) => {
                let children = workspace::children(&at)?;
                let child_count = children.len();
                let shown = (input.depth > 0).then(|| {
                    let take = child_count.min(budget);
                    truncated = take < child_count;
                    children
                        .into_iter()
                        .take(take)
                        .map(|c| NodeView {
                            name: c.name,
                            kind: c.kind,
                            value_type: None,
                            value: None,
                            child_count: None,
                            children: None,
                        })
                        .collect()
                });
                NodeView {
                    name,
                    kind: NodeKind::Directory,
                    value_type: None,
                    value: None,
                    child_count: Some(child_count),
                    children: shown,
                }
            }
            Located::Image(image) => {
                let root = workspace::parse(image)?;
                let mut view = view(&root, input.depth, &mut budget, &mut truncated, cx)?;
                view.name = name;
                view.kind = NodeKind::Image;
                view.value_type = None;
                view.value = None;
                view
            }
            Located::Node { node, .. } => view(node, input.depth, &mut budget, &mut truncated, cx)?,
        };
        Ok(GetOutput {
            path,
            node,
            truncated,
        })
    }
}

fn view(
    node: &Node,
    depth: usize,
    budget: &mut usize,
    truncated: &mut bool,
    cx: &OpContext,
) -> Result<NodeView, AppError> {
    cx.check_cancelled()?;
    let child_count = workspace::node_children(node).count();
    let children = if depth > 0 && child_count > 0 {
        let mut out = Vec::new();
        for child in workspace::node_children(node) {
            if *budget == 0 {
                *truncated = true;
                break;
            }
            *budget -= 1;
            out.push(view(child, depth - 1, budget, truncated, cx)?);
        }
        Some(out)
    } else {
        None
    };
    Ok(NodeView {
        name: node.name.to_string(),
        kind: NodeKind::Property,
        value_type: Some(workspace::value_type(node).to_owned()),
        value: node.value.as_ref().and_then(value_json),
        child_count: Some(child_count),
        children,
    })
}

/// 값 → JSON. 중첩 속성은 값이 아니라 자식이므로 없다.
pub(crate) fn value_json(value: &ImageValue) -> Option<Value> {
    Some(match value {
        ImageValue::Null => Value::Null,
        ImageValue::Short(v) => json!(v),
        ImageValue::Int(v) => json!(v),
        ImageValue::Long(v) => json!(v),
        ImageValue::Uint(v) => json!(v),
        ImageValue::Float(v) => float(f64::from(*v)),
        ImageValue::Double(v) => float(*v),
        ImageValue::Bool(v) => json!(v),
        ImageValue::Str(v) | ImageValue::Uol(v) => json!(&**v),
        ImageValue::Vector(v) => json!({ "x": v.x, "y": v.y }),
        ImageValue::Png(p) => json!({
            "width": p.width,
            "height": p.height,
            "format": p.format,
            "scale": p.scale,
            "pages": p.pages,
            "data_len": p.data_len,
        }),
        ImageValue::RawData(r) => json!({ "len": r.len }),
        ImageValue::Video(v) => json!({ "len": v.len }),
        ImageValue::Sound(s) => json!({ "data_len": s.data_len, "duration_ms": s.duration }),
        ImageValue::Convex(points) => Value::Array(
            points
                .iter()
                .map(|p| json!({ "x": p.x, "y": p.y }))
                .collect(),
        ),
        ImageValue::Property(_) => return None,
    })
}

/// NaN·무한대는 JSON 에 없으므로 문자열로.
fn float(v: f64) -> Value {
    serde_json::Number::from_f64(v).map_or_else(|| json!(v.to_string()), Value::Number)
}

pub(crate) fn kind_of(at: &Located) -> NodeKind {
    match at {
        Located::Dir(_) => NodeKind::Directory,
        Located::Image(_) => NodeKind::Image,
        Located::Node { .. } => NodeKind::Property,
    }
}

pub(crate) fn normalized(path: &str) -> Result<String, AppError> {
    Ok(workspace::split_path(path)?.join("/"))
}

/// `node.search` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchInput {
    /// 데이터 루트 폴더 또는 WZ 파일.
    pub root: String,
    /// 검색을 시작할 가상 경로. 비우면 루트.
    #[serde(default)]
    pub path: String,
    /// 이름에 들어 있어야 하는 문자열(대소문자 무시).
    pub name: String,
    /// 이 문자열이 값(문자열·숫자)에 들어 있어야 한다(대소문자 무시). 없으면 이름만 본다.
    #[serde(default)]
    pub value_contains: Option<String>,
    /// 최대 결과 수(기본 200, 최대 5000).
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// 안으로 들어가 볼 이미지 수 상한(기본 200). 넘으면 `truncated`.
    #[serde(default = "default_max_images")]
    pub max_images: usize,
}

fn default_max_images() -> usize {
    200
}

/// 검색 결과 한 줄.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SearchHit {
    /// 가상 경로.
    pub path: String,
    /// 종류.
    pub kind: NodeKind,
    /// 값 타입(속성 노드만).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_type: Option<String>,
    /// 값(속성 노드만).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

/// `node.search` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SearchOutput {
    /// 찾은 노드(깊이 우선 순서).
    pub hits: Vec<SearchHit>,
    /// 안을 본 이미지 수.
    pub images_scanned: usize,
    /// limit 이나 max_images 에 닿아 덜 찾았으면 true.
    pub truncated: bool,
}

/// `node.search`: 이름(과 값)으로 노드 찾기.
#[derive(Debug)]
pub struct NodeSearch;

impl Operation for NodeSearch {
    const NAME: &'static str = "node.search";
    type Input = SearchInput;
    type Output = SearchOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "가상 경로 아래에서 이름(과 값)에 문자열이 들어 있는 노드 찾기",
            effect: Effect::ReadOnly,
            cost: Cost::Heavy,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(engine: &Engine, input: SearchInput, cx: &OpContext) -> Result<SearchOutput, AppError> {
        let limit = check_limit(input.limit)?;
        if input.name.is_empty() && input.value_contains.is_none() {
            return Err(AppError::invalid_input(
                "name 이나 value_contains 가 필요하다",
            ));
        }
        let ws = Workspace::open(input.root.as_ref())?;
        let start = ws.resolve(engine, &input.path, cx)?;
        let mut search = Search {
            name: input.name.to_lowercase(),
            value: input.value_contains.as_ref().map(|v| v.to_lowercase()),
            limit,
            max_images: input.max_images,
            hits: Vec::new(),
            images_scanned: 0,
            truncated: false,
        };
        search.walk(engine, &start, normalized(&input.path)?, cx)?;
        Ok(SearchOutput {
            hits: search.hits,
            images_scanned: search.images_scanned,
            truncated: search.truncated,
        })
    }
}

struct Search {
    name: String,
    value: Option<String>,
    limit: usize,
    max_images: usize,
    hits: Vec<SearchHit>,
    images_scanned: usize,
    truncated: bool,
}

impl Search {
    fn done(&mut self) -> bool {
        if self.hits.len() >= self.limit {
            self.truncated = true;
        }
        self.truncated
    }

    fn walk(
        &mut self,
        engine: &Engine,
        at: &Located,
        path: String,
        cx: &OpContext,
    ) -> Result<(), AppError> {
        cx.check_cancelled()?;
        match at {
            Located::Dir(_) => {
                for child in workspace::children(at)? {
                    if self.done() {
                        return Ok(());
                    }
                    let child_path = join(&path, &child.name);
                    if self.value.is_none() && self.name_matches(&child.name) {
                        self.hits.push(SearchHit {
                            path: child_path.clone(),
                            kind: child.kind,
                            value_type: None,
                            value: None,
                        });
                    }
                    if let Some(next) = workspace::child(engine, at, &child.name)? {
                        self.walk(engine, &next, child_path, cx)?;
                    }
                }
            }
            Located::Image(image) => {
                if self.images_scanned >= self.max_images {
                    self.truncated = true;
                    return Ok(());
                }
                self.images_scanned += 1;
                let root = workspace::parse(image)?;
                self.walk_node(&root, &path, cx)?;
            }
            Located::Node { node, .. } => self.walk_node(node, &path, cx)?,
        }
        Ok(())
    }

    fn walk_node(&mut self, node: &Node, path: &str, cx: &OpContext) -> Result<(), AppError> {
        for child in workspace::node_children(node) {
            if self.done() {
                return Ok(());
            }
            cx.check_cancelled()?;
            let child_path = join(path, &child.name);
            let value = child.value.as_ref().and_then(value_json);
            if self.name_matches(&child.name) && self.value_matches(value.as_ref()) {
                self.hits.push(SearchHit {
                    path: child_path.clone(),
                    kind: NodeKind::Property,
                    value_type: Some(workspace::value_type(child).to_owned()),
                    value,
                });
            }
            self.walk_node(child, &child_path, cx)?;
        }
        Ok(())
    }

    fn name_matches(&self, name: &str) -> bool {
        self.name.is_empty() || name.to_lowercase().contains(&self.name)
    }

    fn value_matches(&self, value: Option<&Value>) -> bool {
        let Some(want) = &self.value else {
            return true;
        };
        let text = match value {
            Some(Value::String(s)) => s.to_lowercase(),
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::Bool(b)) => b.to_string(),
            _ => return false,
        };
        text.contains(want.as_str())
    }
}

fn join(base: &str, name: &str) -> String {
    if base.is_empty() {
        name.to_owned()
    } else {
        format!("{base}/{name}")
    }
}
