//! wz-gui — WzQueryControl 워크플로 패널.
//!
//! 원본 `WzComparerR2/WzQueryControl.cs` 의 검색 워크플로를 이식한다:
//! - 로드된 `DirTree` 에서 경로/엔트리 이름 검색 → 클릭 시 `state.selected` 로 이동
//! - 로드된 `StringLinker` 에서 장비/아이템/스킬/몹/맵/NPC ID·이름 검색

use crate::state::AppState;
use wz_core::dirtree::{node_type, DirTree};
use wz_db::linker::StringLinker;

/// 검색 대상 카테고리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryCategory {
    #[default]
    Tree,
    Eqp,
    Item,
    Skill,
    Mob,
    Map,
    Npc,
}

impl QueryCategory {
    pub const ALL: [Self; 7] = [
        Self::Tree,
        Self::Eqp,
        Self::Item,
        Self::Skill,
        Self::Mob,
        Self::Map,
        Self::Npc,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "WZ 트리",
            Self::Eqp => "장비 (Eqp)",
            Self::Item => "아이템 (Item)",
            Self::Skill => "스킬 (Skill)",
            Self::Mob => "몬스터 (Mob)",
            Self::Map => "맵 (Map)",
            Self::Npc => "NPC",
        }
    }
}

/// 검색 결과 한 행.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryHit {
    pub label: String,
    pub path: Option<String>,
    pub detail: String,
}

/// 패널 상태.
#[derive(Default)]
pub struct QueryPanelState {
    pub query: String,
    pub category: QueryCategory,
    pub case_sensitive: bool,
    pub results: Vec<QueryHit>,
    pub status: String,
}

/// `DirTree` 전체에서 이름/경로가 `query` 를 포함하는 엔트리를 찾는다.
pub fn search_tree(
    tree: &DirTree,
    query: &str,
    case_sensitive: bool,
    limit: usize,
) -> Vec<QueryHit> {
    let q = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    struct SearchCtx<'a> {
        tree: &'a DirTree,
        q: &'a str,
        case_sensitive: bool,
        limit: usize,
        cursor: usize,
        out: Vec<QueryHit>,
    }

    fn visit_block(ctx: &mut SearchCtx<'_>, block: &wz_core::dirtree::DirBlock, prefix: &str) {
        for entry in &block.entries {
            let name = entry.name.as_deref().unwrap_or("<참조>");
            let full_path = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            };
            let matches = if ctx.q.is_empty() {
                true
            } else if ctx.case_sensitive {
                full_path.contains(ctx.q)
            } else {
                full_path.to_lowercase().contains(ctx.q)
            };
            if matches && ctx.out.len() < ctx.limit {
                let kind = if entry.node_type == node_type::DIRECTORY {
                    "dir"
                } else {
                    "img"
                };
                ctx.out.push(QueryHit {
                    label: full_path.clone(),
                    path: Some(full_path.clone()),
                    detail: format!(
                        "{kind} · {} bytes @ {}",
                        entry.data_len,
                        entry
                            .offset
                            .map(|o| o.to_string())
                            .unwrap_or_else(|| "?".into())
                    ),
                });
            }
            if entry.node_type == node_type::DIRECTORY {
                if let Some(sub) = ctx.tree.blocks.get(ctx.cursor) {
                    ctx.cursor += 1;
                    visit_block(ctx, sub, &full_path);
                }
            }
            if ctx.out.len() >= ctx.limit {
                return;
            }
        }
    }

    let mut ctx = SearchCtx {
        tree,
        q: &q,
        case_sensitive,
        limit,
        cursor: 0,
        out: Vec::new(),
    };
    visit_block(&mut ctx, &tree.root, "");
    ctx.out
}

/// `StringLinker` 에서 ID 또는 이름으로 검색한다.
pub fn search_strings(
    linker: &StringLinker,
    category: QueryCategory,
    query: &str,
    case_sensitive: bool,
    limit: usize,
) -> Vec<QueryHit> {
    let map = match category {
        QueryCategory::Eqp => &linker.string_eqp,
        QueryCategory::Item => &linker.string_item,
        QueryCategory::Skill => &linker.string_skill,
        QueryCategory::Mob => &linker.string_mob,
        QueryCategory::Map => &linker.string_map,
        QueryCategory::Npc => &linker.string_npc,
        QueryCategory::Tree => return Vec::new(),
    };

    let q = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };

    let mut out = Vec::new();
    for (&id, sr) in map {
        let id_str = id.to_string();
        let name_matches = if q.is_empty() {
            true
        } else if case_sensitive {
            sr.name.contains(&q) || id_str.contains(&q)
        } else {
            sr.name.to_lowercase().contains(&q) || id_str.contains(&q)
        };
        if name_matches {
            out.push(QueryHit {
                label: format!("[{id}] {}", sr.name),
                path: None,
                detail: sr.desc.clone().unwrap_or_default(),
            });
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, qstate: &mut QueryPanelState) {
    ui.horizontal(|ui| {
        ui.label("검색어:");
        let enter = ui.text_edit_singleline(&mut qstate.query).lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter));

        egui::ComboBox::from_id_salt("wz_query_cat")
            .selected_text(qstate.category.label())
            .show_ui(ui, |ui| {
                for cat in QueryCategory::ALL {
                    ui.selectable_value(&mut qstate.category, cat, cat.label());
                }
            });

        ui.checkbox(&mut qstate.case_sensitive, "대소문자 구분");

        if ui.button("검색").clicked() || enter {
            qstate.results = match qstate.category {
                QueryCategory::Tree => {
                    if let Some(tree) = &state.tree {
                        search_tree(tree, &qstate.query, qstate.case_sensitive, 200)
                    } else {
                        qstate.status = "열린 WZ 트리가 없습니다.".into();
                        Vec::new()
                    }
                }
                other => {
                    if let Some(linker) = &state.string_linker {
                        search_strings(linker, other, &qstate.query, qstate.case_sensitive, 200)
                    } else {
                        qstate.status = "StringLinker가 로드되지 않았습니다.".into();
                        Vec::new()
                    }
                }
            };
            if !qstate.results.is_empty() || qstate.status.is_empty() {
                qstate.status = format!("검색 결과: {}건 (최대 200건)", qstate.results.len());
            }
        }
    });

    if !qstate.status.is_empty() {
        ui.label(&qstate.status);
    }

    egui::ScrollArea::vertical()
        .id_salt("wz_query_results")
        .max_height(180.0)
        .show(ui, |ui| {
            for hit in &qstate.results {
                ui.horizontal(|ui| {
                    if let Some(path) = &hit.path {
                        if ui.selectable_label(false, &hit.label).clicked() {
                            state.selected = Some(path.clone());
                        }
                    } else {
                        ui.label(&hit.label);
                    }
                    if !hit.detail.is_empty() {
                        ui.weak(&hit.detail);
                    }
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wz_core::dirtree::{DirBlock, RawEntry};

    #[test]
    fn search_tree_finds_nested_entries_case_insensitively() {
        let tree = DirTree {
            root: DirBlock {
                entries: vec![RawEntry {
                    node_type: node_type::DIRECTORY,
                    name: Some(Arc::from("Character")),
                    name_ref: None,
                    data_len: 0,
                    cs32: 0,
                    file_pos: 0,
                    offset: Some(100),
                }],
            },
            blocks: vec![DirBlock {
                entries: vec![RawEntry {
                    node_type: node_type::IMAGE,
                    name: Some(Arc::from("01000000.img")),
                    name_ref: None,
                    data_len: 42,
                    cs32: 0,
                    file_pos: 0,
                    offset: Some(200),
                }],
            }],
        };
        let hits = search_tree(&tree, "character/0100", false, 50);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path.as_deref(), Some("Character/01000000.img"));
    }

    #[test]
    fn search_strings_matches_id_and_name() {
        let mut linker = StringLinker::default();
        linker.string_item.insert(
            2000000,
            wz_db::linker::StringResult {
                name: "빨간 포션".into(),
                desc: Some("HP 회복".into()),
                ..Default::default()
            },
        );
        let hits = search_strings(&linker, QueryCategory::Item, "포션", false, 10);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].label.contains("2000000"));
        assert!(hits[0].label.contains("빨간 포션"));
    }
}
