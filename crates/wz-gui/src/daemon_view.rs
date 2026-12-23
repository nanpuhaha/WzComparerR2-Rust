//! 상태 표시줄의 데몬 상태 단추와 상세 창(#186).
//!
//! 단추는 키보드(Tab → Enter/Space)로도 누를 수 있고, 창의 글은 고르고 복사할 수 있다. MCP HTTP 가
//! 켜져 있으면 주소와 `tailscale serve` 명령을 단추 하나로 복사한다.

use crate::app_ops::DaemonStatus;

/// 상태 표시줄 단추. 누르면 `true`.
pub fn status_button(ui: &mut egui::Ui, status: &DaemonStatus) -> bool {
    let mut response = ui.button(status.label());
    if let Some(detail) = status.detail() {
        response = response.on_hover_text(format!("{detail}\n\n눌러서 자세히 보기·복사"));
    }
    response.clicked()
}

/// 상세 창이 그린 것(시험용).
#[derive(Debug, Default)]
pub struct WindowOutput {
    /// "주소 복사" 단추 자리.
    pub copy_url: Option<egui::Rect>,
    /// "명령 복사" 단추 자리.
    pub copy_command: Option<egui::Rect>,
}

/// 상세 창. `open` 이 거짓이면 그리지 않는다.
pub fn window(ctx: &egui::Context, status: &DaemonStatus, open: &mut bool) -> WindowOutput {
    let mut output = WindowOutput::default();
    if !*open {
        return output;
    }
    egui::Window::new("데몬 상태")
        .open(open)
        .resizable(true)
        .default_width(460.0)
        .show(ctx, |ui| {
            ui.strong(status.label());
            let mut text = status
                .detail()
                .unwrap_or_else(|| "자세한 내용이 없다".to_owned());
            // 읽기 전용이지만 고르고 복사할 수 있다(`&mut String` 을 바꿔도 버린다).
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .interactive(true),
            );
            if let Some((url, command)) = status.mcp_http_copy() {
                ui.horizontal(|ui| {
                    let copy_url = ui.button("주소 복사");
                    if copy_url.clicked() {
                        ui.ctx().copy_text(url);
                    }
                    output.copy_url = Some(copy_url.rect);
                    let copy_command = ui.button("tailscale serve 명령 복사");
                    if copy_command.clicked() {
                        ui.ctx().copy_text(command);
                    }
                    output.copy_command = Some(copy_command.rect);
                });
                ui.small("다른 기기에서 쓰는 법: docs/mcp-http.md");
            }
        });
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_ops::McpHttpView;

    fn listening() -> DaemonStatus {
        DaemonStatus::Connected {
            pid: 7,
            mcp_http: McpHttpView::Known(wz_client::McpHttp::Listening {
                url: "http://127.0.0.1:52187/mcp".into(),
                token_file: Some("/cfg/mcp-token".into()),
            }),
        }
    }

    fn input(events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024.0, 768.0),
            )),
            events,
            ..Default::default()
        }
    }

    fn key(key: egui::Key) -> Vec<egui::Event> {
        [true, false]
            .into_iter()
            .map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .collect()
    }

    fn copied(output: &egui::FullOutput) -> Vec<String> {
        output
            .platform_output
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// 상태 단추는 Tab 으로 가서 Enter 로 누를 수 있다.
    #[test]
    fn status_button_opens_from_the_keyboard() {
        let ctx = egui::Context::default();
        let status = listening();
        let frame = |events| {
            let mut clicked = false;
            ctx.run_ui(input(events), |ui| {
                clicked |= status_button(ui, &status);
            })
            .drop_without_applying_deltas();
            clicked
        };
        assert!(!frame(Vec::new()));
        assert!(!frame(key(egui::Key::Tab)), "Tab 은 초점만 옮긴다");
        let pressed = frame(key(egui::Key::Enter)) || frame(Vec::new());
        assert!(pressed, "Enter 로 눌리지 않았다");
    }

    /// 상세 창의 단추가 주소와 명령을 클립보드로 보낸다.
    #[test]
    fn window_copies_the_address_and_command() {
        let ctx = egui::Context::default();
        let status = listening();
        let mut open = true;
        let mut last = WindowOutput::default();
        let mut frame = |events| {
            let full = ctx.run_ui(input(events), |ui| {
                last = window(ui.ctx(), &status, &mut open);
            });
            let texts = copied(&full);
            full.drop_without_applying_deltas();
            (texts, last.copy_url, last.copy_command)
        };
        // 창이 처음 뜨는 몇 프레임은 크기를 잡는다.
        for _ in 0..3 {
            frame(Vec::new());
        }
        let (_, url_rect, command_rect) = frame(Vec::new());
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut click = |rect: Option<egui::Rect>| {
            let pos = rect.expect("복사 단추가 없다").center();
            frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
            let (texts, _, _) = frame(vec![button(pos, false)]);
            texts
        };
        assert_eq!(
            click(url_rect),
            vec!["http://127.0.0.1:52187/mcp".to_owned()]
        );
        assert_eq!(
            click(command_rect),
            vec!["tailscale serve --bg http://127.0.0.1:52187".to_owned()]
        );
    }

    /// MCP HTTP 가 꺼져 있으면 복사 단추가 없다.
    #[test]
    fn no_copy_buttons_without_mcp_http() {
        let ctx = egui::Context::default();
        let status = DaemonStatus::Connected {
            pid: 7,
            mcp_http: McpHttpView::Known(wz_client::McpHttp::Off),
        };
        let mut open = true;
        let mut out = WindowOutput::default();
        ctx.run_ui(input(Vec::new()), |ui| {
            out = window(ui.ctx(), &status, &mut open);
        })
        .drop_without_applying_deltas();
        assert!(out.copy_url.is_none() && out.copy_command.is_none());
    }
}
