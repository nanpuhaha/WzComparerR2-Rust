//! 새 화면들이 함께 쓰는 조각. 배치 모듈은 이것을 놓을 자리만 정한다.

use super::{book, menu, theme, Desk, Dialogs, Go, Screen, Shell};
use crate::async_io;
use crate::panels::tree_panel;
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
                            shell.open_tool(tool.id);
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
                        ui.add(egui::Label::new(&desk.state.status).truncate());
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
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
            shell.open_tool(tool.id);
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

/// 연 도구 하나. 위의 단추로 목록에 돌아간다.
pub fn tool_page(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, tool: &Tool, back: &str) {
    ui.horizontal(|ui| {
        if ui.button(format!("◀ {back}")).clicked() {
            shell.open.remove(&tool.screen);
        }
        ui.strong(tool.name);
    });
    ui.add_space(4.0);
    egui::ScrollArea::both()
        .id_salt(("tool", tool.id))
        .auto_shrink([false, false])
        .show(ui, |ui| (tool.show)(ui, desk));
}

/// 도구 목록이나 연 도구 하나.
fn shelf(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, screen: Screen) {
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

/// 작업대: 위에 트리, 아래에 고른 마디나 연 도구. 도구는 대개 트리에서 고른 것을 쓰므로 둘을 함께 둔다.
fn bench(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk) {
    if desk.state.tree.is_none() && desk.state.unity_tree.is_none() && !desk.state.loading {
        ui.heading(Screen::Bench.question());
        ui.label("WZ 파일을 열면 안에 든 것이 그대로 나와요.");
        ui.add_space(4.0);
        if primary(ui, "WZ 파일 열기").clicked() {
            async_io::open_file_dialog(&mut desk.state);
        }
        ui.add_space(10.0);
        if shell.open_in(Screen::Bench).is_none() {
            tool_shelf(ui, shell, Screen::Bench);
            return;
        }
    }
    let height = ui.available_height();
    egui::Panel::bottom("bench_lower")
        .resizable(true)
        .default_size(height * 0.45)
        .size_range(120.0..=(height - 140.0).max(160.0))
        .frame(egui::Frame::new().inner_margin(egui::Margin {
            top: 8,
            ..egui::Margin::ZERO
        }))
        .show(ui, |ui| {
            if let Some(tool) = shell.open_in(Screen::Bench) {
                tool_page(ui, shell, desk, tool, "고른 마디");
                return;
            }
            let node = tools::find(tools::NODE);
            ui.horizontal(|ui| {
                ui.strong(node.map_or("", |t| t.name));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.menu_button("이것으로 할 일", |ui| {
                        ui.set_min_width(300.0);
                        tool_list(ui, shell, Screen::Bench);
                    });
                });
            });
            egui::ScrollArea::both()
                .id_salt("bench_node")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Some(tool) = node {
                        (tool.show)(ui, desk);
                    }
                });
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::new())
        .show(ui, |ui| tree_panel::show(ui, &mut desk.state));
}

/// 화면 하나의 내용. 무대는 [`stage`] 가 따로 그린다.
pub fn screen(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, screen: Screen) {
    match screen {
        Screen::Bench => bench(ui, shell, desk),
        Screen::Stage => stage(ui, shell, desk),
        Screen::Book => book::show(ui, shell, desk),
        Screen::Patch | Screen::Program => shelf(ui, shell, desk, screen),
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

/// 맵 아래 두 줄 글(개수·카메라)이 차지하는 높이.
const MAP_NOTES: f32 = 46.0;
/// 무대 맵의 가장 작은·큰 한 변. 창이 아주 커도 그릴 픽셀이 끝없이 늘지 않게 한다.
const MAP_MIN: f32 = 64.0;
const MAP_MAX: f32 = 2048.0;

/// 무대: 맵을 칸에 꽉 채워 그린다. 무대의 도구는 오른쪽 "올린 것" 칸에서 연다.
pub fn stage(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk) {
    let p = theme::palette(ui.ctx());
    egui::Panel::top("stage_top")
        .frame(
            egui::Frame::new()
                .fill(p.stage)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (street, name) = crate::panels::minimap_panel::map_names(&desk.state);
                let id = desk
                    .state
                    .current_map
                    .as_ref()
                    .and_then(|m| m.info.map_id)
                    .map(|id| format!("맵 {id}"));
                if let Some(title) = name.or(id) {
                    ui.strong(title);
                }
                if let Some(street) = street {
                    ui.weak(street);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::selectable(shell.drawer, "올린 것"))
                        .on_hover_text("맵, 미니맵, 스킬, 캐릭터와 음악")
                        .clicked()
                    {
                        shell.drawer = !shell.drawer;
                    }
                });
            });
        });
    if shell.drawer {
        egui::Panel::right("stage_drawer")
            .resizable(true)
            .default_size(340.0)
            .size_range(220.0..=(ui.available_width() * 0.7).max(240.0))
            .show(ui, |ui| shelf_or_tool(ui, shell, desk));
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.stage))
        .show(ui, |ui| {
            if desk.state.current_map.is_none() {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.38).max(20.0));
                    ui.heading("아직 올린 맵이 없어요");
                    ui.label("맵이 든 WZ 파일을 연 뒤 맵을 골라 주세요.");
                    ui.add_space(6.0);
                    if primary(ui, "맵 열기").clicked() {
                        shell.open_tool(tools::MAP);
                    }
                });
                return;
            }
            let room = ui.available_size();
            let side = |v: f32| v.clamp(MAP_MIN, MAP_MAX) as u32;
            desk.state
                .set_viewport_size((side(room.x), side(room.y - MAP_NOTES)));
            if let Some(tool) = tools::find(tools::VIEWPORT) {
                (tool.show)(ui, desk);
            }
        });
}

fn shelf_or_tool(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk) {
    shelf(ui, shell, desk, Screen::Stage);
}
