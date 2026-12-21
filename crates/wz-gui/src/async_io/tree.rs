// wz-gui — 비동기 I/O 및 백그라운드 파싱.
//
// `docs/gui-architecture.md` §5: UI 스레드는 블로킹 I/O 를 하지 않는다.
// 워커 스레드가 결과를 채널로 보내고, UI 스레드는 `poll_load_result` 로
// 매 프레임 폴링한다.

use crossbeam_channel;

use super::*;
use crate::state::{AppState, LoadMsg, TreeRow};
use wz_core::dirtree::node_type as nt;
use wz_core::dirtree::DirTree;

// ── 파일 열기 ─────────────────────────────────────────────────────────

pub fn poll_load_result(state: &mut AppState, ctx: &egui::Context) {
    let Some(rx) = &state.load_rx else {
        return;
    };
    match rx.try_recv() {
        Ok(LoadMsg::Loaded { tree }) => {
            state.status = format!("로드 완료: {} 엔트리(루트)", tree.root.entries.len());
            state.archive = state.shared_archive.lock().unwrap().clone();
            // 맵 WZ 자동 로드: 첫 이미지 엔트리를 map_path 로 설정하고 로드한다.
            let first_img = tree.root.entries.iter().find(|e| e.node_type == nt::IMAGE);
            if let Some(e) = first_img {
                if let Some(name) = &e.name {
                    state.map_path = name.to_string();
                }
            }
            state.tree = Some(tree);
            state.loading = false;
            state.load_rx = None;
            // 자동 맵 로드 (이미지 엔트리가 있을 때)
            if state.archive.is_some()
                && state
                    .tree
                    .as_ref()
                    .map(|t| t.root.entries.iter().any(|e| e.node_type == nt::IMAGE))
                    .unwrap_or(false)
            {
                load_map_by_path(state);
            }
            ctx.request_repaint();
        }
        Ok(LoadMsg::Failed(e)) => {
            state.status = format!("로드 실패: {e}");
            state.loading = false;
            state.load_rx = None;
        }
        Err(crossbeam_channel::TryRecvError::Empty) => {}
        Err(crossbeam_channel::TryRecvError::Disconnected) => {
            state.loading = false;
            state.load_rx = None;
        }
    }
}

pub fn poll_map_images(state: &mut AppState, ctx: &egui::Context) {
    let Some(rx) = &state.map_images_rx else {
        return;
    };
    match rx.try_recv() {
        Ok(imgs) => {
            // back 은 이미 동기적으로 로드되었으므로 덮어쓰지 않는다.
            state.map_tile_images = imgs.tiles;
            state.map_obj_images = imgs.objs;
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

pub fn build_rows(
    rows: &mut Vec<TreeRow>,
    tree: &DirTree,
    state: &mut AppState,
    depth: usize,
    parent_path: &str,
) {
    for e in &tree.root.entries {
        let name = e
            .name
            .clone()
            .unwrap_or_else(|| format!("<ref@{}>", e.file_pos).into());
        let path = if parent_path.is_empty() {
            format!("/{}", name)
        } else {
            format!("{}/{}", parent_path, name)
        };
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

        if expanded && e.node_type == nt::IMAGE {
            if !state.image_children.contains_key(&path) {
                request_image_children(state, &path);
                rows.push(TreeRow {
                    depth: depth + 1,
                    name: "불러오는 중…".into(),
                    kind: "…".into(),
                    path: format!("{}/", path),
                    expandable: false,
                    expanded: false,
                });
            }
            if let Some(children) = state.image_children.get(&path) {
                for (cn, ct) in children {
                    rows.push(TreeRow {
                        depth: depth + 1,
                        name: cn.clone(),
                        kind: ct.clone(),
                        path: format!("{}/{}", path, cn),
                        expandable: false,
                        expanded: false,
                    });
                }
            }
        }
    }
}

/// 이미지 자식 목록을 워커에 맡긴다. `node.list` 와 같은 코드(`wz-app`)로 읽고, 결과는
/// [`poll_ops`] 가 받아 `image_children` 에 넣는다.
fn request_image_children(state: &mut AppState, path: &str) {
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
                state.pending_children.remove(&path);
                // 그사이 다른 파일을 열었으면 버린다.
                if state.archive_path.as_deref() != Some(root.as_path()) {
                    continue;
                }
                let children = result.unwrap_or_else(|err| {
                    state.status = format!("자식 목록을 읽지 못했다 ({path}): {err}");
                    Vec::new()
                });
                state.image_children.insert(path, children);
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
                if row.expanded {
                    state.expanded.remove(&row.path);
                } else {
                    state.expanded.insert(row.path.clone());
                }
            }
        } else {
            ui.add_space(18.0);
        }
        let selected = state.selected.as_deref() == Some(row.path.as_str());
        let text = format!("{}  [{}]", row.name, row.kind);
        let resp = ui.selectable_label(selected, text);
        if resp.clicked() {
            state.selected = Some(row.path.clone());
            if row.kind == "img" {
                load_image_view(state, &row.path);
            }
        }
        resp.context_menu(|ui| {
            if ui.button("경로 복사").clicked() {
                ui.ctx().copy_text(row.path.clone());
                ui.close();
            }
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
