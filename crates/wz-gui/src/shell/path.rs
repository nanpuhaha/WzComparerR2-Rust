//! 길로 이어 보기: 여는 것마다 오른쪽에 한 장씩 붙고, 지나온 길이 남는다.
//!
//! 장은 [`Shell::past`] 와 지금 자리다. 지나온 장은 그리는 동안만 지금 자리로 바꿔 놓으므로, 화면
//! 내용은 자기가 몇 번째 장인지 모른다. 맵과 트리는 하나뿐이라 무대와 작업대는 마지막 장만 살아 있다.

use super::{book, parts, theme, Card, Desk, Dialogs, Go, Screen, Shell};

/// 무대가 아닌 장의 너비.
const NARROW: f32 = 410.0;
/// 무대 장의 가장 좁은 너비.
const STAGE: f32 = 560.0;

pub fn show(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, dialogs: &mut Dialogs) {
    shell.stand(false, true);
    parts::top_bar(ui, shell, desk, dialogs);
    parts::program_window(ui.ctx(), shell, desk);
    let p = theme::palette(ui.ctx());
    let mut slide = None;
    egui::Panel::top("path_top")
        .frame(
            egui::Frame::new()
                .fill(p.page)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show(ui, |ui| crumbs(ui, shell, &mut slide));

    let count = shell.past.len() + 1;
    if std::mem::take(&mut shell.grown) {
        slide = Some(count - 1);
    }
    // 위쪽 줄에서 누른 것은 마지막 장에서 이어 간다. 앞 장이 부탁한 것과 섞이지 않게 치워 둔다.
    let above = shell.go.take();
    let mut asked = None;
    let mut folded = None;
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.bar).inner_margin(8))
        .show(ui, |ui| {
            let room = ui.available_width();
            egui::ScrollArea::horizontal()
                .id_salt("path_cards")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for i in 0..count {
                            let here = (i + 1 < count).then(|| swap_in(shell, i));
                            let size =
                                egui::vec2(width(shell.side, room, count), ui.available_height());
                            // 보이지 않는 장은 자리만 둔다. 그리면 그 그림을 계속 들고 있게 된다.
                            let at = ui.available_rect_before_wrap().min;
                            let seen = ui.is_rect_visible(egui::Rect::from_min_size(at, size));
                            let live = live(shell, i, here.as_ref());
                            match shell.side {
                                Screen::Stage | Screen::Bench if !live => shell.look.rested = true,
                                Screen::Stage => shell.sync_stage(desk),
                                Screen::Bench => shell.sync_bench(&desk.state),
                                _ => {}
                            }
                            let response = ui.push_id(("card", i), |ui| {
                                if !seen {
                                    return ui.allocate_exact_size(size, egui::Sense::hover()).1;
                                }
                                let down = egui::Layout::top_down(egui::Align::Min);
                                ui.allocate_ui_with_layout(size, down, |ui| {
                                    ui.set_min_size(size);
                                    if card(ui, shell, desk, i, live) {
                                        folded = Some(i);
                                    }
                                })
                                .response
                            });
                            if slide == Some(i) {
                                ui.scroll_to_rect(response.inner.rect, None);
                            }
                            if let Some(here) = here {
                                if let Some(go) = shell.go.take() {
                                    asked = Some((i, go));
                                }
                                swap_out(shell, i, here);
                            }
                        }
                    });
                });
        });

    // 지나온 장에서 누른 것은 그 장 뒤를 접고 이어 간다.
    if let Some((i, go)) = asked {
        shell.past.truncate(i + 1);
        if let Some(card) = shell.past.pop() {
            shell.lay(card);
        }
        shell.go = Some(go);
    } else if let Some(i) = folded {
        shell.past.truncate(i);
        shell.go = Some(Go::Back);
    } else if above.is_some() {
        shell.go = above;
    }
}

/// 지나온 장 `i` 를 지금 자리에 놓고, 지금 자리를 돌려준다.
fn swap_in(shell: &mut Shell, i: usize) -> Card {
    let here = shell.lift();
    let empty = Card {
        look: super::Look::default(),
        side: Screen::Book,
        tool: None,
    };
    let card = std::mem::replace(&mut shell.past[i], empty);
    shell.lay(card);
    here
}

fn swap_out(shell: &mut Shell, i: usize, here: Card) {
    let save = shell.look.save.take();
    shell.past[i] = shell.lift();
    shell.lay(here);
    if save.is_some() {
        shell.look.save = save;
    }
}

/// 무대와 작업대는 마지막 장만 살아 있다. `here` 는 지금 자리(장 `i` 를 그리느라 떼어 둔 것)다.
fn live(shell: &Shell, i: usize, here: Option<&Card>) -> bool {
    if !matches!(shell.side, Screen::Stage | Screen::Bench) {
        return true;
    }
    let after = shell.past.iter().skip(i + 1).chain(here);
    after.into_iter().all(|card| card.side != shell.side)
}

fn width(side: Screen, room: f32, count: usize) -> f32 {
    match side {
        _ if count == 1 => room,
        Screen::Stage => (room - NARROW - 20.0).max(STAGE).min(room),
        _ => NARROW.min(room),
    }
}

fn title(card_look: &super::Look, side: Screen, i: usize) -> String {
    match &card_look.subject {
        Some(subject) => subject.name.clone(),
        None if i == 0 && side == Screen::Book => "처음".to_owned(),
        None => side.name().to_owned(),
    }
}

/// 장 하나. "이 장부터 접기"를 누르면 참.
fn card(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, i: usize, live: bool) -> bool {
    let p = theme::palette(ui.ctx());
    let mut fold = false;
    egui::Frame::new()
        .fill(p.page)
        .corner_radius(8)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.horizontal(|ui| {
                ui.weak((i + 1).to_string());
                let name = egui::RichText::new(title(&shell.look, shell.side, i)).strong();
                ui.add(egui::Label::new(name).truncate());
                if shell.look.subject.is_some() {
                    ui.weak(shell.side.name());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if i > 0 {
                        fold = ui
                            .button("접기")
                            .on_hover_text("이 장부터 접어요")
                            .clicked();
                    }
                });
            });
            ui.add_space(4.0);
            if live {
                let side = shell.side;
                parts::screen(ui, shell, desk, side);
            } else {
                resting(ui, shell);
            }
        });
    fold
}

/// 뒤에 같은 화면이 있어 쉬는 무대와 작업대.
fn resting(ui: &mut egui::Ui, shell: &mut Shell) {
    let p = theme::palette(ui.ctx());
    if let Some(subject) = shell.look.subject.clone() {
        let size = egui::vec2(ui.available_width(), 180.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.painter().rect_filled(rect, 8.0, p.stage);
        let clip = shell.look.clip.as_deref();
        book::picture_in(ui, &mut shell.library, &subject, clip, rect.shrink(8.0));
    }
    ui.label(match shell.side {
        Screen::Stage => "무대는 하나라서 뒤의 장에서 보여 드려요.",
        _ => "작업대는 하나라서 뒤의 장에서 보여 드려요.",
    });
    if ui.button("여기서 다시 보기").clicked() {
        shell.go = Some(Go::Stay);
    }
}

/// 지나온 길과, 지금 것을 이어서 볼 화면.
fn crumbs(ui: &mut egui::Ui, shell: &mut Shell, slide: &mut Option<usize>) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for screen in [Screen::Bench, Screen::Patch, Screen::Stage, Screen::Book] {
                let button = egui::Button::new(format!("+ {}", screen.name()));
                let other = shell.side != screen;
                if ui
                    .add_enabled(other, button)
                    .on_hover_text(screen.question())
                    .clicked()
                {
                    shell.go = Some(Go::Screen(screen));
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("path_crumbs")
                    .stick_to_right(true)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let past = shell.past.iter().map(|card| (&card.look, card.side));
                            let all = past.chain([(&shell.look, shell.side)]);
                            for (i, (look, side)) in all.enumerate() {
                                if i > 0 {
                                    ui.weak("›");
                                }
                                let name = title(look, side, i);
                                let name = match look.subject {
                                    Some(_) => format!("{name} · {}", side.name()),
                                    None => name,
                                };
                                let on = i == shell.past.len();
                                if ui.add(egui::Button::selectable(on, name)).clicked() {
                                    *slide = Some(i);
                                }
                            }
                        });
                    });
            });
        });
    });
}
