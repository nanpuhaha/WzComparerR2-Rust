//! 작업대: 위에 트리, 아래에 고른 마디나 연 도구. 도구는 대개 트리에서 고른 것을 쓰므로 둘을 함께 둔다.

use super::{book, offers, parts, theme, Shell};
use crate::async_io;
use crate::desk::Desk;
use crate::library::Spot;
use crate::panels::tree_panel;
use crate::tools::{self, Screen};

/// 이보다 넓으면 트리와 고른 마디를 나란히 둔다.
const WIDE: f32 = 760.0;

pub fn show(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk) {
    if desk.state.tree.is_none() && desk.state.unity_tree.is_none() && !desk.state.loading {
        ui.heading(Screen::Bench.question());
        ui.label("WZ 파일을 열면 안에 든 것이 그대로 나와요.");
        ui.add_space(4.0);
        if parts::primary(ui, "WZ 파일 열기").clicked() {
            async_io::open_file_dialog(&mut desk.state);
        }
        ui.add_space(10.0);
        if shell.open_in(Screen::Bench).is_none() {
            parts::tool_shelf(ui, shell, Screen::Bench);
            return;
        }
    }
    // 넓으면 트리 옆에, 좁으면 트리 아래에 둔다.
    let (width, height) = (ui.available_width(), ui.available_height());
    let panel = if width > WIDE {
        egui::Panel::right("bench_right")
            .default_size(width * 0.6)
            .size_range(300.0..=width - 260.0)
    } else {
        egui::Panel::bottom("bench_lower")
            .default_size(height * 0.55)
            .size_range(120.0..=(height - 140.0).max(160.0))
    };
    let side = |on| if on { 8 } else { 0 };
    panel
        .resizable(true)
        .frame(egui::Frame::new().inner_margin(egui::Margin {
            top: side(width <= WIDE),
            left: side(width > WIDE),
            ..egui::Margin::ZERO
        }))
        .show(ui, |ui| {
            if let Some(tool) = shell.open_in(Screen::Bench) {
                parts::tool_page(ui, shell, desk, tool, "고른 마디");
                return;
            }
            let picked = picked(desk);
            ui.horizontal(|ui| {
                let name = picked.as_ref().map_or("", |(_, path)| last(path));
                ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.menu_button("이것으로 할 일", |ui| {
                        ui.set_min_width(300.0);
                        parts::tool_list(ui, shell, Screen::Bench);
                    });
                });
            });
            egui::ScrollArea::vertical()
                .id_salt(("bench_node", &picked))
                .auto_shrink([false, false])
                .show(ui, |ui| match &picked {
                    Some(spot) => node(ui, shell, desk, spot),
                    None => {
                        ui.label("위에서 하나를 고르면 그림과 값이 나와요.");
                    }
                });
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::new())
        .show(ui, |ui| tree_panel::show(ui, &mut desk.state));
}

/// 트리에서 고른 마디.
fn picked(desk: &Desk) -> Option<Spot> {
    let state = &desk.state;
    state.tree.as_ref()?;
    Some((state.archive_path.clone()?, state.selected.clone()?))
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// 트리에서 고른 것과 경로로 읽는 것이 같은지. 이름이 같은 이미지가 여럿이면 트리는 앞의 것을, 경로로
/// 읽는 연산은 뒤의 것을 고른다.
fn certain(desk: &Desk, path: &str) -> bool {
    let image = path.find(".img").map(|end| &path[..end + 4]);
    let tree = desk.state.tree.as_ref();
    image.is_none_or(|image| tree.is_some_and(|tree| tree.path_is_unambiguous(image)))
}

fn detail(ui: &mut egui::Ui, desk: &mut Desk, open: bool) {
    if let Some(tool) = tools::find(tools::NODE) {
        egui::CollapsingHeader::new("자세한 값")
            .id_salt(("bench_detail", open))
            .default_open(open)
            .show(ui, |ui| (tool.show)(ui, desk));
    }
}

/// 고른 마디의 그림, 저장, 값. 파일 안 자리 같은 것은 "자세한 값"에 둔다.
fn node(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, spot: &Spot) {
    let (file, path) = spot;
    if !certain(desk, path) {
        ui.label(
            "이 파일에는 이름이 같은 이미지가 둘 이상 있어요. 트리에서 고른 것의 값만 보여 드려요.",
        );
        detail(ui, desk, true);
        return;
    }
    let raw = shell.library.raw(spot);
    if raw.loading {
        ui.spinner();
        return;
    }
    if let Some(error) = &raw.error {
        ui.label(format!("이 마디를 읽지 못했어요: {error}"));
    }
    let (clips, still) = (raw.clips.clone(), raw.still.clone());
    if !clips
        .iter()
        .any(|(_, at)| shell.raw_clip.as_ref() == Some(at))
    {
        shell.raw_clip = clips.first().map(|(_, at)| at.clone());
    }
    let clip = shell.raw_clip.clone();
    if clip.is_some() || still.is_some() {
        let size = egui::vec2(ui.available_width(), 150.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = theme::palette(ui.ctx());
        ui.painter().rect_filled(rect, 8.0, p.stage);
        let state = match (&clip, &still) {
            (Some(at), _) => shell.library.raw_clip(&(file.clone(), at.clone())),
            (None, Some(at)) => shell.library.raw_still(&(file.clone(), at.clone())),
            (None, None) => return,
        };
        if book::paint_state(ui, rect.shrink(8.0), state) {
            ui.small(book::CUT);
        }
        book::clip_chips(ui, &clips, &mut shell.raw_clip);
    }

    let source = offers::Source {
        name: last(path).trim_end_matches(".img").to_owned(),
        subject: None,
        file: Some(file.clone()),
        path: path.trim_start_matches('/').to_owned(),
        clip,
        still,
    };
    if path.contains(".img") {
        book::save_row(ui, &mut shell.look, source);
    }
    ui.add_space(6.0);

    let raw = shell.library.raw(spot);
    if let Some(value) = raw.value.as_ref().filter(|v| !v.is_empty()) {
        ui.add(egui::Label::new(egui::RichText::new(value).size(16.0)).wrap());
    }
    let mut next = None;
    if !raw.rows.is_empty() {
        ui.add_space(4.0);
        egui::Grid::new("bench_rows")
            .num_columns(2)
            .spacing([18.0, 2.0])
            .striped(true)
            .show(ui, |ui| {
                for (name, value) in &raw.rows {
                    if ui.link(name).clicked() {
                        next = Some(format!("{path}/{name}"));
                    }
                    ui.add(egui::Label::new(value).wrap());
                    ui.end_row();
                }
            });
        if raw.more > 0 {
            ui.weak(format!("이 밖에 {}개가 더 있어요.", raw.more));
        }
    }

    ui.add_space(8.0);
    detail(ui, desk, false);
    if let Some(next) = next {
        async_io::reveal_in_file(&mut desk.state, file, &next);
    }
}
