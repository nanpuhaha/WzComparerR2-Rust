//! wz-gui — WzQueryControl 워크플로 패널.
//!
//! 원본 `WzComparerR2/WzQueryControl.cs` 의 검색 워크플로를 이식한다:
//! - 로드된 `DirTree` 에서 경로/엔트리 이름 검색 → 클릭 시 `state.selected` 로 이동
//! - 로드된 `StringLinker` 에서 ID·이름 검색(원본 `searchStringLinker`: 낱말·정확히·정규식), 결과를
//!   고르면 연 WZ 파일에서 그 객체 노드를 찾는다(`listViewExStringFind`)

use crate::state::AppState;
use regex::{Regex, RegexBuilder};
use wz_core::dirtree::{node_type, DirTree};
use wz_db::linker::{StringLinker, StringResult};

/// 검색 대상 카테고리(원본 `comboBoxItem2` 의 문자열 표 + WZ 트리).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryCategory {
    #[default]
    Tree,
    All,
    Eqp,
    Item,
    Map,
    Mob,
    Npc,
    Quest,
    Skill,
    SetItem,
    Reactor,
}

impl QueryCategory {
    pub const ALL: [Self; 11] = [
        Self::Tree,
        Self::All,
        Self::Eqp,
        Self::Item,
        Self::Map,
        Self::Mob,
        Self::Npc,
        Self::Quest,
        Self::Skill,
        Self::SetItem,
        Self::Reactor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "WZ 트리",
            Self::All => "문자열 전체",
            Self::Eqp => "장비 (Eqp)",
            Self::Item => "아이템 (Item)",
            Self::Map => "맵 (Map)",
            Self::Mob => "몬스터 (Mob)",
            Self::Npc => "NPC",
            Self::Quest => "퀘스트 (Quest)",
            Self::Skill => "스킬 (Skill)",
            Self::SetItem => "세트 아이템",
            Self::Reactor => "리액터 (Reactor)",
        }
    }

    /// 이 카테고리가 보는 문자열 표들(원본 `buttonItemSearchString_Click` 의 순서).
    fn tables(self, linker: &StringLinker) -> Vec<&std::collections::BTreeMap<i32, StringResult>> {
        match self {
            Self::Tree => Vec::new(),
            Self::All => vec![
                &linker.string_eqp,
                &linker.string_item,
                &linker.string_map,
                &linker.string_mob,
                &linker.string_npc,
                &linker.string_quest,
                &linker.string_skill,
                &linker.string_set_item,
                &linker.string_reactor,
            ],
            Self::Eqp => vec![&linker.string_eqp],
            Self::Item => vec![&linker.string_item],
            Self::Map => vec![&linker.string_map],
            Self::Mob => vec![&linker.string_mob],
            Self::Npc => vec![&linker.string_npc],
            Self::Quest => vec![&linker.string_quest],
            Self::Skill => vec![&linker.string_skill],
            Self::SetItem => vec![&linker.string_set_item],
            Self::Reactor => vec![&linker.string_reactor],
        }
    }
}

/// 맞춤 방식(원본 `checkBoxItemExact`·`checkBoxItemRegex`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchMode {
    /// 띄어쓰기로 나눈 낱말이 모두 들어 있다.
    #[default]
    Words,
    /// 통째로 같다.
    Exact,
    /// 정규식(원본처럼 대소문자를 가리지 않는다).
    Regex,
}

/// 검색어 하나를 맞춰 보는 도구.
#[derive(Debug)]
pub struct Matcher {
    mode: MatchMode,
    key: String,
    words: Vec<String>,
    re: Option<Regex>,
    case_sensitive: bool,
}

impl Matcher {
    /// # Errors
    ///
    /// 정규식이 틀리면 그 이유.
    pub fn new(key: &str, mode: MatchMode, case_sensitive: bool) -> Result<Self, String> {
        let re = match mode {
            MatchMode::Regex => Some(
                RegexBuilder::new(key)
                    .case_insensitive(!case_sensitive)
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|e| format!("정규식 오류: {e}"))?,
            ),
            _ => None,
        };
        let fold = |t: &str| {
            if case_sensitive {
                t.to_owned()
            } else {
                t.to_lowercase()
            }
        };
        Ok(Self {
            mode,
            key: fold(key),
            words: key.split_whitespace().map(fold).collect(),
            re,
            case_sensitive,
        })
    }

    fn fold(&self, t: &str) -> String {
        if self.case_sensitive {
            t.to_owned()
        } else {
            t.to_lowercase()
        }
    }

    /// 원본 `searchStringLinker`: 낱말 모드는 낱말마다 `texts` 중 하나에 들어 있어야 하고, 통째
    /// 모드와 정규식은 `texts` 중 하나가 맞으면 된다.
    pub fn matches_any(&self, texts: &[&str]) -> bool {
        match self.mode {
            MatchMode::Exact => texts.iter().any(|t| self.fold(t) == self.key),
            MatchMode::Regex => self
                .re
                .as_ref()
                .is_some_and(|re| texts.iter().any(|t| !t.is_empty() && re.is_match(t))),
            MatchMode::Words => {
                let folded: Vec<String> = texts.iter().map(|t| self.fold(t)).collect();
                self.words
                    .iter()
                    .all(|w| folded.iter().any(|t| t.contains(w.as_str())))
            }
        }
    }
}

/// 검색 결과 한 행.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryHit {
    pub label: String,
    /// 트리 결과의 경로(고르면 그 노드로 간다).
    pub path: Option<String>,
    pub detail: String,
    /// 문자열 결과의 `(ID, 문자열 노드 경로)`. 고르면 그 객체 노드를 연 파일에서 찾는다.
    pub string: Option<(i32, String)>,
}

/// 패널 상태.
#[derive(Default)]
pub struct QueryPanelState {
    pub query: String,
    pub category: QueryCategory,
    pub case_sensitive: bool,
    pub mode: MatchMode,
    pub results: Vec<QueryHit>,
    pub status: String,
}

/// 결과 상한.
const LIMIT: usize = 1000;

/// Classic World 폴더의 논리 경로(이미지·소리 묶음)에서 찾는다. 낱말·정규식은 전체 경로,
/// 통째 모드는 이름을 본다. 결과 경로는 메인 트리의 Unity 줄 경로다.
pub fn search_unity(paths: &[String], matcher: &Matcher, limit: usize) -> Vec<QueryHit> {
    paths
        .iter()
        .filter(|p| {
            let name = p.rsplit('/').next().unwrap_or(p);
            matcher.matches_any(&[p.as_str(), name])
        })
        .take(limit)
        .map(|p| QueryHit {
            label: p.rsplit('/').next().unwrap_or(p).to_owned(),
            path: Some(format!("{}/{p}", crate::async_io::UNITY_ROOT)),
            detail: format!("Classic World/{p}"),
            string: None,
        })
        .collect()
}

/// `DirTree` 전체에서 엔트리를 찾는다. 낱말·정규식은 전체 경로, 통째 모드는 이름을 본다.
pub fn search_tree(tree: &DirTree, matcher: &Matcher, limit: usize) -> Vec<QueryHit> {
    struct SearchCtx<'a> {
        tree: &'a DirTree,
        matcher: &'a Matcher,
        limit: usize,
        cursor: usize,
        out: Vec<QueryHit>,
    }

    fn visit_block(ctx: &mut SearchCtx<'_>, block: &wz_core::dirtree::DirBlock, prefix: &str) {
        for entry in &block.entries {
            let name = entry.name.as_deref().unwrap_or("<참조>");
            let full_path = format!("{prefix}/{name}");
            let matches = match ctx.matcher.mode {
                MatchMode::Exact => ctx.matcher.matches_any(&[name]),
                _ => ctx.matcher.matches_any(&[&full_path]),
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
                    string: None,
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
        matcher,
        limit,
        cursor: 0,
        out: Vec::new(),
    };
    visit_block(&mut ctx, &tree.root, "");
    ctx.out
}

/// `StringLinker` 에서 ID 또는 이름으로 찾는다(원본 `searchStringLinker`).
pub fn search_strings(
    linker: &StringLinker,
    category: QueryCategory,
    matcher: &Matcher,
    limit: usize,
) -> Vec<QueryHit> {
    let mut out = Vec::new();
    for table in category.tables(linker) {
        for (&id, sr) in table {
            if !matcher.matches_any(&[&id.to_string(), &sr.name]) {
                continue;
            }
            out.push(QueryHit {
                label: format!("[{id}] {}", sr.name),
                path: None,
                detail: sr
                    .desc
                    .as_deref()
                    .and_then(|d| d.lines().next())
                    .unwrap_or_default()
                    .chars()
                    .take(80)
                    .collect(),
                string: Some((id, sr.full_path.clone())),
            });
            if out.len() >= limit {
                return out;
            }
        }
    }
    out
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, qstate: &mut QueryPanelState) {
    ui.horizontal_wrapped(|ui| {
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

        ui.radio_value(&mut qstate.mode, MatchMode::Words, "포함");
        ui.radio_value(&mut qstate.mode, MatchMode::Exact, "정확히");
        ui.radio_value(&mut qstate.mode, MatchMode::Regex, "정규식");
        ui.checkbox(&mut qstate.case_sensitive, "대소문자 구분");

        if (ui.button("검색").clicked() || enter) && !qstate.query.is_empty() {
            qstate.status.clear();
            let matcher = match Matcher::new(&qstate.query, qstate.mode, qstate.case_sensitive) {
                Ok(m) => m,
                Err(e) => {
                    qstate.status = e;
                    qstate.results.clear();
                    return;
                }
            };
            qstate.results = match qstate.category {
                QueryCategory::Tree => {
                    let mut hits = match &state.tree {
                        Some(tree) => search_tree(tree, &matcher, LIMIT),
                        None => Vec::new(),
                    };
                    // 붙인 Classic World 폴더도 접힌 가지까지 찾는다(#172).
                    if state.unity_tree.is_some() {
                        if let Some(paths) = crate::async_io::unity_paths(state) {
                            hits.extend(search_unity(
                                &paths,
                                &matcher,
                                LIMIT.saturating_sub(hits.len()),
                            ));
                        }
                    }
                    if state.tree.is_none() && state.unity_tree.is_none() {
                        qstate.status = "열린 WZ 트리나 Unity 폴더가 없습니다.".into();
                    }
                    hits
                }
                other => {
                    if let Some(linker) = &state.string_linker {
                        search_strings(linker, other, &matcher, LIMIT)
                    } else {
                        qstate.status = "StringLinker가 로드되지 않았습니다.".into();
                        Vec::new()
                    }
                }
            };
            if qstate.status.is_empty() {
                qstate.status = if qstate.results.is_empty() {
                    "검색 결과가 없습니다.".into()
                } else {
                    format!("검색 결과: {}건 (최대 {LIMIT}건)", qstate.results.len())
                };
            }
        }
    });

    if !qstate.status.is_empty() {
        ui.label(&qstate.status);
    }

    let mut picked: Option<QueryHit> = None;
    egui::ScrollArea::vertical()
        .id_salt("wz_query_results")
        .max_height(220.0)
        .show(ui, |ui| {
            for hit in &qstate.results {
                ui.horizontal(|ui| {
                    // 파일을 읽는 동안에는 다른 파일로 옮겨 가지 않는다.
                    let clickable = hit.path.is_some() || (hit.string.is_some() && !state.loading);
                    let resp = if clickable {
                        ui.selectable_label(false, &hit.label)
                    } else {
                        ui.label(&hit.label)
                    };
                    if let Some((_, full)) = &hit.string {
                        resp.clone().on_hover_text(full);
                    }
                    if clickable && resp.clicked() {
                        picked = Some(hit.clone());
                    }
                    if !hit.detail.is_empty() {
                        ui.weak(&hit.detail);
                    }
                });
            }
        });
    if let Some(hit) = picked {
        if let Some(path) = hit.path {
            // Unity 줄은 고를 때처럼 Unity 패널이 그 마디를 보인다.
            if let Some(logical) = crate::async_io::unity_logical_path(&path) {
                state.unity_reveal = Some(logical.to_owned());
            }
            state.select_path(path);
        } else if let Some((id, full)) = hit.string {
            // 원본 `listViewExStringFind`: 문자열 경로에서 객체 노드를 짐작해 연 파일에서 찾는다.
            if let Err(e) = crate::async_io::jump_to_string_result(state, id, &full) {
                qstate.status = e;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wz_core::dirtree::{DirBlock, RawEntry};

    #[test]
    fn search_unity_finds_images_under_folded_folders() {
        let paths = vec![
            "Character/00002000.img".to_owned(),
            "Etc/Data.img".to_owned(),
            "Sound/Bgm00.img".to_owned(),
        ];
        let m = Matcher::new("00002000", MatchMode::Words, false).unwrap();
        let hits = search_unity(&paths, &m, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].label, "00002000.img");
        assert_eq!(
            hits[0].path.as_deref(),
            Some("/[Classic World]/Character/00002000.img")
        );
        let exact = Matcher::new("bgm00.img", MatchMode::Exact, false).unwrap();
        assert_eq!(search_unity(&paths, &exact, 10).len(), 1);
    }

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
        let m = |k: &str, mode| Matcher::new(k, mode, false).unwrap();
        let hits = search_tree(&tree, &m("character/0100", MatchMode::Words), 50);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path.as_deref(), Some("/Character/01000000.img"));
        assert_eq!(
            search_tree(&tree, &m("01000000.img", MatchMode::Exact), 50).len(),
            1
        );
        assert_eq!(
            search_tree(&tree, &m("0100", MatchMode::Exact), 50).len(),
            0
        );
        assert_eq!(
            search_tree(&tree, &m(r"^/char.*\.img$", MatchMode::Regex), 50).len(),
            1
        );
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
        linker.string_mob.insert(
            100100,
            wz_db::linker::StringResult {
                name: "달팽이".into(),
                ..Default::default()
            },
        );
        let m = |k: &str, mode| Matcher::new(k, mode, false).unwrap();
        let hits = search_strings(
            &linker,
            QueryCategory::Item,
            &m("포션", MatchMode::Words),
            10,
        );
        assert_eq!(hits.len(), 1);
        assert!(hits[0].label.contains("2000000"));
        assert!(hits[0].label.contains("빨간 포션"));
        // 낱말은 모두 맞아야 한다(ID 와 이름 어디든).
        let all =
            |k: &str, mode| search_strings(&linker, QueryCategory::All, &m(k, mode), 10).len();
        assert_eq!(all("2000 빨간", MatchMode::Words), 1);
        assert_eq!(all("2000 파란", MatchMode::Words), 0);
        assert_eq!(all("달팽이", MatchMode::Exact), 1);
        assert_eq!(all("달팽", MatchMode::Exact), 0);
        assert_eq!(all("^100100$", MatchMode::Regex), 1);
        assert!(Matcher::new("(", MatchMode::Regex, false).is_err());
    }
}
