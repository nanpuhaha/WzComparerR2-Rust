//! wz-gui — FrmWorldArchiveBrowser 워크플로 패널.
//!
//! 원본 `WzComparerR2/FrmWorldArchiveBrowser.cs` 의 몬스터/NPC 월드 아카이브
//! 열람 및 대사/도감 라인 미리보기 워크플로를 이식한다.

use crate::state::AppState;
use wz_db::linker::StringLinker;
use wz_db::world_archive::{mob_lines, npc_lines};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArchiveKind {
    #[default]
    Mob,
    Npc,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub id: i32,
    pub name: String,
    pub lines: Vec<String>,
}

#[derive(Default)]
pub struct WorldArchivePanelState {
    pub kind: ArchiveKind,
    pub filter: String,
    pub selected_id: Option<i32>,
}

/// `StringLinker` 에서 WorldArchive(Mob/NPC) 항목을 필터링해 수집한다.
pub fn collect_entries(
    linker: &StringLinker,
    kind: ArchiveKind,
    filter: &str,
    limit: usize,
) -> Vec<ArchiveEntry> {
    let q = filter.to_lowercase();
    let mut out = Vec::new();
    match kind {
        ArchiveKind::Mob => {
            for (&id, wa) in &linker.string_world_archive_mob {
                let name = linker
                    .string_mob
                    .get(&id)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| format!("Mob {id}"));
                if !q.is_empty()
                    && !name.to_lowercase().contains(&q)
                    && !id.to_string().contains(&q)
                {
                    continue;
                }
                let mb = linker
                    .string_monster_book
                    .get(&id)
                    .and_then(|s| s.desc.as_deref());
                let lines = mob_lines(wa.desc.as_deref(), mb);
                out.push(ArchiveEntry { id, name, lines });
                if out.len() >= limit {
                    break;
                }
            }
        }
        ArchiveKind::Npc => {
            for (&id, wa) in &linker.string_world_archive_npc {
                let name = linker
                    .string_npc
                    .get(&id)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| format!("Npc {id}"));
                if !q.is_empty()
                    && !name.to_lowercase().contains(&q)
                    && !id.to_string().contains(&q)
                {
                    continue;
                }
                let lines = npc_lines(wa.desc.as_deref(), None);
                out.push(ArchiveEntry { id, name, lines });
                if out.len() >= limit {
                    break;
                }
            }
        }
    }
    out
}

pub fn show(ui: &mut egui::Ui, state: &AppState, wa_state: &mut WorldArchivePanelState) {
    let Some(linker) = &state.string_linker else {
        ui.label("StringLinker가 로드되지 않았습니다.");
        return;
    };

    ui.horizontal(|ui| {
        ui.selectable_value(&mut wa_state.kind, ArchiveKind::Mob, "몬스터 (Mob)");
        ui.selectable_value(&mut wa_state.kind, ArchiveKind::Npc, "NPC");
        ui.label("필터:");
        ui.text_edit_singleline(&mut wa_state.filter);
    });

    let entries = collect_entries(linker, wa_state.kind, &wa_state.filter, 200);
    ui.label(format!("표시 항목: {}건", entries.len()));

    ui.columns(2, |cols| {
        egui::ScrollArea::vertical()
            .id_salt("wa_list")
            .max_height(160.0)
            .show(&mut cols[0], |ui| {
                for entry in &entries {
                    let selected = wa_state.selected_id == Some(entry.id);
                    if ui
                        .selectable_label(selected, format!("[{}] {}", entry.id, entry.name))
                        .clicked()
                    {
                        wa_state.selected_id = Some(entry.id);
                    }
                }
            });

        egui::ScrollArea::vertical()
            .id_salt("wa_detail")
            .max_height(160.0)
            .show(&mut cols[1], |ui| {
                if let Some(sel) = wa_state.selected_id {
                    if let Some(entry) = entries.iter().find(|e| e.id == sel) {
                        ui.heading(format!("{} ({})", entry.name, entry.id));
                        for line in &entry.lines {
                            ui.label(line);
                        }
                    } else {
                        ui.label("선택한 항목이 현재 필터에 없습니다.");
                    }
                } else {
                    ui.label("항목을 선택하면 월드 아카이브 설명을 표시합니다.");
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_db::linker::StringResult;

    #[test]
    fn collect_entries_formats_mob_and_npc_archive_lines() {
        let mut linker = StringLinker::default();
        linker.string_mob.insert(
            100100,
            StringResult {
                name: "달팽이".into(),
                ..Default::default()
            },
        );
        linker.string_world_archive_mob.insert(
            100100,
            StringResult {
                desc: Some("작은 달팽이다.".into()),
                ..Default::default()
            },
        );
        let mobs = collect_entries(&linker, ArchiveKind::Mob, "달팽", 10);
        assert_eq!(mobs.len(), 1);
        assert_eq!(mobs[0].id, 100100);
        assert!(mobs[0].lines.iter().any(|l| l.contains("작은 달팽이")));
    }
}
