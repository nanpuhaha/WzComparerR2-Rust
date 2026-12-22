use crate::async_io;
use crate::state::AppState;

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    ui.horizontal(|ui| {
        ui.label("WZ 트리");
        // 이동 취소·다시 이동(`tsmi2Prev`·`tsmi2Next`, Alt+←/→).
        let back = ui
            .add_enabled(state.history.prev_count() > 0, egui::Button::new("◀"))
            .on_hover_text("이동 취소 (Alt+←)")
            .clicked();
        let forward = ui
            .add_enabled(state.history.next_count() > 0, egui::Button::new("▶"))
            .on_hover_text("다시 이동 (Alt+→)")
            .clicked();
        let (alt_back, alt_forward) = ui.ctx().input(|i| {
            (
                i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft),
                i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight),
            )
        });
        if back || alt_back {
            async_io::navigate_history(state, true);
        } else if forward || alt_forward {
            async_io::navigate_history(state, false);
        }
    });
    ui.text_edit_singleline(&mut state.search);
    ui.separator();

    if state.tree.is_none() {
        ui.label("WZ 파일을 열어 주세요.");
        return;
    }
    let tree = state.tree.clone().unwrap();

    let mut rows = Vec::new();
    async_io::build_rows(&mut rows, &tree, state, 0, "");
    if !state.search.is_empty() {
        let q = state.search.to_lowercase();
        rows.retain(|r| r.name.to_lowercase().contains(&q));
    }

    let row_height = 18.0;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, row_height, rows.len(), |ui, range| {
            for row in &rows[range] {
                async_io::render_row(ui, state, row);
            }
        });
}
