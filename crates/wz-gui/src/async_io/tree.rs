// wz-gui — 비동기 I/O 및 백그라운드 파싱.
//
// `docs/gui-architecture.md` §5: UI 스레드는 블로킹 I/O 를 하지 않는다.
// 워커 스레드가 결과를 채널로 보내고, UI 스레드는 `poll_load_result` 로
// 매 프레임 폴링한다.

use std::sync::Arc;

use crossbeam_channel;

use super::*;
use crate::state::{AppState, LoadMsg, MapTrouble, TreeRow};
use wz_core::dirtree::node_type as nt;
use wz_core::dirtree::DirTree;

// ── 파일 열기 ─────────────────────────────────────────────────────────

pub fn poll_load_result(state: &mut AppState, ctx: &egui::Context) {
    let Some(rx) = &state.load_rx else {
        return;
    };
    match rx.try_recv() {
        Ok(LoadMsg::Loaded { tree, packs }) => {
            let name = state
                .archive_path
                .as_deref()
                .and_then(std::path::Path::file_name);
            state.status = match name {
                Some(name) => format!("파일을 열었어요: {}", name.to_string_lossy()),
                None => "파일을 열었어요.".to_owned(),
            };
            state.archive = state.shared_archive.lock().unwrap().clone();
            // 맵 파일이면 첫 맵을 올린다. 맵이 아닌 파일(몬스터, 스킬)은 무대를 바꾸지 않는다.
            let first_map = tree.root.entries.iter().find_map(|e| {
                let name = e.name.as_deref().filter(|name| is_map_image(name));
                name.filter(|_| e.node_type == nt::IMAGE).map(str::to_owned)
            });
            let look = std::mem::take(&mut state.open_to_look);
            let first_map = first_map.filter(|_| !look);
            if let Some(name) = &first_map {
                state.map_path = name.clone();
            }
            state.dir_blocks = dir_block_map(&tree);
            state.tree = Some(tree);
            state.finish_new_file();
            state.loading = false;
            state.load_rx = None;
            if state.archive.is_some() && first_map.is_some() {
                load_map_by_path(state);
            }
            for pack in packs.into_iter().rev() {
                state.open_queue.push_front(pack);
            }
            super::open_next(state);
            ctx.request_repaint();
        }
        Ok(LoadMsg::Failed(e)) => {
            state.loading = false;
            state.load_rx = None;
            // 읽지 못한 파일을 치우고 그 전에 보던 파일로 돌아간다.
            state.fail_new_file();
            state.open_to_look = false;
            state.status = format!("파일을 열지 못했어요: {e}");
            super::open_next(state);
        }
        Err(crossbeam_channel::TryRecvError::Empty) => {}
        Err(crossbeam_channel::TryRecvError::Disconnected) => {
            state.loading = false;
            state.load_rx = None;
            state.fail_new_file();
            state.open_to_look = false;
            super::open_next(state);
        }
    }
}

pub fn poll_map_images(state: &mut AppState, ctx: &egui::Context) {
    if let Some((_, id, rx)) = &state.map_opening {
        match rx.try_recv() {
            Ok(Ok(head)) => {
                super::map_loader::show_map(state, head);
                if state.map_opening_followed {
                    state.map_followed = state.map_shown;
                }
            }
            Ok(Err(why)) => {
                state.map_status = format!("맵 {id} 를 열지 못했다: {why}");
                state.map_trouble = Some(MapTrouble::Map(why));
                state.map_opening = None;
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                state.map_status = format!("맵 {id} 를 읽다가 멈췄다");
                state.map_trouble = Some(MapTrouble::Map("읽다가 멈췄어요.".into()));
                state.map_opening = None;
            }
        }
    }
    let Some(rx) = &state.map_images_rx else {
        return;
    };
    match rx.try_recv() {
        Ok(imgs) => {
            // back 은 이미 동기적으로 로드되었으므로 덮어쓰지 않는다.
            // 그사이 고른 다른 맵을 열지 못했으면 그 까닭을 지우지 않는다.
            if !matches!(state.map_trouble, Some(MapTrouble::Map(_))) {
                state.map_trouble = imgs.trouble.map(MapTrouble::Layers);
            }
            state.map_layer_images = imgs.layers;
            state.map_reactor_images = imgs.reactors;
            state.map_background_images = imgs.backgrounds;
            state.map_waters = imgs.waters;
            state.map_particle_layers = imgs.particles;
            state.map_particle_sims = state
                .map_particle_layers
                .iter()
                .enumerate()
                .map(|(i, layer)| {
                    crate::particles::MapParticleSim::new(layer, crate::particles::sim_seed(i))
                })
                .collect();
            state.map_lifes = imgs.lifes;
            state.map_portals = imgs.portals;
            state.map_illuminants = imgs.illuminants;
            if let Some(linker) = &state.string_linker {
                for life in &mut state.map_lifes {
                    let table = if life.npc {
                        &linker.string_npc
                    } else {
                        &linker.string_mob
                    };
                    life.name = table.get(&life.id).map(|entry| entry.name.clone());
                }
            }
            state.map_images_rx = None;
            state.invalidate_viewport_assets();
            state.viewport_dirty = true;
            ctx.request_repaint();
        }
        Err(crossbeam_channel::TryRecvError::Empty) => {}
        Err(crossbeam_channel::TryRecvError::Disconnected) => {
            state.map_images_rx = None;
        }
    }
}

// ── 트리 행 빌드 ──────────────────────────────────────────────────────

/// 메인 트리에 붙인 Classic World(Unity) 폴더의 맨 위 줄 경로(#172). 그 아래 줄의 나머지 경로는
/// Unity 데이터의 논리 경로다(`/[Classic World]/Character/00002000.img`).
pub const UNITY_ROOT: &str = "/[Classic World]";

/// 트리 경로가 Unity 줄이면 그 논리 경로(맨 위 줄은 빈 문자열).
pub fn unity_logical_path(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(UNITY_ROOT)?;
    if rest.is_empty() {
        return Some("");
    }
    rest.strip_prefix('/')
}

/// 트리 검색에서 한 번에 펼칠 Unity 이미지 수의 상한(짧은 검색어가 트리 전체를 펼치지 않게).
const UNITY_REVEAL_LIMIT: usize = 50;

/// 붙인 Classic World 폴더의 논리 경로 전부(처음 부를 때 읽고 담아 둔다).
pub fn unity_paths(state: &mut AppState) -> Option<std::sync::Arc<Vec<String>>> {
    if state.unity_paths.is_none() {
        let root = state.unity_tree.clone()?;
        match state.ops.unity_paths(&root) {
            Ok(paths) => state.unity_paths = Some(std::sync::Arc::new(paths)),
            Err(err) => {
                state.status = format!("Unity 폴더 목록을 읽지 못했다: {err}");
                return None;
            }
        }
    }
    state.unity_paths.clone()
}

/// 트리 검색어(소문자)가 이름에 든 Unity 이미지·소리 묶음의 부모 줄을 펼친다. 펼치지 않은
/// 가지는 자식을 읽지 않았으므로, 카탈로그에서 찾아 그 길을 연다. 펼친 줄의 자식 목록은
/// 다음 프레임부터 온다.
pub fn reveal_unity_matches(state: &mut AppState, query: &str) {
    if query.is_empty() || state.unity_tree.is_none() {
        return;
    }
    let Some(paths) = unity_paths(state) else {
        return;
    };
    let hits = paths
        .iter()
        .filter(|p| {
            p.rsplit('/')
                .next()
                .is_some_and(|name| name.to_lowercase().contains(query))
        })
        .take(UNITY_REVEAL_LIMIT);
    for hit in hits {
        for parent in ancestors(&format!("{UNITY_ROOT}/{hit}")) {
            state.expanded.insert(parent);
        }
    }
}

/// Unity 폴더 줄들. 맨 위 줄 하나와, 펼쳤으면 그 아래를 가상 경로 연산으로.
pub fn build_unity_rows(rows: &mut Vec<TreeRow>, state: &mut AppState) {
    let Some(root) = state.unity_tree.clone() else {
        return;
    };
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    let expanded = state.expanded.contains(UNITY_ROOT);
    rows.push(TreeRow {
        depth: 0,
        name: format!("Base (Classic World: {name})"),
        kind: "unity".into(),
        path: UNITY_ROOT.into(),
        expandable: true,
        expanded,
    });
    if expanded {
        build_node_rows(rows, state, 1, UNITY_ROOT);
    }
}

pub fn build_rows(
    rows: &mut Vec<TreeRow>,
    tree: &DirTree,
    state: &mut AppState,
    depth: usize,
    parent_path: &str,
) {
    build_block_rows(rows, tree, &tree.root, state, depth, parent_path);
}

/// 디렉터리 블록의 행. 펼친 디렉터리는 그 블록으로, 펼친 이미지는 읽은 자식으로 내려간다.
fn build_block_rows(
    rows: &mut Vec<TreeRow>,
    tree: &DirTree,
    block: &wz_core::dirtree::DirBlock,
    state: &mut AppState,
    depth: usize,
    parent_path: &str,
) {
    let names: Vec<String> = block
        .entries
        .iter()
        .map(|e| {
            e.name
                .as_deref()
                .map_or_else(|| format!("<ref@{}>", e.file_pos), str::to_string)
        })
        .collect();
    let order = sort_order(state, parent_path, &names);
    for &index in order.iter() {
        let e = &block.entries[index];
        let name = &names[index];
        let path = format!("{parent_path}/{name}");
        let kind = match e.node_type {
            nt::DIRECTORY => "dir",
            nt::IMAGE => "img",
            nt::IMAGE_NAMED_BY_REF => "img*",
            _ => "entry",
        };
        let expandable = e.node_type == nt::DIRECTORY || e.node_type == nt::IMAGE;
        let expanded = state.expanded.contains(&path);

        rows.push(TreeRow {
            depth,
            name: name.to_string(),
            kind: kind.to_string(),
            path: path.clone(),
            expandable,
            expanded,
        });
        if !expanded {
            continue;
        }
        if e.node_type == nt::DIRECTORY {
            if let Some(sub) = state
                .dir_blocks
                .get(&path)
                .and_then(|&i| tree.blocks.get(i))
            {
                build_block_rows(rows, tree, sub, state, depth + 1, &path);
            }
        } else if e.node_type == nt::IMAGE {
            build_node_rows(rows, state, depth + 1, &path);
        }
    }
}

/// 디렉터리 `parent_path` 의 항목 순서. 정렬이 켜져 있으면 처음 한 번 정렬해 두고 다시 쓴다.
fn sort_order(state: &mut AppState, parent_path: &str, names: &[String]) -> Arc<Vec<usize>> {
    let Some(sort) = state.tree_sort else {
        return Arc::new((0..names.len()).collect());
    };
    let archive = state
        .archive
        .as_ref()
        .map_or(0, |a| Arc::as_ptr(a) as usize);
    let key = (archive, parent_path.to_string(), sort);
    if let Some((len, order)) = state.tree_sort_cache.get(&key) {
        if *len == names.len() {
            return Arc::clone(order);
        }
    }
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let order = Arc::new(crate::panels::options::sorted_order(&refs, sort));
    state
        .tree_sort_cache
        .insert(key, (names.len(), Arc::clone(&order)));
    order
}

/// 이미지·속성 노드 `path` 의 자식 행. 아직 읽지 않았으면 워커에 맡기고 "불러오는 중" 행을 둔다.
fn build_node_rows(rows: &mut Vec<TreeRow>, state: &mut AppState, depth: usize, path: &str) {
    if !state.image_children.contains_key(path) && state.failed_children.contains(path) {
        // 읽지 못했다. 매 프레임 다시 요청하지 않고, 접었다 펴면 다시 읽는다.
        rows.push(TreeRow {
            depth,
            name: "읽지 못함 (접었다 펴면 다시 읽는다)".into(),
            kind: "…".into(),
            path: format!("{path}/"),
            expandable: false,
            expanded: false,
        });
        return;
    }
    if !state.image_children.contains_key(path) {
        request_image_children(state, path);
        rows.push(TreeRow {
            depth,
            name: "불러오는 중…".into(),
            kind: "…".into(),
            path: format!("{path}/"),
            expandable: false,
            expanded: false,
        });
        return;
    }
    let children = state.image_children.get(path).cloned().unwrap_or_default();
    for child in children {
        let child_path = format!("{path}/{}", child.name);
        let expanded = child.expandable && state.expanded.contains(&child_path);
        rows.push(TreeRow {
            depth,
            name: child.name,
            kind: child.kind,
            path: child_path.clone(),
            expandable: child.expandable,
            expanded,
        });
        if expanded {
            build_node_rows(rows, state, depth + 1, &child_path);
        }
    }
}

/// 디렉터리 경로 → `tree.blocks` 인덱스. 블록은 디렉터리 엔트리의 깊이 우선 전위 순서다.
pub fn dir_block_map(tree: &DirTree) -> std::collections::HashMap<String, usize> {
    fn walk(
        tree: &DirTree,
        block: &wz_core::dirtree::DirBlock,
        parent: &str,
        cursor: &mut usize,
        out: &mut std::collections::HashMap<String, usize>,
    ) {
        for e in &block.entries {
            if e.node_type != nt::DIRECTORY {
                continue;
            }
            let Some(sub) = tree.blocks.get(*cursor) else {
                return;
            };
            let name = e.name.as_deref().unwrap_or("");
            let path = format!("{parent}/{name}");
            out.insert(path.clone(), *cursor);
            *cursor += 1;
            walk(tree, sub, &path, cursor, out);
        }
    }
    let mut out = std::collections::HashMap::new();
    let mut cursor = 0;
    walk(tree, &tree.root, "", &mut cursor, &mut out);
    out
}

/// 트리에 이미 있는(읽은) 노드 하나. 펼침 여부와 상관없다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedNode {
    pub path: String,
    /// 루트 바로 아래가 0.
    pub depth: usize,
    pub kind: String,
    pub expandable: bool,
}

/// 읽어 둔 노드 전부(디렉터리 블록 전체와, 자식을 읽은 이미지·속성 노드).
pub fn loaded_nodes(state: &AppState) -> Vec<LoadedNode> {
    fn node_children(state: &AppState, path: &str, depth: usize, out: &mut Vec<LoadedNode>) {
        let Some(children) = state.image_children.get(path) else {
            return;
        };
        for child in children {
            let child_path = format!("{path}/{}", child.name);
            out.push(LoadedNode {
                path: child_path.clone(),
                depth,
                kind: child.kind.clone(),
                expandable: child.expandable,
            });
            node_children(state, &child_path, depth + 1, out);
        }
    }
    fn block(
        state: &AppState,
        tree: &DirTree,
        block_ref: &wz_core::dirtree::DirBlock,
        parent: &str,
        depth: usize,
        out: &mut Vec<LoadedNode>,
    ) {
        for e in &block_ref.entries {
            let Some(name) = e.name.as_deref() else {
                continue;
            };
            let path = format!("{parent}/{name}");
            let (kind, expandable) = match e.node_type {
                nt::DIRECTORY => ("dir", true),
                nt::IMAGE => ("img", true),
                nt::IMAGE_NAMED_BY_REF => ("img*", false),
                _ => ("entry", false),
            };
            out.push(LoadedNode {
                path: path.clone(),
                depth,
                kind: kind.into(),
                expandable,
            });
            if e.node_type == nt::DIRECTORY {
                if let Some(sub) = state
                    .dir_blocks
                    .get(&path)
                    .and_then(|&i| tree.blocks.get(i))
                {
                    block(state, tree, sub, &path, depth + 1, out);
                }
            } else if e.node_type == nt::IMAGE {
                node_children(state, &path, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(tree) = &state.tree {
        block(state, tree, &tree.root, "", 0, &mut out);
    }
    out
}

/// 트리 노드를 한꺼번에 펼치거나 접는 범위(`MainForm.tsmi2ExpandAll` 등).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeScope {
    /// 고른 노드와 그 아래 전부(`ExpandAll`·`CollapseAll`). 펼칠 때는 읽어 둔 노드만 펼친다.
    Subtree,
    /// 고른 노드와 같은 깊이의 노드(`getEqualLevelNode`).
    SameLevel,
    /// 고른 노드와 같은 종류의 노드(`getEqualTypeNode`).
    SameType,
}

/// `scope` 에 드는 펼칠 수 있는 노드 경로.
pub fn scope_paths(nodes: &[LoadedNode], target: &str, scope: TreeScope) -> Vec<String> {
    let Some(me) = nodes.iter().find(|n| n.path == target) else {
        return Vec::new();
    };
    let prefix = format!("{target}/");
    nodes
        .iter()
        .filter(|n| n.expandable)
        .filter(|n| match scope {
            TreeScope::Subtree => n.path == target || n.path.starts_with(&prefix),
            TreeScope::SameLevel => n.depth == me.depth,
            TreeScope::SameType => n.kind == me.kind,
        })
        .map(|n| n.path.clone())
        .collect()
}

/// `path` 의 조상 경로(가까운 것이 뒤). `/a/b/c` → `/a`, `/a/b`.
pub fn ancestors(path: &str) -> Vec<String> {
    path.char_indices()
        .skip(1)
        .filter(|&(_, ch)| ch == '/')
        .map(|(i, _)| path[..i].to_owned())
        .collect()
}

/// 노드 하나를 펼치거나 접는다. 읽지 못했던 자식 목록은 이때 다시 읽게 한다(#192).
fn toggle_expanded(state: &mut AppState, path: &str) {
    state.failed_children.remove(path);
    if !state.expanded.remove(path) {
        state.expanded.insert(path.to_owned());
    }
}

/// 범위의 노드를 펼치거나 접는다. 아직 읽지 않은 이미지·속성 노드는 펼치지 않는다(한꺼번에 수천
/// 개를 읽지 않게). 고른 노드 자신은 원본처럼 늘 펼치거나 접는다.
pub fn apply_scope(state: &mut AppState, target: &str, scope: TreeScope, expand: bool) {
    let nodes = loaded_nodes(state);
    for path in scope_paths(&nodes, target, scope) {
        let loaded =
            state.dir_blocks.contains_key(&path) || state.image_children.contains_key(&path);
        state.failed_children.remove(&path);
        if !expand {
            state.expanded.remove(&path);
        } else if loaded || path == target {
            state.expanded.insert(path);
        }
    }
}

/// 탐색 기록에서 이전(`back` 참)·다음 노드로 간다(`tsmi2Prev`·`tsmi2Next`). 기록에 다시 넣지 않고,
/// 조상을 펼쳐 노드가 보이게 하며, 이미지면 미리보기를 연다.
pub fn navigate_history(state: &mut AppState, back: bool) {
    let target = if back {
        state.history.move_prev().cloned()
    } else {
        state.history.move_next().cloned()
    };
    let Some(path) = target else {
        return;
    };
    for a in ancestors(&path) {
        state.expanded.insert(a);
    }
    state.selected = Some(path.clone());
    if let Some(logical) = unity_logical_path(&path) {
        // Unity 줄은 고를 때처럼 Unity 패널이 미리보기·저장 대상을 따라가게 한다.
        state.unity_reveal = Some(logical.to_owned());
    } else if path.ends_with(".img") {
        load_image_view(state, &path);
    }
}

/// 열린 파일 이름을 앞에 붙인 전체 경로(`FullPathToFile`, 원본은 `.wz` 를 뺀 파일 이름부터).
pub fn full_path(state: &AppState, path: &str) -> String {
    let file = state
        .archive_path
        .as_deref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|n| {
            n.strip_suffix(".wz")
                .or_else(|| n.strip_suffix(".WZ"))
                .unwrap_or(n)
        })
        .unwrap_or("");
    format!("{file}{path}")
}

/// 이미지 자식 목록을 워커에 맡긴다. `node.list` 와 같은 코드(`wz-app`)로 읽고, 결과는
/// [`poll_ops`] 가 받아 `image_children` 에 넣는다.
fn request_image_children(state: &mut AppState, path: &str) {
    if let Some(logical) = unity_logical_path(path) {
        let Some(root) = state.unity_tree.clone() else {
            return;
        };
        if state.pending_children.insert(path.to_string()) {
            state
                .ops
                .request_children_as(root, logical.to_string(), path.to_string());
        }
        return;
    }
    let Some(root) = state.archive_path.clone() else {
        return;
    };
    if state.pending_children.insert(path.to_string()) {
        state.ops.request_children(root, path.to_string());
    }
}

/// 워커가 끝낸 `wz-app` 연산 결과를 받는다. 매 프레임 부른다.
pub fn poll_ops(state: &mut AppState, ctx: &egui::Context) {
    use crate::app_ops::OpsDone;
    state.ops.set_waker(ctx);
    let mut changed = false;
    while let Some(done) = state.ops.try_recv() {
        changed = true;
        match done {
            OpsDone::Children { root, path, result } => {
                // 그사이 다른 파일(Unity 줄이면 다른 폴더)을 열었으면 버린다. 대기 표시도 지금
                // 루트의 요청 것이므로 건드리지 않는다(지우면 같은 경로를 다시 요청한다).
                let current = if unity_logical_path(&path).is_some() {
                    state.unity_tree.as_deref()
                } else {
                    state.archive_path.as_deref()
                };
                if current != Some(root.as_path()) {
                    continue;
                }
                state.pending_children.remove(&path);
                match result {
                    Ok(children) => {
                        state.failed_children.remove(&path);
                        state.image_children.insert(path, children);
                    }
                    // 빈 목록으로 캐시하지 않는다: 다시 펼치면 다시 읽는다(#192).
                    Err(err) => {
                        state.status = format!("자식 목록을 읽지 못했다 ({path}): {err}");
                        state.failed_children.insert(path);
                    }
                }
            }
            OpsDone::Anim { out, result } => {
                state.status = match result {
                    Ok(()) => format!("애니메이션 저장: {}", out.display()),
                    Err(err) => format!("애니메이션 저장 실패: {err}"),
                };
            }
            OpsDone::Png { out, result } => {
                state.status = match result {
                    Ok(()) => format!("PNG 저장: {}", out.display()),
                    Err(err) => format!("PNG 저장 실패: {err}"),
                };
            }
        }
    }
    if changed {
        ctx.request_repaint();
    }
}

// 캔버스 탐색은 wz_core::image::Node::first_canvas() 를 사용한다 (단일 규칙).

// ── 맵 로딩 ───────────────────────────────────────────────────────────

pub fn render_row(ui: &mut egui::Ui, state: &mut AppState, row: &TreeRow) {
    ui.horizontal(|ui| {
        ui.add_space((row.depth as f32) * 14.0);
        if row.expandable {
            let label = if row.expanded { "▼" } else { "▶" };
            if ui.small_button(label).clicked() {
                toggle_expanded(state, &row.path);
            }
        } else {
            ui.add_space(18.0);
        }
        let selected = state.selected.as_deref() == Some(row.path.as_str());
        let text = format!("{}  [{}]", row.name, row.kind);
        let resp = ui.selectable_label(selected, text);
        // Unity 줄은 미리보기·지역판·PNG·Ogg 저장을 Unity 패널이 맡는다.
        if let Some(logical) = unity_logical_path(&row.path) {
            if resp.clicked() {
                state.select_path(row.path.clone());
                state.unity_reveal = Some(logical.to_string());
            }
            resp.context_menu(|ui| {
                if ui.button("경로 복사").clicked() {
                    ui.ctx().copy_text(logical.to_string());
                    ui.close();
                }
                if ui.button("트리에서 닫기").clicked() {
                    state.close_unity_tree();
                    ui.close();
                }
            });
            return;
        }
        if resp.clicked() {
            state.select_path(row.path.clone());
            if row.kind == "img" {
                load_image_view(state, &row.path);
            }
        }
        resp.context_menu(|ui| {
            if ui.button("경로 복사").clicked() {
                ui.ctx().copy_text(row.path.clone());
                ui.close();
            }
            if ui.button("전체 경로 복사").clicked() {
                ui.ctx().copy_text(full_path(state, &row.path));
                state.status = "현재 선택한 노드의 전체 경로를 복사했습니다.".into();
                ui.close();
            }
            ui.separator();
            for (label, scope, expand) in [
                ("모두 펼치기", TreeScope::Subtree, true),
                ("모두 접기", TreeScope::Subtree, false),
                ("같은 단계 펼치기", TreeScope::SameLevel, true),
                ("같은 단계 접기", TreeScope::SameLevel, false),
                ("같은 종류 펼치기", TreeScope::SameType, true),
                ("같은 종류 접기", TreeScope::SameType, false),
            ] {
                if ui.button(label).clicked() {
                    apply_scope(state, &row.path, scope, expand);
                    ui.close();
                }
            }
            ui.separator();
            if row.kind == "img" {
                if ui.button("XML 내보내기").clicked() {
                    if let Some(arch) = state.shared_archive.lock().unwrap().clone() {
                        if let Some(off) = arch.find_entry_offset(&row.path) {
                            if let Ok(mut node) = arch.parse_image_at(off) {
                                if node.name.is_empty() {
                                    node.name = std::sync::Arc::from(row.name.as_str());
                                }
                                if let Some(out) = rfd::FileDialog::new()
                                    .add_filter("XML", &["xml"])
                                    .set_file_name(format!("{}.xml", row.name))
                                    .save_file()
                                {
                                    let xml =
                                        wz_image::export_node_to_xml(&node, Some(arch.source()));
                                    let _ = std::fs::write(out, xml.as_bytes());
                                }
                            }
                        }
                    }
                    ui.close();
                }
                if ui.button("Canvas PNG 저장").clicked() {
                    // `wz export-png`·`canvas.export_png` 와 같은 변환(이미지 아래 첫 캔버스).
                    // 만들고 쓰는 일은 워커가 하고 결과는 상태 표시줄에 나온다.
                    if let Some(root) = state.archive_path.clone() {
                        if let Some(out) = rfd::FileDialog::new()
                            .add_filter("PNG", &["png"])
                            .set_file_name(format!("{}.png", row.name))
                            .save_file()
                        {
                            state.status = format!("PNG 만드는 중: {}", out.display());
                            state.ops.request_png(root, row.path.clone(), out);
                        }
                    }
                    ui.close();
                }
            }
        });
    });
}

/// 파일 이름에서 WZ 종류를 읽는다(`Character_000.wz` → `Character`, `Mob.wz` → `Mob`).
pub fn wz_kind_of_file(path: &std::path::Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let kind = match stem.rsplit_once('_') {
        Some((head, tail)) if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => stem,
    };
    Some(kind.to_owned())
}

/// `segs`(폴더…, 이미지, 이미지 안 경로…)를 트리에서 찾아 `/A/B/x.img/inner` 경로로 돌려준다.
/// 빈 조각은 아무 폴더다. 이름은 대소문자를 가리지 않는다(원본 `FindNodeByPath(…, true, …)`).
pub fn resolve_object_path(
    tree: &DirTree,
    dir_blocks: &std::collections::HashMap<String, usize>,
    segs: &[String],
) -> Option<String> {
    fn walk(
        tree: &DirTree,
        dir_blocks: &std::collections::HashMap<String, usize>,
        block: &wz_core::dirtree::DirBlock,
        prefix: &str,
        segs: &[String],
    ) -> Option<String> {
        let (seg, rest) = segs.split_first()?;
        let sub = |name: &str| {
            let path = format!("{prefix}/{name}");
            let block = tree.blocks.get(*dir_blocks.get(&path)?)?;
            Some((path, block))
        };
        if seg.is_empty() {
            // 아무 폴더: 폴더마다 나머지를 찾아본다.
            return block
                .entries
                .iter()
                .filter(|e| e.node_type == nt::DIRECTORY)
                .filter_map(|e| sub(e.name.as_deref()?))
                .find_map(|(path, b)| walk(tree, dir_blocks, b, &path, rest));
        }
        let entry = block.entries.iter().find(|e| {
            e.name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(seg))
        })?;
        let name = entry.name.as_deref()?;
        if entry.node_type == nt::DIRECTORY {
            let (path, b) = sub(name)?;
            if rest.is_empty() {
                return Some(path);
            }
            walk(tree, dir_blocks, b, &path, rest)
        } else {
            // 이미지: 안쪽 경로는 읽을 때 확인한다.
            let mut path = format!("{prefix}/{name}");
            for inner in rest {
                path.push('/');
                path.push_str(inner);
            }
            Some(path)
        }
    }
    walk(tree, dir_blocks, &tree.root, "", segs)
}

/// `/A/x.img/a/b` 의 이미지 안 경로(`a/b`)가 실제로 있는지 이미지를 읽어 본다. 이미지 안 경로가
/// 없으면 참이다. 이름은 대소문자를 가리지 않는다.
pub fn inner_path_exists(ft: &crate::state::FileTree<'_>, path: &str) -> bool {
    let Some(end) = path.find(".img") else {
        return true;
    };
    let (image, inner) = path.split_at(end + 4);
    let segs: Vec<&str> = inner.split('/').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return true;
    }
    let Some(offset) = ft.tree.find_offset(image) else {
        return false;
    };
    let Ok(root) = ft.archive.parse_image_at(offset) else {
        return false;
    };
    let mut node = &root;
    for seg in segs {
        let next = node
            .children
            .iter()
            .chain(node.object_children())
            .find(|c| c.name.eq_ignore_ascii_case(seg));
        match next {
            Some(n) => node = n,
            None => return false,
        }
    }
    true
}

/// 문자열 검색 결과에서 객체 노드로 간다(원본 `listViewExStringFind`). 연 파일 가운데 종류가
/// 맞는 파일에서 후보 경로를 차례로 찾고, 처음 찾은 노드를 보인다.
///
/// # Errors
///
/// 찾지 못하면 상태 줄에 쓸 문장.
pub fn jump_to_string_result(state: &mut AppState, id: i32, full_path: &str) -> Result<(), String> {
    if state.loading {
        return Err("파일을 읽는 중이다. 다 읽은 뒤에 다시 골라 주세요.".into());
    }
    let candidates = wz_db::tree_nav::object_paths_for_string(&id.to_string(), full_path);
    if candidates.is_empty() {
        return Err(format!("이 문자열의 객체 노드를 모른다: {full_path}"));
    }
    let files: Vec<std::path::PathBuf> = state.open_files().into_iter().map(|(p, _)| p).collect();
    for cand in &candidates {
        for file in &files {
            let Some(kind) = wz_kind_of_file(file) else {
                continue;
            };
            // 나뉜 팩(`Character/Weapon/Weapon_000.wz`)은 경로 중간 조각이 파일 종류다.
            for (k, seg) in cand.iter().enumerate() {
                if !seg.eq_ignore_ascii_case(&kind) {
                    continue;
                }
                let found = state.file_tree(file).and_then(|ft| {
                    let path = resolve_object_path(ft.tree, ft.dir_blocks, &cand[k + 1..])?;
                    inner_path_exists(&ft, &path).then_some(path)
                });
                if let Some(found) = found {
                    state.activate_path(file);
                    state.select_path(found.clone());
                    if let Some(end) = found.find(".img") {
                        load_image_view(state, &found[..end + 4]);
                    }
                    state.status = format!("이동: {}", found);
                    return Ok(());
                }
            }
        }
    }
    let shown = if candidates.len() == 1 {
        candidates[0].join("/")
    } else {
        format!("({})개 경로", candidates.len())
    };
    Err(format!("열린 파일에서 노드를 찾지 못했다: {shown}"))
}

/// 이미 열린 `file` 에서 `path`(`/0100100.img/stand`)를 골라 보인다. 열려 있지 않으면 `false`.
pub fn reveal_in_file(state: &mut AppState, file: &std::path::Path, path: &str) -> bool {
    if !state.activate_path(file) {
        return false;
    }
    state.select_path(path.to_owned());
    if let Some(end) = path.find(".img") {
        load_image_view(state, &path[..end + 4]);
    }
    true
}

/// 맵 이미지의 이름(`100000000.img`)인지. 맵 번호는 아홉 자리다.
fn is_map_image(name: &str) -> bool {
    name.strip_suffix(".img")
        .is_some_and(|id| id.len() == 9 && id.bytes().all(|b| b.is_ascii_digit()))
}

fn load_image_view(state: &mut AppState, path: &str) {
    if state.image_textures.contains_key(path) {
        state.current_image_path = Some(path.to_string());
        return;
    }
    let Some(tree) = &state.tree else {
        return;
    };
    let archive = state.shared_archive.lock().unwrap().clone();
    let Some(archive) = archive else {
        return;
    };
    let name = path.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
    let offset = archive
        .find_entry_offset(path)
        .or_else(|| archive.find_entry_offset(name))
        .or_else(|| {
            tree.root
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some(name))
                .and_then(|e| e.offset)
        });
    let Some(off) = offset else {
        state.current_image_info = Some(format!("엔트리를 찾을 수 없음: {name}"));
        state.current_image_path = Some(path.to_string());
        return;
    };
    let Ok(node) = archive.parse_image_at(off) else {
        state.current_image_info = Some("이미지 파싱 실패".into());
        state.current_image_path = Some(path.to_string());
        return;
    };
    let png_ref = node.first_canvas();
    if let Some(pr) = png_ref {
        state.current_image_info = Some(format!(
            "canvas: {}x{} format={} scale={} pages={}",
            pr.width, pr.height, pr.format, pr.scale, pr.pages
        ));
    } else {
        state.current_image_info = Some("캔버스 없음".into());
    }
    state.current_image_path = Some(path.to_string());
}

// ── 아바타 렌더링 (PoC 3.6) ──────────────────────────────────────────

#[cfg(test)]
mod nav_tests {
    use super::*;
    use crate::app_ops::TreeChild;
    use wz_core::dirtree::{DirBlock, RawEntry};

    fn entry(node_type: u8, name: &str) -> RawEntry {
        RawEntry {
            node_type,
            name: Some(name.into()),
            name_ref: None,
            data_len: 0,
            cs32: 0,
            file_pos: 0,
            offset: None,
        }
    }

    /// `/A/{A1/{x.img}, a.img}`, `/B/{b.img}`, `/top.img`. 블록은 전위 순서: A, A1, B.
    fn tree() -> DirTree {
        DirTree {
            root: DirBlock {
                entries: vec![
                    entry(nt::DIRECTORY, "A"),
                    entry(nt::DIRECTORY, "B"),
                    entry(nt::IMAGE, "top.img"),
                ],
            },
            blocks: vec![
                DirBlock {
                    entries: vec![entry(nt::DIRECTORY, "A1"), entry(nt::IMAGE, "a.img")],
                },
                DirBlock {
                    entries: vec![entry(nt::IMAGE, "x.img")],
                },
                DirBlock {
                    entries: vec![entry(nt::IMAGE, "b.img")],
                },
            ],
        }
    }

    fn child(name: &str, kind: &str, expandable: bool) -> TreeChild {
        TreeChild {
            name: name.into(),
            kind: kind.into(),
            expandable,
        }
    }

    fn state() -> AppState {
        let mut state = AppState::default();
        let tree = tree();
        state.dir_blocks = dir_block_map(&tree);
        state.tree = Some(tree);
        state.image_children.insert(
            "/top.img".into(),
            vec![child("move", "prop", true), child("info", "prop", true)],
        );
        state
            .image_children
            .insert("/top.img/move".into(), vec![child("0", "canvas", false)]);
        state
    }

    #[test]
    fn dir_blocks_follow_preorder_and_rows_nest() {
        let mut state = state();
        assert_eq!(state.dir_blocks.get("/A"), Some(&0));
        assert_eq!(state.dir_blocks.get("/A/A1"), Some(&1));
        assert_eq!(state.dir_blocks.get("/B"), Some(&2));

        for p in ["/A", "/A/A1", "/top.img", "/top.img/move"] {
            state.expanded.insert(p.into());
        }
        let tree = state.tree.clone().unwrap();
        let mut rows = Vec::new();
        build_rows(&mut rows, &tree, &mut state, 0, "");
        let got: Vec<(usize, &str)> = rows.iter().map(|r| (r.depth, r.path.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (0, "/A"),
                (1, "/A/A1"),
                (2, "/A/A1/x.img"),
                (1, "/A/a.img"),
                (0, "/B"),
                (0, "/top.img"),
                (1, "/top.img/move"),
                (2, "/top.img/move/0"),
                (1, "/top.img/info"),
            ]
        );
        // `info` 는 아직 읽지 않았지만 접혀 있으니 요청하지 않는다.
        assert!(state.pending_children.is_empty());
    }

    #[test]
    fn scopes_pick_subtree_level_and_type() {
        let mut state = state();
        let nodes = loaded_nodes(&state);
        assert_eq!(
            scope_paths(&nodes, "/A", TreeScope::Subtree),
            vec!["/A", "/A/A1", "/A/A1/x.img", "/A/a.img"]
        );
        assert_eq!(
            scope_paths(&nodes, "/A", TreeScope::SameLevel),
            vec!["/A", "/B", "/top.img"]
        );
        assert_eq!(
            scope_paths(&nodes, "/top.img/move", TreeScope::SameType),
            vec!["/top.img/move", "/top.img/info"]
        );

        // 모두 펼치기는 읽어 둔 것만 펼친다(이미지는 읽지 않았으니 그대로).
        apply_scope(&mut state, "/A", TreeScope::Subtree, true);
        let mut expanded: Vec<&String> = state.expanded.iter().collect();
        expanded.sort();
        assert_eq!(expanded, vec!["/A", "/A/A1"]);
        apply_scope(&mut state, "/A", TreeScope::Subtree, false);
        assert!(state.expanded.is_empty());
    }

    #[test]
    fn history_navigation_reveals_the_node() {
        let mut state = state();
        state.select_path("/A/A1/x.img".into());
        state.select_path("/top.img/move/0".into());
        assert_eq!(state.history.prev_count(), 1);
        state.expanded.clear();
        navigate_history(&mut state, true);
        assert_eq!(state.selected.as_deref(), Some("/A/A1/x.img"));
        assert!(state.expanded.contains("/A") && state.expanded.contains("/A/A1"));
        navigate_history(&mut state, false);
        assert_eq!(state.selected.as_deref(), Some("/top.img/move/0"));
        assert!(state.expanded.contains("/top.img/move"));
        // 기록을 따라 움직여도 새 항목을 넣지 않는다.
        assert_eq!(state.history.count(), 2);
    }

    #[test]
    fn object_paths_resolve_with_any_folder_and_case() {
        let state = state();
        let tree = state.tree.as_ref().unwrap();
        let v = |x: &[&str]| x.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let r = |segs: &[&str]| resolve_object_path(tree, &state.dir_blocks, &v(segs));
        assert_eq!(r(&["a", "A1", "X.img"]).as_deref(), Some("/A/A1/x.img"));
        assert_eq!(
            r(&["", "A1", "x.img", "move"]).as_deref(),
            Some("/A/A1/x.img/move")
        );
        assert_eq!(r(&["", "b.img"]).as_deref(), Some("/B/b.img"));
        assert_eq!(r(&["B"]).as_deref(), Some("/B"));
        assert_eq!(r(&["C", "x.img"]), None);
        assert_eq!(
            wz_kind_of_file(std::path::Path::new("/d/Character_000.wz")).as_deref(),
            Some("Character")
        );
        assert_eq!(
            wz_kind_of_file(std::path::Path::new("Mob.wz")).as_deref(),
            Some("Mob")
        );
        assert_eq!(
            wz_kind_of_file(std::path::Path::new("Map_Map.wz")).as_deref(),
            Some("Map_Map")
        );
    }

    #[test]
    fn jump_checks_the_path_inside_the_image() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Item.wz");
        std::fs::write(&file, corpus_builder::props_pkg1()).unwrap();
        let archive = std::sync::Arc::new(wz_core::WzArchive::open(&file).unwrap());
        let tree = archive.read_tree().unwrap();
        let blocks = dir_block_map(&tree);
        let ft = crate::state::FileTree {
            tree: &tree,
            dir_blocks: &blocks,
            archive: &archive,
        };
        assert!(inner_path_exists(&ft, "/01000000.img"));
        assert!(inner_path_exists(&ft, "/01000000.img/info/reqLevel"));
        assert!(inner_path_exists(&ft, "/01000000.img/INFO"));
        assert!(!inner_path_exists(&ft, "/01000000.img/nope"));
        assert!(!inner_path_exists(&ft, "/missing.img/info"));
    }

    #[test]
    fn query_paths_get_the_tree_form() {
        // 검색 결과는 `Character/01000000.img` 처럼 앞 `/` 가 없다.
        let mut state = state();
        state.select_path("A/A1/x.img".into());
        assert_eq!(state.selected.as_deref(), Some("/A/A1/x.img"));
        assert!(state.expanded.contains("/A") && state.expanded.contains("/A/A1"));
        state.select_path("/top.img".into());
        state.expanded.clear();
        navigate_history(&mut state, true);
        assert_eq!(state.selected.as_deref(), Some("/A/A1/x.img"));
        assert!(state.expanded.contains("/A/A1"));
    }

    #[test]
    fn full_path_starts_with_the_file_name_without_wz() {
        let state = AppState {
            archive_path: Some("/data/Mob.wz".into()),
            ..AppState::default()
        };
        assert_eq!(
            full_path(&state, "/0100100.img/move"),
            "Mob/0100100.img/move"
        );
        assert_eq!(ancestors("/a/b/c"), vec!["/a", "/a/b"]);
    }
}

#[cfg(test)]
mod packs_queue_tests {
    use super::*;
    use wz_core::dirtree::DirBlock;

    #[test]
    fn packs_found_by_the_loader_open_right_after_it() {
        let mut state = AppState::default();
        let (tx, rx) = crossbeam_channel::unbounded();
        state.loading = true;
        state.load_rx = Some(rx);
        state.archive_path = Some("Base.wz".into());
        let later = std::path::PathBuf::from("Later.wz");
        state.open_queue.push_back(later.clone());
        tx.send(LoadMsg::Loaded {
            tree: DirTree {
                root: DirBlock { entries: vec![] },
                blocks: vec![],
            },
            packs: vec!["a.ms".into(), "b.mn".into()],
        })
        .unwrap();
        poll_load_result(&mut state, &egui::Context::default());
        // a.ms 를 읽기 시작했고, b.mn 이 먼저 고른 파일보다 앞에 기다린다.
        assert!(state.loading);
        assert_eq!(
            state.archive_path.as_deref(),
            Some(std::path::Path::new("a.ms"))
        );
        assert_eq!(
            state.open_queue.iter().cloned().collect::<Vec<_>>(),
            vec![std::path::PathBuf::from("b.mn"), later]
        );
    }
}

#[cfg(test)]
mod sort_cache_tests {
    use super::*;
    use crate::panels::options::TreeSort;

    #[test]
    fn sorted_orders_are_cached_per_directory_and_sort() {
        let mut state = AppState::default();
        let names: Vec<String> = ["10.img", "2.img"].map(String::from).to_vec();
        assert_eq!(*sort_order(&mut state, "/Mob", &names), vec![0, 1]);
        assert!(
            state.tree_sort_cache.is_empty(),
            "정렬이 꺼져 있으면 두지 않는다"
        );
        state.tree_sort = Some(TreeSort::Natural);
        let first = sort_order(&mut state, "/Mob", &names);
        assert_eq!(*first, vec![1, 0]);
        let again = sort_order(&mut state, "/Mob", &names);
        assert!(
            Arc::ptr_eq(&first, &again),
            "같은 디렉터리는 다시 정렬하지 않는다"
        );
        // 항목 수가 바뀌면 다시 만든다.
        let more: Vec<String> = ["10.img", "2.img", "1.img"].map(String::from).to_vec();
        assert_eq!(*sort_order(&mut state, "/Mob", &more), vec![2, 1, 0]);
        // 다시 연 아카이브(새 주소)는 옛 순서를 쓰지 않는다.
        let swapped: Vec<String> = ["1.img", "2.img", "10.img"].map(String::from).to_vec();
        let dir = tempfile::tempdir().unwrap();
        let wz = dir.path().join("UI.wz");
        std::fs::write(&wz, corpus_builder::chat_balloon_pkg1()).unwrap();
        state.archive = Some(Arc::new(wz_core::WzArchive::open(&wz).unwrap()));
        assert_eq!(*sort_order(&mut state, "/Mob", &swapped), vec![0, 1, 2]);
        state.archive = None;
        state.tree_sort_cache.retain(|k, _| k.0 == 0);
        state.tree_sort = Some(TreeSort::ImgId);
        assert_eq!(state.tree_sort_cache.len(), 1);
        sort_order(&mut state, "/Mob", &more);
        assert_eq!(state.tree_sort_cache.len(), 2);
    }

    #[test]
    fn unity_paths_live_under_their_own_root_row() {
        assert_eq!(unity_logical_path(UNITY_ROOT), Some(""));
        assert_eq!(
            unity_logical_path("/[Classic World]/Character/00002000.img"),
            Some("Character/00002000.img")
        );
        assert_eq!(unity_logical_path("/Character/x.img"), None);
        assert_eq!(unity_logical_path("/[Classic World]x"), None);
    }

    /// 워커가 자식 목록을 다 보낼 때까지 받는다.
    fn settle(state: &mut AppState) {
        let ctx = egui::Context::default();
        for _ in 0..500 {
            poll_ops(state, &ctx);
            if state.pending_children.is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("자식 목록이 오지 않았다: {:?}", state.pending_children);
    }

    fn unity_rows(state: &mut AppState) -> Vec<String> {
        let mut rows = Vec::new();
        build_unity_rows(&mut rows, state);
        settle(state);
        let mut rows = Vec::new();
        build_unity_rows(&mut rows, state);
        rows.iter()
            .map(|r| format!("{}{} [{}]", "  ".repeat(r.depth), r.name, r.kind))
            .collect()
    }

    /// 자식 목록을 읽지 못하면 빈 목록으로 캐시하지 않고, 매 프레임 다시 요청하지도 않는다.
    /// 접었다 펴면 다시 읽는다(#192).
    #[test]
    fn failed_children_are_not_cached_and_retry_on_reexpand() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Props.wz");
        let mut state = AppState {
            archive_path: Some(root.clone()),
            ..AppState::default()
        };
        let path = "/canvas.img".to_owned();
        state.pending_children.insert(path.clone());
        state.ops.publish(crate::app_ops::OpsDone::Children {
            root: root.clone(),
            path: path.clone(),
            result: Err("끊김".to_owned()),
        });
        poll_ops(&mut state, &egui::Context::default());
        assert!(!state.image_children.contains_key(&path));
        assert!(state.failed_children.contains(&path));

        let mut rows = Vec::new();
        build_node_rows(&mut rows, &mut state, 1, &path);
        assert!(rows[0].name.starts_with("읽지 못함"), "{:?}", rows[0].name);
        assert!(
            !state.pending_children.contains(&path),
            "다시 요청하지 않는다"
        );

        // 접었다 펴면 실패 표시를 지워 다시 읽는다.
        state.expanded.insert(path.clone());
        toggle_expanded(&mut state, &path);
        assert!(!state.expanded.contains(&path));
        toggle_expanded(&mut state, &path);
        assert!(state.expanded.contains(&path));
        let mut rows = Vec::new();
        build_node_rows(&mut rows, &mut state, 1, &path);
        assert_eq!(rows[0].name, "불러오는 중…");
        assert!(state.pending_children.contains(&path));
    }

    #[test]
    fn classic_folder_rows_expand_through_virtual_paths() {
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let mut state = AppState::default();
        state.open_unity_tree(dir.path().to_path_buf());
        let rows = unity_rows(&mut state);
        assert!(rows[0].starts_with("Base (Classic World: "), "{rows:?}");
        assert_eq!(
            rows[1..],
            ["  Character [dir]", "  Etc [dir]", "  Sound [dir]"],
            "{rows:?}"
        );

        state.expanded.insert(format!("{UNITY_ROOT}/Character"));
        state
            .expanded
            .insert(format!("{UNITY_ROOT}/Character/00002000.img"));
        // 펼친 단계마다 한 번씩 읽는다(폴더 → 이미지).
        let _ = unity_rows(&mut state);
        let rows = unity_rows(&mut state);
        assert!(
            rows.contains(&"    00002000.img [img]".to_string()),
            "{rows:?}"
        );
        assert!(rows.contains(&"      info [val]".to_string()), "{rows:?}");
        assert!(rows.contains(&"      stand [prop]".to_string()), "{rows:?}");

        // 뒤로 가기도 고를 때처럼 Unity 패널이 그 마디를 따라간다.
        state.select_path(format!("{UNITY_ROOT}/Character"));
        state.select_path(format!("{UNITY_ROOT}/Etc"));
        state.unity_reveal = None;
        navigate_history(&mut state, true);
        assert_eq!(state.unity_reveal.as_deref(), Some("Character"));
        navigate_history(&mut state, false);
        assert_eq!(state.unity_reveal.as_deref(), Some("Etc"));

        // 트리 검색은 접힌 가지 아래 이미지까지 찾아 그 부모 줄을 펼친다.
        state.expanded.remove(&format!("{UNITY_ROOT}/Character"));
        reveal_unity_matches(&mut state, "00002000");
        assert!(state.expanded.contains(&format!("{UNITY_ROOT}/Character")));
        assert!(state
            .unity_paths
            .as_ref()
            .unwrap()
            .contains(&"Character/00002000.img".to_owned()));

        // 옛 폴더의 늦은 응답은 새 폴더의 대기 표시를 지우지 않고 버린다.
        let row = format!("{UNITY_ROOT}/Etc");
        state.image_children.remove(&row);
        state.pending_children.insert(row.clone());
        state.ops.publish(crate::app_ops::OpsDone::Children {
            root: dir.path().join("elsewhere"),
            path: row.clone(),
            result: Ok(Vec::new()),
        });
        poll_ops(&mut state, &egui::Context::default());
        assert!(state.pending_children.contains(&row));
        assert!(!state.image_children.contains_key(&row));
        state.pending_children.remove(&row);

        // 다른 폴더를 붙이면 읽어 둔 줄은 버린다.
        state.open_unity_tree(dir.path().join("elsewhere"));
        assert!(!state
            .image_children
            .keys()
            .any(|k| unity_logical_path(k).is_some()));
        state.close_unity_tree();
        assert!(state.unity_tree.is_none());
        // 탐색 기록에서도 Unity 줄이 빠져, 뒤로 가기가 닫은 폴더의 줄을 고르지 않는다.
        assert!(state
            .history
            .items()
            .iter()
            .all(|p| unity_logical_path(p).is_none()));
        navigate_history(&mut state, true);
        assert!(state.unity_reveal.is_none());
        let mut rows = Vec::new();
        build_unity_rows(&mut rows, &mut state);
        assert!(rows.is_empty());
    }
}
