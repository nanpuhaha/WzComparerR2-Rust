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
        let shortcut = history_shortcut(ui.ctx());
        if back || shortcut == Some(true) {
            async_io::navigate_history(state, true);
        } else if forward || shortcut == Some(false) {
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
    ui.add(egui::TextEdit::singleline(&mut state.search).hint_text("이 트리에서 이름으로 거르기"));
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

/// 이번 프레임의 Alt+←(`Some(true)`, 이동 취소)·Alt+→(`Some(false)`, 다시 이동).
///
/// 포커스된 위젯이 있으면 방향키는 그 위젯 몫이라 기록을 옮기지 않는다. 입력칸은 Alt+←/→ 를 단어
/// 단위 커서 이동에, Tab 으로 고른 슬라이더·DragValue 는 값 바꾸기에 쓴다. 맵 키보드 이동도 같은
/// 규칙으로 방향키를 양보한다(`render_bridge`).
fn history_shortcut(ctx: &egui::Context) -> Option<bool> {
    if ctx.egui_wants_keyboard_input() {
        return None;
    }
    ctx.input(|i| {
        if !i.modifiers.alt {
            None
        } else if i.key_pressed(egui::Key::ArrowLeft) {
            Some(true)
        } else if i.key_pressed(egui::Key::ArrowRight) {
            Some(false)
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::history_shortcut;

    /// 입력칸에 `focus_text` 대로 포커스를 주고 Alt 와 `key` 를 눌렀을 때의 기록 이동.
    fn alt_press(focus_text: bool, key: egui::Key) -> Option<bool> {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let mut seen = None;
        for frame in 0..4 {
            let events = if frame == 2 {
                vec![
                    egui::Event::ModifiersChanged(egui::Modifiers::ALT),
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::ALT,
                    },
                ]
            } else {
                Vec::new()
            };
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut text));
                if focus_text && frame == 0 {
                    edit.request_focus();
                }
                if frame == 2 {
                    seen = history_shortcut(ui.ctx());
                }
            });
            out.drop_without_applying_deltas();
        }
        seen
    }

    #[test]
    fn alt_arrows_move_history_without_a_focused_widget() {
        assert_eq!(alt_press(false, egui::Key::ArrowLeft), Some(true));
        assert_eq!(alt_press(false, egui::Key::ArrowRight), Some(false));
    }

    /// 입력칸에 포커스가 있으면 Alt+←/→ 는 입력칸의 단어 이동이라 기록을 옮기지 않는다.
    #[test]
    fn alt_arrows_stay_with_a_focused_text_field() {
        assert_eq!(alt_press(true, egui::Key::ArrowLeft), None);
        assert_eq!(alt_press(true, egui::Key::ArrowRight), None);
    }
}
