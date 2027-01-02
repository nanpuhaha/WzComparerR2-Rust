//! 탭으로 바꿔 보기: 고른 것 하나를 네 화면이 창 전체에서 번갈아 보여 준다.

use super::{book, parts, theme, Desk, Dialogs, Screen, Shell};

const TABS: [Screen; 4] = [Screen::Book, Screen::Stage, Screen::Patch, Screen::Bench];

pub fn show(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, dialogs: &mut Dialogs) {
    let p = theme::palette(ui.ctx());
    shell.stand(false, false);
    parts::top_bar(ui, shell, desk, dialogs);
    parts::program_window(ui.ctx(), shell, desk);
    egui::Panel::top("tabs_top")
        .frame(
            egui::Frame::new()
                .fill(p.page)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                picked(ui, shell);
                ui.separator();
                let count = TABS.len() as f32;
                let gaps = ui.spacing().item_spacing.x * (count - 1.0);
                let width = ((ui.available_width() - gaps) / count).clamp(48.0, 190.0);
                for tab in TABS {
                    if tab_button(ui, shell, tab, width).clicked() {
                        shell.switch(desk, tab);
                    }
                }
            });
        });
    let side = shell.side;
    let margin = if side == Screen::Stage { 0 } else { 10 };
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(p.page)
                .inner_margin(egui::Margin::symmetric(margin, margin / 2)),
        )
        .show(ui, |ui| parts::screen(ui, shell, desk, side));
}

/// 네 화면이 함께 보는 것.
fn picked(ui: &mut egui::Ui, shell: &mut Shell) {
    let size = egui::vec2((ui.available_width() * 0.26).clamp(150.0, 280.0), book::ROW);
    ui.allocate_ui(size, |ui| {
        let Some(subject) = shell.look.subject.clone() else {
            ui.vertical(|ui| {
                ui.strong("고른 것 없음");
                ui.small("위에서 찾거나 목록에서 고르세요");
            });
            return;
        };
        let sub = format!("{} · {}", subject.kind.name, subject.id);
        if book::row_with(ui, &mut shell.library, &subject, &sub).clicked() {
            shell.arrive(Screen::Book);
        }
    });
}

/// 화면 이름과, 그 화면이 답하는 물음(고른 것이 바뀌었으면 바뀐 모양).
fn tab_button(ui: &mut egui::Ui, shell: &Shell, tab: Screen, width: f32) -> egui::Response {
    let p = theme::palette(ui.ctx());
    let mark = shell.look.subject.as_ref().filter(|_| tab == Screen::Patch);
    let mark = mark.and_then(|subject| shell.patch.find(subject.key()));
    let hint = mark.map_or(tab.question(), |row| row.change.mark.name());
    let on = shell.side == tab;
    let format = |size, color| egui::TextFormat::simple(egui::FontId::proportional(size), color);
    let mut text = egui::text::LayoutJob::default();
    text.append(tab.name(), 0.0, format(15.0, p.ink));
    // 좁은 창에서는 이름만 남긴다.
    let wide = width >= 96.0;
    if wide {
        text.append("\n", 0.0, format(12.0, p.ink));
        text.append(hint, 0.0, format(12.0, if on { p.ink } else { p.mute }));
    }
    let button = ui.add_sized(
        egui::vec2(width, book::ROW),
        egui::Button::selectable(on, text),
    );
    if wide {
        button
    } else {
        button.on_hover_text(hint)
    }
}
