//! 모든 화면 방식이 함께 쓰는 메뉴. 도구는 여기에 더하지 않는다([`crate::tools::TOOLS`]).

use crate::async_io;
use crate::desk::Desk;
use crate::panels::{options, unity_panel};

/// 파일 열기 단축키.
pub const OPEN: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);

/// 메뉴에서 여는 창들.
#[derive(Default)]
pub struct Dialogs {
    pub about: bool,
    /// 데몬 상태 상세 창(#186).
    pub daemon: bool,
    pub options: options::OptionsState,
}

pub fn file(ui: &mut egui::Ui, desk: &mut Desk) {
    let keys = ui.ctx().format_shortcut(&OPEN);
    if ui.button(format!("WZ / MS 열기 ({keys})")).clicked() {
        async_io::open_file_dialog(&mut desk.state);
        ui.close();
    }
    if ui
        .add_enabled(
            !desk.unity.is_loading(),
            egui::Button::new("Unity 폴더 열기 (Classic World)…"),
        )
        .clicked()
    {
        unity_panel::pick_and_open(&mut desk.unity);
        ui.close();
    }
    // A pending load would republish its archive after Close.
    if ui
        .add_enabled(!desk.state.loading, egui::Button::new("닫기"))
        .clicked()
    {
        desk.state.close_active();
        desk.state.status = "닫힘".into();
        ui.close();
    }
    if ui
        .add_enabled(!desk.state.loading, egui::Button::new("모두 닫기"))
        .clicked()
    {
        desk.state.close_all();
        desk.state.status = "모두 닫힘".into();
        ui.close();
    }
    if ui.button("종료").clicked() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

pub fn jobs(ui: &mut egui::Ui, desk: &mut Desk, dialogs: &mut Dialogs) {
    if ui.button("StringLinker 로드 (Data 루트)").clicked() {
        async_io::load_string_linker(&mut desk.state);
        ui.close();
    }
    if ui.button("옵션 (Options)").clicked() {
        open_options(dialogs);
        ui.close();
    }
    if ui.button("맵 BGM 정지").clicked() {
        crate::sound_player::stop(&mut desk.state);
        ui.close();
    }
}

pub fn help(ui: &mut egui::Ui, dialogs: &mut Dialogs) {
    if ui.button("정보 (About)").clicked() {
        dialogs.about = true;
        ui.close();
    }
}

pub fn open_options(dialogs: &mut Dialogs) {
    dialogs.options.reload();
    dialogs.options.open = true;
}

/// 데몬 상태 단추. 누르면 상세 창을 여닫는다.
pub fn daemon(ui: &mut egui::Ui, desk: &Desk, dialogs: &mut Dialogs) {
    let daemon = desk.state.ops.daemon_status();
    if crate::daemon_view::status_button(ui, &daemon) {
        dialogs.daemon = !dialogs.daemon;
    }
}
