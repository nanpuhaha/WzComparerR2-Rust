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
    // 함께 연 WZ 파일들(원본 트리의 파일 루트). 고르면 그 파일의 트리를 보인다.
    let files = state.open_files();
    if files.len() > 1 {
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            for (path, active) in &files {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let label = ui
                    .add_enabled(!state.loading, egui::Button::selectable(*active, name))
                    .on_hover_text(path.display().to_string());
                if label.clicked() && !active {
                    pick = Some(path.clone());
                }
            }
        });
        if let Some(path) = pick {
            state.activate_path(&path);
        }
    }
    ui.text_edit_singleline(&mut state.search);
    ui.separator();

    if state.tree.is_none() && state.unity_tree.is_none() {
        ui.label("WZ 파일이나 Unity 폴더를 열어 주세요.");
        return;
    }

    let mut rows = Vec::new();
    if let Some(tree) = state.tree.clone() {
        async_io::build_rows(&mut rows, &tree, state, 0, "");
    }
    // 원본 메인 창 "Unity 폴더 열기"처럼 WZ 파일 아래에 Classic World 폴더를 붙인다(#172).
    async_io::build_unity_rows(&mut rows, state);
    if !state.search.is_empty() {
        let q = state.search.to_lowercase();
        // 접힌 Unity 가지 아래 이미지도 찾도록, 맞는 이미지의 부모 줄을 펼친다(자식 목록은
        // 다음 프레임부터 온다).
        async_io::reveal_unity_matches(state, &q);
        let hits: Vec<String> = rows
            .iter()
            .filter(|r| r.name.to_lowercase().contains(&q))
            .map(|r| r.path.clone())
            .collect();
        // 맞는 줄과, 그 줄로 가는 부모 줄을 남긴다.
        rows.retain(|r| {
            hits.iter()
                .any(|h| *h == r.path || h.starts_with(&format!("{}/", r.path)))
        });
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
