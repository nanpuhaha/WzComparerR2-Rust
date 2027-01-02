//! 새 화면들이 함께 쓰는 조각. 배치 모듈은 이것을 놓을 자리만 정한다.

use super::{bench, book, changes, menu, stage, theme, Desk, Dialogs, Go, Screen, Shell};
use crate::tools::{self, Tool};

/// 위쪽 줄: 메뉴, 지금 하는 일, 설정과 데몬.
pub fn top_bar(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, dialogs: &mut Dialogs) {
    let p = theme::palette(ui.ctx());
    egui::Panel::top("new_top")
        .frame(
            egui::Frame::new()
                .fill(p.bar)
                .inner_margin(egui::Margin::symmetric(10, 7)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button("☰ 메뉴", |ui| {
                    menu::file(ui, desk);
                    ui.separator();
                    menu::jobs(ui, desk, dialogs);
                    ui.separator();
                    for tool in tools::listed(Screen::Program) {
                        if ui.button(tool.name).on_hover_text(tool.about).clicked() {
                            shell.go = Some(Go::Tool(tool.id));
                            ui.close();
                        }
                    }
                    ui.separator();
                    menu::help(ui, dialogs);
                });
                if ui
                    .add_enabled(shell.can_go_back(), egui::Button::new("◀"))
                    .on_hover_text("이전에 보던 것")
                    .clicked()
                {
                    shell.go = Some(Go::Back);
                }
                find_box(ui, shell);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("설정").clicked() {
                        menu::open_options(dialogs);
                    }
                    menu::daemon(ui, desk, dialogs);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if desk.state.loading {
                            ui.spinner();
                        }
                        // 새 화면은 데이터 폴더에서 시작한다. 파일을 열라는 말은 예전 화면의 것이다.
                        if desk.state.status != crate::state::OPEN_A_FILE {
                            ui.add(egui::Label::new(&desk.state.status).truncate());
                        }
                    });
                });
            });
        });
}

/// 모든 화면이 함께 쓰는 찾는 칸. 적으면 도감의 목록이 나오고, Enter 로 맨 위 것을 연다.
fn find_box(ui: &mut egui::Ui, shell: &mut Shell) {
    let width = (ui.available_width() * 0.42).clamp(160.0, 340.0);
    let response = ui.add(
        egui::TextEdit::singleline(&mut shell.library.query)
            .hint_text("이름이나 번호로 찾기")
            .align(egui::Align2::LEFT_CENTER)
            .desired_width(width),
    );
    let find = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::F);
    if ui.input_mut(|i| i.consume_shortcut(&find)) {
        response.request_focus();
    }
    if response.changed() {
        shell.go = Some(Go::List);
        shell.enter = false;
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        if shell.side == Screen::Patch {
            let first = changes::shown(shell)
                .first()
                .map(|i| shell.patch.rows[*i].subject.clone());
            shell.go = first.map(Go::Change);
        } else {
            shell.enter = shell.library.wants_hits();
        }
    }
    // 아직 찾는 중이면 앞서 찾은 것을 열지 않고 결과를 기다린다.
    if shell.enter && shell.library.is_answered() {
        shell.enter = false;
        if let Some(first) = shell.library.hits.first() {
            shell.go = Some(Go::Subject(first.clone()));
        }
    }
}

/// 프로그램 도구는 데이터를 보는 자리를 차지하지 않게 창으로 연다.
pub fn program_window(ctx: &egui::Context, shell: &mut Shell, desk: &mut Desk) {
    let Some(tool) = shell.open_in(Screen::Program) else {
        return;
    };
    let mut open = true;
    egui::Window::new(tool.name)
        .id(egui::Id::unique(("program_tool", tool.id)))
        .open(&mut open)
        .default_size([520.0, 420.0])
        .vscroll(true)
        .show(ctx, |ui| (tool.show)(ui, desk));
    if !open {
        shell.open.remove(&Screen::Program);
    }
}

/// 화면의 도구 목록. 누른 도구를 연다.
pub fn tool_list(ui: &mut egui::Ui, shell: &mut Shell, screen: Screen) {
    for tool in tools::listed(screen) {
        if two_line(ui, tool.name, tool.about).clicked() {
            shell.go = Some(Go::Tool(tool.id));
        }
    }
}

/// 무엇인지와 누르면 어떻게 되는지를 두 줄로 적은 단추.
pub fn two_line(ui: &mut egui::Ui, name: &str, about: &str) -> egui::Response {
    let p = theme::palette(ui.ctx());
    let format = |size, color| egui::TextFormat::simple(egui::FontId::proportional(size), color);
    let mut text = egui::text::LayoutJob::default();
    text.append(name, 0.0, format(15.0, p.ink));
    text.append("\n", 0.0, format(13.0, p.mute));
    text.append(about, 0.0, format(13.0, p.mute));
    ui.add(
        egui::Button::new(text)
            .wrap()
            .min_size(egui::vec2(ui.available_width(), 48.0)),
    )
}

/// 연 도구의 이름과, 목록으로 돌아가는 단추.
pub fn page_top(ui: &mut egui::Ui, shell: &mut Shell, tool: &Tool, back: &str) {
    ui.horizontal(|ui| {
        if ui.button(format!("◀ {back}")).clicked() {
            shell.open.remove(&tool.screen);
        }
        ui.strong(tool.name);
    });
    ui.add_space(4.0);
}

/// 연 도구 하나. 위의 단추로 목록에 돌아간다.
pub fn tool_page(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, tool: &Tool, back: &str) {
    page_top(ui, shell, tool, back);
    egui::ScrollArea::both()
        .id_salt(("tool", tool.id))
        .auto_shrink([false, false])
        .show(ui, |ui| (tool.show)(ui, desk));
}

/// 도구 목록이나 연 도구 하나.
pub fn shelf(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, screen: Screen) {
    if let Some(tool) = shell.open_in(screen) {
        tool_page(ui, shell, desk, tool, "목록");
        return;
    }
    ui.heading(screen.question());
    ui.add_space(4.0);
    tool_shelf(ui, shell, screen);
}

pub fn tool_shelf(ui: &mut egui::Ui, shell: &mut Shell, screen: Screen) {
    egui::ScrollArea::vertical()
        .id_salt(("shelf", screen))
        .auto_shrink([false, false])
        .show(ui, |ui| tool_list(ui, shell, screen));
}

/// 화면 하나의 내용.
pub fn screen(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, screen: Screen) {
    match screen {
        Screen::Bench => bench::show(ui, shell, desk),
        Screen::Stage => stage::show(ui, shell, desk),
        Screen::Book => book::show(ui, shell, desk),
        Screen::Patch => changes::show(ui, shell, desk),
        Screen::Program => shelf(ui, shell, desk, screen),
    }
}

/// 지금 할 일 하나를 나타내는 단추.
pub fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = theme::palette(ui.ctx());
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(p.on_accent))
            .fill(p.accent)
            .min_size(egui::vec2(0.0, 36.0)),
    )
}
