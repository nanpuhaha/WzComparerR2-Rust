//! 무대 곁에 두기: 왼쪽에서 찾고 고르면 오른쪽 무대에 나온다. 무대는 늘 떠 있다.

use super::{parts, stage, Desk, Dialogs, Screen, Shell};

/// 찾는 칸에 들어가는 화면.
const SIDES: [Screen; 3] = [Screen::Book, Screen::Patch, Screen::Bench];

pub fn show(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, dialogs: &mut Dialogs) {
    shell.stand(true, false);
    parts::top_bar(ui, shell, desk, dialogs);
    parts::program_window(ui.ctx(), shell, desk);
    let width = ui.available_width();
    egui::Panel::left("find_side")
        .resizable(true)
        .default_size(400.0_f32.min(width * 0.45))
        .size_range(280.0..=(width * 0.68).max(300.0))
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.columns(SIDES.len(), |columns| {
                for (ui, side) in columns.iter_mut().zip(SIDES) {
                    let tab = egui::Button::selectable(shell.side == side, side.name());
                    let size = egui::vec2(ui.available_width(), 36.0);
                    if ui
                        .add_sized(size, tab)
                        .on_hover_text(side.question())
                        .clicked()
                    {
                        shell.switch(desk, side);
                    }
                }
            });
            ui.add_space(4.0);
            let side = shell.side;
            parts::screen(ui, shell, desk, side);
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::new())
        .show(ui, |ui| stage::show(ui, shell, desk));
}
