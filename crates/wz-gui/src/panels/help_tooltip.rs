// wz-gui — HelpTooltip 워크플로 패널.
// 원본 `WzComparerR2/CharaSimControl/HelpTooltipRender.cs` +
// `WzComparerR2.Common/CharaSim/TooltipHelp.cs` 의 텍스트 경로 이식이다
// (#18 워크플로 동등 (B)).
//
// 워크플로 대조 (원본 → Rust):
//   `String/ToolTipHelp.img` 로드 → 그룹/단일 항목 순회
//     → `wz_db::help_groups_from_image` / `help_nodes_from_image`
//   `TooltipHelp.Title`/`Desc` + `string.Format(Desc, 0)`
//     → `TooltipHelp::text()` (`format_desc`)
//   `HelpTooltipRender.RenderHelp` 의 제목/설명 줄
//     → `HelpTooltipText::lines()`
//
// GDI 래스터(`DrawNewTooltipBack`/`TextRenderer`)는 이 패널의 범위가 아니다.
// 툴팁 텍스트 모델은 `wz-db::help_tooltip` 가 이미 C# 와 대조 검증돼 있다.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rfd::FileDialog;
use wz_db::help_tooltip::{help_groups_from_image, help_nodes_from_image, TooltipHelpGroup};

/// 패널 상태.
#[derive(Default)]
pub struct HelpTooltipPanelState {
    pub string_wz: Option<PathBuf>,
    pub status: String,
    pub groups: Vec<TooltipHelpGroup>,
    /// 단일 항목 `(경로, TooltipHelp)`.
    pub nodes: Vec<(String, wz_db::help_tooltip::TooltipHelp)>,
    pub selected: usize,
}

pub type HelpTooltipData = (
    Vec<TooltipHelpGroup>,
    Vec<(String, wz_db::help_tooltip::TooltipHelp)>,
);

/// `String_000.wz` 에서 `ToolTipHelp.img` 를 읽어 그룹/단일 항목을 모은다.
pub fn load_help_tooltips(string_wz: &Path) -> Result<HelpTooltipData, String> {
    let archive = wz_core::WzArchive::open(string_wz).map_err(|e| format!("open: {e}"))?;
    let tree = archive.read_tree().map_err(|e| format!("read_tree: {e}"))?;
    let entry = tree
        .root
        .entries
        .iter()
        .find(|e| e.name.as_deref() == Some("ToolTipHelp.img"))
        .ok_or_else(|| "ToolTipHelp.img 엔트리 없음".to_string())?;
    let offset = entry.offset.ok_or_else(|| "오프셋 없음".to_string())?;
    let mut node = archive
        .parse_image_at(offset)
        .map_err(|e| format!("parse_image_at: {e}"))?;
    node.name = Arc::from("ToolTipHelp.img");

    let groups = help_groups_from_image(&node);
    let nodes = help_nodes_from_image(&node);
    Ok((groups, nodes))
}

impl HelpTooltipPanelState {
    pub fn load(&mut self, path: PathBuf) {
        match load_help_tooltips(&path) {
            Ok((groups, nodes)) => {
                self.string_wz = Some(path.clone());
                self.groups = groups;
                self.nodes = nodes;
                self.selected = 0;
                self.status = format!(
                    "도움말 로드: {} 그룹 / {} 단일 항목",
                    self.groups.len(),
                    self.nodes.len()
                );
            }
            Err(e) => {
                self.status = format!("도움말 로드 실패: {e}");
            }
        }
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut HelpTooltipPanelState) {
    ui.heading("HelpTooltip (String/ToolTipHelp.img)");

    ui.horizontal(|ui| {
        ui.label("String_000.wz:");
        if let Some(p) = &state.string_wz {
            ui.label(p.display().to_string());
        } else {
            ui.label("(미선택)");
        }
        if ui.button("열기").clicked() {
            if let Some(path) = FileDialog::new()
                .add_filter("WZ files", &["wz"])
                .pick_file()
            {
                state.load(path);
            }
        }
    });
    if !state.status.is_empty() {
        ui.label(&state.status);
    }

    if state.groups.is_empty() && state.nodes.is_empty() {
        ui.label("String_000.wz 를 열어 주세요.");
        return;
    }

    ui.separator();

    // ── 그룹 목록 ──
    if !state.groups.is_empty() {
        ui.label(format!("그룹 ({}):", state.groups.len()));
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .show(ui, |ui| {
                for (i, group) in state.groups.iter().enumerate() {
                    let header = format!("[{}] ({} 항목)", group.path, group.entries.len());
                    let open = state.selected == i;
                    egui::CollapsingHeader::new(header)
                        .default_open(open)
                        .show(ui, |ui| {
                            for entry in &group.entries {
                                ui.label(format!("  {}", entry.key));
                                if let Ok(text) = entry.help.text() {
                                    if let Some(title) = &text.title {
                                        ui.label(format!("    제목: {title}"));
                                    }
                                    if let Some(desc) = &text.desc {
                                        for line in desc.lines() {
                                            ui.label(format!("    {line}"));
                                        }
                                    }
                                }
                            }
                        });
                }
            });
    }

    // ── 단일 항목 목록 ──
    if !state.nodes.is_empty() {
        ui.separator();
        ui.label(format!("단일 항목 ({}):", state.nodes.len()));
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .show(ui, |ui| {
                for (path, help) in &state.nodes {
                    ui.label(format!("  {path}"));
                    if let Ok(text) = help.text() {
                        if let Some(title) = &text.title {
                            ui.label(format!("    제목: {title}"));
                        }
                        if let Some(desc) = &text.desc {
                            for line in desc.lines() {
                                ui.label(format!("    {line}"));
                            }
                        }
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_string_wz_is_an_error() {
        let err = load_help_tooltips(Path::new("does-not-exist.wz"));
        assert!(err.is_err());
    }
}
