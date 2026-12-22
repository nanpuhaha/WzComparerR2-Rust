//! `node.*` — 가상 경로로 노드를 읽는다.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wz_core::image::{ImageValue, Node};

use crate::workspace::{self, Child, Located, NodeKind, Workspace};
use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

/// 목록 한 번에 돌려주는 기본·최대 개수. 스키마의 `range` 와 `docs/service-architecture.md` 도
/// 같은 값이다.
const DEFAULT_LIMIT: usize = 200;
const MAX_LIMIT: usize = 5000;
/// `node.get` 펼치기 깊이 상한.
const MAX_DEPTH: usize = 8;
/// `node.search` 가 들여다볼 이미지 수 상한.
const MAX_IMAGES: usize = 5000;
/// `node.search` 한 번에 방문할 디렉터리 항목·속성 노드 수 상한. 이미지 수나 결과 수에
/// 닿지 않는 큰 디렉터리 트리에서도 검색이 끝나게 한다.
const MAX_SEARCH_VISITS: usize = 1_000_000;

fn default_limit() -> usize {
    DEFAULT_LIMIT
}

fn check_range(field: &str, value: usize, min: usize, max: usize) -> Result<usize, AppError> {
    if value < min || value > max {
        return Err(AppError::invalid_input(format!(
            "{field} 는 {min}~{max} 이어야 한다: {value}"
        )));
    }
    Ok(value)
}

fn check_limit(limit: usize) -> Result<usize, AppError> {
    check_range("limit", limit, 1, MAX_LIMIT)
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
    #[schemars(range(min = 1, max = 5000))]
    pub limit: usize,
    /// 이전 응답의 `next_cursor`. 그사이 목록이 바뀌었으면 오류이고 처음부터 다시 받는다.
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
        let (kind, all) = located_children(engine, input.root.as_ref(), &input.path, cx)?;
        let start = match &input.cursor {
            None => 0,
            Some(cursor) => cursor_start(cursor, &all)?,
        };
        let total = all.len();
        let end = start.saturating_add(limit).min(total);
        let next_cursor = (end < total).then(|| format!("{end}:{}", all[end - 1].name));
        let children = all
            .into_iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect();
        cx.check_cancelled()?;
        Ok(ListOutput {
            path: normalized(&input.path)?,
            kind,
            total,
            children,
            truncated: next_cursor.is_some(),
            next_cursor,
        })
    }
}

fn located_children(
    engine: &Engine,
    root: &std::path::Path,
    path: &str,
    cx: &OpContext,
) -> Result<(NodeKind, Vec<Child>), AppError> {
    let ws = Workspace::open(root)?;
    let at = ws.resolve(engine, path, cx)?;
    Ok((kind_of(&at), workspace::children(&at)?))
}

/// `node.list` 와 같은 자식 목록을 쪽 나눔 없이 전부 돌려준다. 경로를 JSON 문자열로 바꾸지 않으므로
/// UTF-8 이 아닌 파일 이름도 그대로 연다(GUI 가 쓴다, #62).
///
/// # Errors
///
/// 루트나 경로가 없거나, 읽지 못하거나, 취소되면 [`AppError`].
pub fn list_children(
    engine: &Engine,
    root: &std::path::Path,
    path: &str,
    cx: &OpContext,
) -> Result<Vec<Child>, AppError> {
    let (_, children) = located_children(engine, root, path, cx)?;
    cx.check_cancelled()?;
    Ok(children)
}

/// 커서는 `<다음 시작 위치>:<앞 쪽 마지막 이름>` 이다. 그 위치 바로 앞 이름이 같을 때만 이어
/// 받는다 — 목록이 그사이 바뀌어 숫자 위치만 믿으면 항목이 겹치거나 빠지기 때문이다.
fn cursor_start(cursor: &str, all: &[Child]) -> Result<usize, AppError> {
    let invalid = || AppError::invalid_input(format!("잘못된 cursor: {cursor}"));
    let (start, last) = cursor.split_once(':').ok_or_else(invalid)?;
    let start: usize = start.parse().map_err(|_| invalid())?;
    if start == 0 {
        return Err(invalid());
    }
    match all.get(start - 1) {
        Some(prev) if prev.name == last => Ok(start),
        _ => Err(AppError::invalid_input(format!(
            "cursor 이후 목록이 바뀌었다. cursor 없이 처음부터 다시 받아야 한다: {cursor}"
        ))),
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
    /// 하위 노드를 몇 단계까지 값과 함께 펼칠지(0~8, 기본 1). 디렉터리도 이 깊이까지 펼친다.
    #[serde(default = "default_depth")]
    #[schemars(range(max = 8))]
    pub depth: usize,
    /// 펼칠 노드 수 상한(1~5000, 기본 500).
    #[serde(default = "default_max_nodes")]
    #[schemars(range(min = 1, max = 5000))]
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
    /// 자식 수. 펼치지 않은 디렉터리·이미지는 열어 보기 전이라 없다.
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
        let depth = check_range("depth", input.depth, 0, MAX_DEPTH)?;
        let mut budget = check_range("max_nodes", input.max_nodes, 1, MAX_LIMIT)?;
        let ws = Workspace::open(input.root.as_ref())?;
        let at = ws.resolve(engine, &input.path, cx)?;
        let path = normalized(&input.path)?;
        let name = path.rsplit('/').next().unwrap_or_default().to_owned();
        let mut truncated = false;
        let node = view_at(
            engine,
            &at,
            name,
            depth,
            &mut Expand {
                budget: &mut budget,
                truncated: &mut truncated,
                cx,
            },
        )?;
        cx.check_cancelled()?;
        Ok(GetOutput {
            path,
            node,
            truncated,
        })
    }
}

/// 펼치기 공용 상태.
struct Expand<'a> {
    budget: &'a mut usize,
    truncated: &'a mut bool,
    cx: &'a OpContext,
}

impl Expand<'_> {
    /// 자식 하나를 펼칠 몫을 쓴다. 남은 몫이 없으면 잘렸다고 적고 false.
    fn take(&mut self) -> bool {
        if *self.budget == 0 {
            *self.truncated = true;
            return false;
        }
        *self.budget -= 1;
        true
    }
}

/// 디렉터리·이미지·속성 어디든 `depth` 단계까지 펼친다.
fn view_at(
    engine: &Engine,
    at: &Located,
    name: String,
    depth: usize,
    ex: &mut Expand<'_>,
) -> Result<NodeView, AppError> {
    ex.cx.check_cancelled()?;
    match at {
        Located::Dir(_) => {
            let children = workspace::children(at)?;
            let child_count = children.len();
            let shown = if depth > 0 {
                let mut out = Vec::new();
                for c in children {
                    if !ex.take() {
                        break;
                    }
                    let next = if depth > 1 {
                        workspace::child(engine, at, &c.name, ex.cx)?
                    } else {
                        None
                    };
                    out.push(match next {
                        Some(next) => view_at(engine, &next, c.name, depth - 1, ex)?,
                        None => NodeView {
                            name: c.name,
                            kind: c.kind,
                            value_type: c.value_type,
                            value: None,
                            child_count: c.children,
                            children: None,
                        },
                    });
                }
                Some(out)
            } else {
                None
            };
            Ok(NodeView {
                name,
                kind: NodeKind::Directory,
                value_type: None,
                value: None,
                child_count: Some(child_count),
                children: shown,
            })
        }
        Located::Image(image) => {
            let root = workspace::parse(image)?;
            let mut view = view(&root, depth, ex)?;
            view.name = name;
            view.kind = NodeKind::Image;
            view.value_type = None;
            view.value = None;
            Ok(view)
        }
        Located::Node { node, .. } => view(node, depth, ex),
        Located::Unity(unity) => {
            ex.cx.check_cancelled()?;
            // 자식 목록은 한 번만 읽고, 그 항목으로 바로 내려간다(형제마다 목록을 다시 만들지 않는다).
            let children = super::unity_ws::child_ats(unity)?;
            let child_count = children.len();
            let shown = if depth > 0 && child_count > 0 {
                let mut out = Vec::new();
                for next in children {
                    if !ex.take() {
                        break;
                    }
                    // 깊이 끝의 디렉터리·이미지는 WZ 처럼 목록의 기본 정보만(열어서 세지 않는다).
                    // 속성은 값과 자식 수가 목록 항목에 있어 그대로 본다.
                    if depth == 1 && next.kind() != NodeKind::Property {
                        let child = super::unity_ws::as_child(next);
                        out.push(NodeView {
                            name: child.name,
                            kind: child.kind,
                            value_type: child.value_type,
                            value: None,
                            child_count: child.children,
                            children: None,
                        });
                        continue;
                    }
                    let child_name = next
                        .item
                        .as_ref()
                        .map(|i| i.name.clone())
                        .unwrap_or_default();
                    out.push(view_at(
                        engine,
                        &Located::Unity(Box::new(next)),
                        child_name,
                        depth - 1,
                        ex,
                    )?);
                }
                Some(out)
            } else {
                None
            };
            let kind = unity.kind();
            Ok(NodeView {
                name,
                kind,
                value_type: (kind == NodeKind::Property)
                    .then(|| unity.item.as_ref().map(super::unity_ws::value_type))
                    .flatten()
                    .map(str::to_owned),
                value: super::unity_ws::value(unity),
                child_count: Some(child_count),
                children: shown,
            })
        }
    }
}

fn view(node: &Node, depth: usize, ex: &mut Expand<'_>) -> Result<NodeView, AppError> {
    ex.cx.check_cancelled()?;
    let child_count = workspace::node_children(node).count();
    let children = if depth > 0 && child_count > 0 {
        let mut out = Vec::new();
        for child in workspace::node_children(node) {
            if !ex.take() {
                break;
            }
            out.push(view(child, depth - 1, ex)?);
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
        Located::Unity(at) => at.kind(),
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
    /// 최대 결과 수(1~5000, 기본 200).
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 5000))]
    pub limit: usize,
    /// 안으로 들어가 볼 이미지 수 상한(1~5000, 기본 200). 넘으면 `truncated`.
    #[serde(default = "default_max_images")]
    #[schemars(range(min = 1, max = 5000))]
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
    /// limit·max_images·방문 상한에 닿아 덜 찾았을 수 있으면 true.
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
        let max_images = check_range("max_images", input.max_images, 1, MAX_IMAGES)?;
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
            max_images,
            hits: Vec::new(),
            images_scanned: 0,
            visits: 0,
            seen_dirs: std::collections::HashSet::new(),
            truncated: false,
        };
        search.walk(engine, &start, normalized(&input.path)?, cx)?;
        cx.check_cancelled()?;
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
    /// 방문한 디렉터리 항목·속성 노드 수.
    visits: usize,
    /// 이미 들어간 실제 폴더(정규화 경로). 폴더 링크가 돌아 들어오는 순환을 끊는다.
    seen_dirs: std::collections::HashSet<std::path::PathBuf>,
    truncated: bool,
}

impl Search {
    fn done(&mut self) -> bool {
        if self.hits.len() >= self.limit {
            self.truncated = true;
        }
        self.truncated
    }

    /// 항목 하나를 방문한다. 방문 상한에 닿으면 잘렸다고 적고 false.
    fn visit(&mut self) -> bool {
        if self.visits >= MAX_SEARCH_VISITS {
            self.truncated = true;
            return false;
        }
        self.visits += 1;
        true
    }

    fn push(&mut self, hit: SearchHit) -> bool {
        self.hits.push(hit);
        !self.done()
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
            Located::Dir(dir) => {
                if let Some(fs_dir) = dir.fs_dir() {
                    let real = std::fs::canonicalize(fs_dir).map_err(|err| {
                        AppError::internal(format!("{}: {err}", fs_dir.display()))
                    })?;
                    if !self.seen_dirs.insert(real) {
                        // 이미 본 폴더다(링크). 폴더 쪽은 건너뛰고 이 디렉터리에 합쳐진
                        // 아카이브 내용만 본다. 아카이브 트리는 유한하니 끝난다.
                        let parts_only = Located::Dir(dir.without_fs());
                        return self.walk(engine, &parts_only, path, cx);
                    }
                }
                for child in workspace::children(at)? {
                    if self.done() || !self.visit() {
                        return Ok(());
                    }
                    let child_path = join(&path, &child.name);
                    if self.value.is_none()
                        && self.name_matches(&child.name)
                        && !self.push(SearchHit {
                            path: child_path.clone(),
                            kind: child.kind,
                            value_type: None,
                            value: None,
                        })
                    {
                        // 결과가 찼다. 더 들어가 파싱하지 않는다.
                        return Ok(());
                    }
                    if let Some(next) = workspace::child(engine, at, &child.name, cx)? {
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
            Located::Unity(unity) => self.walk_unity(unity, &path, cx)?,
        }
        Ok(())
    }

    /// Classic World(Unity): WZJS 이미지·마디는 WZ 노드로 옮겨 [`Self::walk_node`] 로, 폴더·소리 묶음·
    /// 프리팹·시트 마디는 목록으로 내려간다.
    fn walk_unity(
        &mut self,
        at: &crate::workspace::UnityAt,
        path: &str,
        cx: &OpContext,
    ) -> Result<(), AppError> {
        cx.check_cancelled()?;
        // 이미지 상한은 트리를 읽기 전에 본다(WZ 쪽이 `workspace::parse` 전에 보는 것과 같다).
        if at.item.as_ref().is_some_and(|i| i.kind == "image") && super::unity_ws::is_wzjs(at) {
            if self.images_scanned >= self.max_images {
                self.truncated = true;
                return Ok(());
            }
            self.images_scanned += 1;
        }
        if let Some((mut node, _)) = super::unity_ws::wzjs_subtree(at)? {
            // 결과는 경로로 닿는 마디만(같은 이름이면 첫 것, `node.get` 과 같다).
            super::unity_ws::keep_first_siblings(&mut node);
            return self.walk_node(&node, path, cx);
        }
        for next in super::unity_ws::child_ats(at)? {
            if self.done() || !self.visit() {
                return Ok(());
            }
            let child = super::unity_ws::as_child(next.clone());
            let child_path = join(path, &child.name);
            let value = (child.kind == NodeKind::Property)
                .then(|| super::unity_ws::value(&next))
                .flatten();
            if self.name_matches(&child.name)
                && self.value_matches(value.as_ref())
                && !self.push(SearchHit {
                    path: child_path.clone(),
                    kind: child.kind,
                    value_type: child.value_type,
                    value,
                })
            {
                return Ok(());
            }
            self.walk_unity(&next, &child_path, cx)?;
        }
        Ok(())
    }

    fn walk_node(&mut self, node: &Node, path: &str, cx: &OpContext) -> Result<(), AppError> {
        for child in workspace::node_children(node) {
            if self.done() || !self.visit() {
                return Ok(());
            }
            cx.check_cancelled()?;
            let child_path = join(path, &child.name);
            let value = child.value.as_ref().and_then(value_json);
            if self.name_matches(&child.name)
                && self.value_matches(value.as_ref())
                && !self.push(SearchHit {
                    path: child_path.clone(),
                    kind: NodeKind::Property,
                    value_type: Some(workspace::value_type(child).to_owned()),
                    value,
                })
            {
                return Ok(());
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
