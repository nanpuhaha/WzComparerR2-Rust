//! 도감: 이름이나 번호로 찾고, 하나를 골라 읽는다.

use super::{offers, parts, theme, Folder, Go, Look, Shell};
use crate::desk::Desk;
use crate::kinds::KINDS;
use crate::library::{ArtState, Library, Subject};
use crate::patch::Mark;
use crate::tools::Screen;

/// 목록 한 줄의 높이와 그 안 그림의 한 변.
pub const ROW: f32 = 46.0;
const THUMB: f32 = 34.0;
/// 목록 한 칸의 가장 좁은 너비.
const COLUMN: f32 = 300.0;
/// 이보다 넓으면 그림과 글을 나란히 둔다.
const TWO_COLUMNS: f32 = 720.0;
/// 처음 화면에 보일, 방금 본 것의 수.
const RECENT: usize = 6;

/// 마디 이름 가운데 뜻이 정해진 동작. 나머지는 원본 이름 그대로 보인다.
const ACTIONS: &[(&str, &str)] = &[
    ("stand", "서 있기"),
    ("move", "걷기"),
    ("fly", "날기"),
    ("jump", "뛰기"),
    ("regen", "나타나기"),
    ("hit1", "맞을 때"),
    ("die1", "쓰러질 때"),
    ("attack1", "공격 1"),
    ("attack2", "공격 2"),
    ("skill1", "스킬 1"),
    ("skill2", "스킬 2"),
    ("effect", "이펙트"),
    ("hit/0", "맞힐 때"),
    ("ball", "발사체"),
    ("keydown", "누르고 있을 때"),
];

pub fn show(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk) {
    if let Some(tool) = shell.open_in(Screen::Book) {
        parts::tool_page(ui, shell, desk, tool, "도감");
        return;
    }
    if shell.library.root().is_none() {
        no_folder(ui, shell);
        return;
    }
    if let Some(subject) = shell.look.subject.clone() {
        let mark = shell.patch.find(subject.key()).map(|row| row.change.mark);
        // 길로 이어 볼 때는 목록이 앞 장에 그대로 있다.
        if !shell.trail {
            if ui.button("◀ 목록").clicked() {
                shell.go = Some(Go::List);
            }
            ui.add_space(2.0);
        }
        egui::ScrollArea::vertical()
            .id_salt(("entry", subject.key()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                entry(
                    ui,
                    &mut shell.library,
                    &mut shell.look,
                    &mut shell.go,
                    &subject,
                    mark,
                );
            });
        return;
    }
    kind_chips(ui, &mut shell.library);
    if shell.library.wants_hits() {
        hits(ui, &mut shell.library, &mut shell.go);
    } else {
        home(ui, shell);
    }
}

fn no_folder(ui: &mut egui::Ui, shell: &mut Shell) {
    ui.heading(Screen::Book.question());
    ui.label("게임 데이터 폴더를 고르면 몬스터, 맵, 스킬, 장비를 이름으로 찾을 수 있어요.");
    ui.add_space(4.0);
    if parts::primary(ui, "데이터 폴더 고르기").clicked() {
        shell.pick = Some(Folder::Now);
    }
    ui.small(
        "메이플스토리가 설치된 폴더 안의 Data 폴더예요. 데이터 폴더 안의 WZ 파일을 열어도 돼요.",
    );
    ui.add_space(10.0);
    parts::tool_shelf(ui, shell, Screen::Book);
}

/// 찾을 종류 고르기.
fn kind_chips(ui: &mut egui::Ui, library: &mut Library) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let all = egui::Button::selectable(library.kind.is_none(), "모두");
        if ui.add(all).clicked() {
            library.kind = None;
        }
        for kind in KINDS {
            let on = library.kind == Some(kind.id);
            if ui.add(egui::Button::selectable(on, kind.name)).clicked() {
                library.kind = if on { None } else { Some(kind.id) };
            }
        }
    });
    ui.add_space(2.0);
}

/// 찾는 말이 없을 때: 방금 본 것과 도감의 다른 도구.
fn home(ui: &mut egui::Ui, shell: &mut Shell) {
    egui::ScrollArea::vertical()
        .id_salt("book_home")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.heading(Screen::Book.question());
            ui.label("위 칸에 이름이나 번호를 적거나 종류를 골라 보세요.");
            let recent = shell.recent(RECENT);
            if !recent.is_empty() {
                ui.add_space(8.0);
                ui.strong("방금 본 것");
                for subject in &recent {
                    row(ui, &mut shell.library, &mut shell.go, subject);
                }
            }
            ui.add_space(8.0);
            ui.strong("도감의 다른 기능");
            parts::tool_list(ui, shell, Screen::Book);
            ui.add_space(8.0);
            ui.strong("데이터 폴더");
            if let Some(root) = shell.library.root() {
                ui.add(egui::Label::new(root.display().to_string()).wrap());
            }
            if ui.button("다른 폴더 고르기").clicked() {
                shell.pick = Some(Folder::Now);
            }
        });
}

fn hits(ui: &mut egui::Ui, library: &mut Library, go: &mut Option<Go>) {
    if let Some(error) = &library.search_error {
        ui.label(format!("이름표를 읽지 못했어요: {error}"));
        return;
    }
    if library.hits.is_empty() {
        ui.horizontal(|ui| {
            if library.searching() {
                ui.spinner();
                ui.label("찾는 중이에요. 처음 한 번은 이름표를 읽느라 더 걸려요.");
            } else if let Some(kind) = library.kind.and_then(crate::kinds::find) {
                ui.label(format!("{} 가운데에는 맞는 것이 없어요.", kind.name));
                if ui.button("모든 종류에서 찾기").clicked() {
                    library.kind = None;
                }
            } else {
                ui.label("맞는 것이 없어요. 이름의 일부나 번호로 찾아보세요.");
            }
        });
        return;
    }
    let count = library.hits.len();
    ui.weak(if library.truncated {
        format!("{count}개보다 많아요. 이름을 더 적으면 좁혀져요.")
    } else {
        format!("{count}개")
    });
    let kind = library.kind;
    rows(ui, ("hits", kind), count, |ui, i| {
        // 줄을 그리는 동안 그림을 부르느라 `library` 를 고쳐 쓰므로 베껴 둔다.
        let subject = library.hits[i].clone();
        row(ui, library, go, &subject);
    });
}

/// 줄 `count` 개를 스크롤되게 놓는다. 넓으면 여러 칸으로 나누고, 보이는 것만 `show` 로 그린다.
pub fn rows(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    count: usize,
    mut show: impl FnMut(&mut egui::Ui, usize),
) {
    let gap = ui.spacing().item_spacing.x;
    let columns = ((ui.available_width() / COLUMN) as usize).clamp(1, 5);
    let width = (ui.available_width() / columns as f32 - gap).max(THUMB);
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .show_rows(ui, ROW, count.div_ceil(columns), |ui, range| {
            for line in range {
                ui.horizontal(|ui| {
                    for i in (line * columns..count).take(columns) {
                        ui.allocate_ui(egui::vec2(width, ROW), |ui| show(ui, i));
                    }
                });
            }
        });
}

/// 그림, 이름, 종류와 번호가 있는 한 줄. 누르면 그 대상을 연다.
pub fn row(ui: &mut egui::Ui, library: &mut Library, go: &mut Option<Go>, subject: &Subject) {
    let sub = match &subject.street {
        Some(street) => format!("{} · {street}", subject.kind.name),
        None => format!("{} · {}", subject.kind.name, subject.id),
    };
    if row_with(ui, library, subject, &sub).clicked() {
        *go = Some(Go::Subject(subject.clone()));
    }
}

/// 그림과 이름 아래에 `sub` 를 적은 한 줄.
pub fn row_with(
    ui: &mut egui::Ui,
    library: &mut Library,
    subject: &Subject,
    sub: &str,
) -> egui::Response {
    let p = theme::palette(ui.ctx());
    let size = egui::vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, subject.name.as_str()));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    let thumb = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 6.0 + THUMB / 2.0, rect.center().y),
        egui::Vec2::splat(THUMB),
    );
    ui.painter().rect_filled(thumb, 4.0, p.stage);
    if let ArtState::Ready(art) = library.still(subject) {
        if let Some((texture, _)) = art.frame_at(0.0) {
            paint_in(ui, thumb.shrink(2.0), art.size, texture, 1.0);
        }
    }
    let left = thumb.right() + 10.0;
    let width = (rect.right() - left - 6.0).max(10.0);
    let line = |text: &str, size: f32, color| {
        let mut job = egui::text::LayoutJob::simple_singleline(
            text.to_owned(),
            egui::FontId::proportional(size),
            color,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let name = line(&subject.name, 15.0, p.ink);
    let sub = line(sub, 12.0, p.mute);
    let top = rect.center().y - (name.size().y + sub.size().y) / 2.0;
    let under = top + name.size().y;
    ui.painter().galley(egui::pos2(left, top), name, p.ink);
    ui.painter().galley(egui::pos2(left, under), sub, p.mute);
    response
}

/// `area` 가운데에 비율을 지켜 그린다. `max_zoom` 배까지만 키우고, 키울 때는 정수 배로 한다.
pub fn paint_in(
    ui: &egui::Ui,
    area: egui::Rect,
    size: egui::Vec2,
    texture: &egui::TextureHandle,
    max_zoom: f32,
) {
    let fit = (area.width() / size.x).min(area.height() / size.y);
    let zoom = if fit >= 1.0 {
        fit.floor().min(max_zoom)
    } else {
        fit
    };
    let rect = egui::Rect::from_center_size(area.center(), size * zoom);
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter()
        .image(texture.id(), rect, uv, egui::Color32::WHITE);
}

/// 대상 하나의 그림, 값, 이어 갈 일, 이어진 것.
pub fn entry(
    ui: &mut egui::Ui,
    library: &mut Library,
    look: &mut Look,
    go: &mut Option<Go>,
    subject: &Subject,
    mark: Option<Mark>,
) {
    if ui.available_width() > TWO_COLUMNS {
        ui.columns(2, |columns| {
            picture(&mut columns[0], library, look, subject);
            saves(&mut columns[0], library, look, subject);
            text(&mut columns[1], library, go, subject, mark);
        });
    } else {
        picture(ui, library, look, subject);
        text(ui, library, go, subject, mark);
        saves(ui, library, look, subject);
    }
    links(ui, library, go, subject);
    window(ui, library, subject);
}

fn picture(ui: &mut egui::Ui, library: &mut Library, look: &mut Look, subject: &Subject) {
    let p = theme::palette(ui.ctx());
    let clips = library.page(subject).clips.clone();
    if !clips
        .iter()
        .any(|(_, path)| look.clip.as_ref() == Some(path))
    {
        look.clip = clips.first().map(|(_, path)| path.clone());
    }
    let size = egui::vec2(ui.available_width(), 210.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, 8.0, p.stage);
    if picture_in(ui, library, subject, look.clip.as_deref(), rect.shrink(8.0)) {
        ui.small(CUT);
    }
    clip_chips(ui, &clips, &mut look.clip);
}

/// 그림이 너무 커서 앞부분만 풀었을 때의 안내.
pub const CUT: &str = "그림이 아주 커서 앞부분만 보여 드려요. 저장하면 전부 들어가요.";

/// 움직이는 그림 고르기. 하나뿐이면 나오지 않는다.
pub fn clip_chips(ui: &mut egui::Ui, clips: &[(String, String)], picked: &mut Option<String>) {
    if clips.len() < 2 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (name, path) in clips {
            let label = ACTIONS.iter().find(|(id, _)| id == name);
            let label = label.map_or(name.as_str(), |(_, label)| *label);
            let on = picked.as_ref() == Some(path);
            let chip = egui::Button::selectable(on, label);
            if ui.add(chip).on_hover_text(name).clicked() {
                *picked = Some(path.clone());
            }
        }
    });
}

/// 그림을 `area` 가운데에 그린다. 없으면 까닭을 적는다. 너무 커서 앞부분만 풀었으면 참.
pub fn paint_state(ui: &mut egui::Ui, area: egui::Rect, state: &ArtState) -> bool {
    let p = theme::palette(ui.ctx());
    match state {
        ArtState::Loading => {
            let small = egui::Rect::from_center_size(area.center(), egui::Vec2::splat(20.0));
            ui.put(small, egui::Spinner::new());
            false
        }
        ArtState::Missing(why) => {
            let font = egui::FontId::proportional(13.0);
            let center = egui::Align2::CENTER_CENTER;
            ui.painter().text(area.center(), center, why, font, p.mute);
            false
        }
        ArtState::Ready(art) => {
            let time = ui.input(|i| i.time);
            if let Some((texture, next)) = art.frame_at(time) {
                paint_in(ui, area, art.size, texture, 3.0);
                if let Some(next) = next {
                    let wait = std::time::Duration::from_secs_f64(next);
                    ui.ctx().request_repaint_after(wait);
                }
            }
            art.cut
        }
    }
}

/// 대상의 그림을 `area` 가운데에 그린다. 움직이는 그림(`clip`)이 준비될 때까지는 한 장짜리를
/// 보여 준다. 너무 커서 앞부분만 풀었으면 참.
pub fn picture_in(
    ui: &mut egui::Ui,
    library: &mut Library,
    subject: &Subject,
    clip: Option<&str>,
    area: egui::Rect,
) -> bool {
    let clip = clip.filter(|clip| !matches!(library.clip(clip), ArtState::Loading));
    let state = match clip {
        Some(clip) => library.clip(clip),
        None => library.still(subject),
    };
    paint_state(ui, area, state)
}

fn text(
    ui: &mut egui::Ui,
    library: &mut Library,
    go: &mut Option<Go>,
    subject: &Subject,
    mark: Option<Mark>,
) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.weak(subject.kind.name);
        ui.weak(subject.id.to_string());
    });
    ui.add(egui::Label::new(egui::RichText::new(&subject.name).heading()).wrap());
    if let Some(street) = &subject.street {
        ui.weak(street);
    }
    if let Some(desc) = &subject.desc {
        ui.add(egui::Label::new(desc).wrap());
    }
    let page = library.page(subject);
    if page.loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak("읽는 중이에요.");
        });
    }
    if let Some(error) = &page.error {
        ui.label(error);
    }
    let asking = offers::Asking {
        subject,
        page,
        mark,
    };
    nexts(ui, &asking, go, Screen::Book);
    if !page.detail.facts.is_empty() {
        ui.add_space(8.0);
        egui::Grid::new(("facts", subject.key()))
            .num_columns(2)
            .spacing([18.0, 4.0])
            .striped(true)
            .min_row_height(22.0)
            .show(ui, |ui| {
                for (name, value) in &page.detail.facts {
                    ui.weak(name);
                    ui.add(egui::Label::new(value).wrap());
                    ui.end_row();
                }
            });
    }
    for note in &page.detail.notes {
        ui.add(egui::Label::new(note).wrap());
    }
}

/// 이어 갈 일. 지금 보는 화면(`here`)으로 가는 것은 뺀다.
pub fn nexts(ui: &mut egui::Ui, asking: &offers::Asking<'_>, go: &mut Option<Go>, here: Screen) {
    let offers: Vec<(&offers::Next, String)> = offers::NEXTS
        .iter()
        .filter(|next| next.to != here)
        .filter_map(|next| Some((next, (next.answer)(asking)?)))
        .collect();
    if offers.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.strong("이어서");
    for (next, answer) in offers {
        if parts::two_line(ui, next.ask, &answer).clicked() {
            *go = Some(Go::Screen(next.to));
        }
    }
}

fn saves(ui: &mut egui::Ui, library: &mut Library, look: &mut Look, subject: &Subject) {
    let Some(path) = library.page(subject).path.clone() else {
        return;
    };
    let source = offers::Source {
        name: subject.name.clone(),
        subject: Some(subject.clone()),
        file: None,
        path,
        clip: look.clip.clone(),
        still: None,
    };
    save_row(ui, look, source);
}

/// 할 수 있는 저장을 단추로 늘어놓는다.
pub fn save_row(ui: &mut egui::Ui, look: &mut Look, source: offers::Source) {
    ui.add_space(6.0);
    ui.strong("저장");
    ui.horizontal_wrapped(|ui| {
        for save in offers::SAVES.iter().filter(|s| (s.when)(&source)) {
            if ui.button(save.name).clicked() {
                look.save = Some((save, source.clone()));
            }
        }
    });
}

fn links(ui: &mut egui::Ui, library: &mut Library, go: &mut Option<Go>, subject: &Subject) {
    for group in library.page(subject).links.clone() {
        ui.add_space(8.0);
        ui.strong(group.title);
        for linked in &group.subjects {
            row(ui, library, go, linked);
        }
        if group.more > 0 {
            ui.weak(format!("이 밖에 {}곳이 더 있어요.", group.more));
        }
    }
}

/// 게임 안 설명창. 펼칠 때 그린다.
fn window(ui: &mut egui::Ui, library: &mut Library, subject: &Subject) {
    if subject.kind.window.is_none() || library.page(subject).path.is_none() {
        return;
    }
    ui.add_space(8.0);
    egui::CollapsingHeader::new("게임 안 설명창")
        .id_salt(("window", subject.kind.id))
        .show(ui, |ui| match library.window(subject) {
            ArtState::Loading => {
                ui.spinner();
            }
            ArtState::Missing(why) => {
                ui.add(egui::Label::new(format!("설명창을 그리지 못했어요: {why}")).wrap());
            }
            ArtState::Ready(art) => {
                if let Some((texture, _)) = art.frame_at(0.0) {
                    let zoom = (ui.available_width() / art.size.x).min(1.0);
                    ui.image((texture.id(), art.size * zoom));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    /// 여러 칸이면 줄마다 차례로 놓고, 마지막 줄이 다 차지 않아도 모두 한 번씩 나온다.
    #[test]
    fn rows_in_columns_come_once_each() {
        for (width, columns) in [(280.0, 1), (1000.0, 3)] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 800.0),
                )),
                ..egui::RawInput::default()
            };
            let mut drawn = Vec::new();
            for _ in 0..2 {
                drawn.clear();
                let mut full = ctx.run_ui(input.clone(), |ui| {
                    super::rows(ui, "rows", 7, |ui, i| {
                        drawn.push((i, ui.max_rect().min));
                    });
                });
                full.textures_delta.clear();
            }
            let order: Vec<usize> = drawn.iter().map(|(i, _)| *i).collect();
            assert_eq!(order, [0, 1, 2, 3, 4, 5, 6]);
            let top = drawn.iter().filter(|(_, at)| at.y == drawn[0].1.y);
            assert_eq!(top.count(), columns, "{drawn:?}");
        }
    }
}
