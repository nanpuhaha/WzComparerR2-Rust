//! 예전 화면: 왼쪽에 트리, 가운데에 도구 전부를 [`TOOLS`] 순서로.

use super::{menu, Classic, Desk, Dialogs, TOOLS};
use crate::async_io;
use crate::panels::tree_panel;
use crate::tools;

/// 예전 화면의 맵 크기.
const MAP_SIZE: (u32, u32) = (512, 512);

pub fn show(ui: &mut egui::Ui, desk: &mut Desk, dialogs: &mut Dialogs) {
    egui::Panel::top("menubar").show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("파일 (File)", |ui| menu::file(ui, desk));
            ui.menu_button("도구 (Tools)", |ui| menu::jobs(ui, desk, dialogs));
            ui.menu_button("도움말 (Help)", |ui| menu::help(ui, dialogs));
            ui.separator();
            let keys = ui.ctx().format_shortcut(&menu::OPEN);
            if ui.button(format!("열기 ({keys})")).clicked() {
                async_io::open_file_dialog(&mut desk.state);
            }
            if desk.state.loading {
                ui.spinner();
            }
            // 이 화면은 파일을 여는 것부터 시작한다.
            let state = &desk.state;
            if state.status.is_empty() && state.tree.is_none() && !state.loading {
                ui.label("WZ 파일을 열어 주세요");
            } else {
                ui.label(&state.status);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label("WzComparerR2-Rust");
                ui.separator();
                menu::daemon(ui, desk, dialogs);
            });
        });
    });

    egui::Panel::left("tree_panel")
        .default_size(320.0)
        .show(ui, |ui| {
            tree_panel::show(ui, &mut desk.state);
        });

    desk.state.set_viewport_size(MAP_SIZE);
    desk.state.map_lines = true;
    egui::CentralPanel::default().show(ui, |ui| {
        // 펼친 패널이 창보다 길면 아래(저장 버튼 등)가 화면 밖에 남으므로 세로로 스크롤한다(#195).
        // 끌어서 스크롤하기는 egui 기본값대로 터치 화면에서만 켜져 마우스 끌기와 겹치지 않는다.
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, tool) in TOOLS.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    match tool.classic {
                        Classic::Open(title) => {
                            ui.heading(title);
                            (tool.show)(ui, desk);
                        }
                        Classic::Folded(title) => {
                            let reveal =
                                tool.id == tools::UNITY && std::mem::take(&mut desk.unity_show);
                            egui::CollapsingHeader::new(title)
                                .default_open(false)
                                .open(reveal.then_some(true))
                                .show(ui, |ui| (tool.show)(ui, desk));
                        }
                    }
                }
            });
    });
}
