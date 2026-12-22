//! LuaConsole 패널 — 원본 `FrmConsole`(+ 탭의 `FrmLuaEditor`)을 egui 로 옮긴다.
//!
//! 편집기는 `wz_lua::highlight`(원본 `Lua.xshd` 색)로 칸 안에 바로 색을 칠하고, 실행(F5)은
//! 워커 스레드가 든 `wz_lua::Sandbox` 에서 돈다. 그래서 긴 스크립트가 화면을 멈추지 않고,
//! 중지(Shift+F5)는 원본 `DoStringAsync` 의 취소처럼 `"Operation cancelled."` 로 끝낸다.
//! 원본처럼 실행할 때마다 스크립트 파일이 있는 폴더를 `package.path` 기준으로 다시 잡고
//! (`InitLuaEnv(baseDir)`), `콘솔 초기화` 는 Lua 상태를 새로 만든다(`InitLuaEnv(baseDir, true)`).
//! 아래 한 줄 입력은 같은 샌드박스에서 바로 실행한다.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use wz_lua::Sandbox;

use super::lua_editor;

/// 실행 결과 모델.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionOutcome {
    /// 청크가 돌려준 값들(문자열화).
    Values(Vec<String>),
    /// 문법/런타임 오류.
    Error(String),
}

/// 샌드박스를 만들고 `env`/`each`/`host_call`을 준비한다.
pub fn new_sandbox() -> Option<Sandbox> {
    sandbox_in(None).ok()
}

/// `base_dir`(스크립트 파일 폴더)를 `package.path` 에 넣은 샌드박스.
///
/// # Errors
///
/// Lua 상태를 만들거나 프렐류드를 읽지 못하면 그 오류 문장.
pub fn sandbox_in(base_dir: Option<&Path>) -> Result<Sandbox, String> {
    let mut sandbox = Sandbox::new().map_err(|e| e.to_string())?;
    sandbox
        .init(None, base_dir, None, None, Path::new("."))
        .map_err(|e| e.to_string())?;
    Ok(sandbox)
}

/// 청크를 실행하고 콘솔 줄로 바꾼다: `env:WriteLine` 출력, 반환값(없으면 그렇다고), 오류 순.
/// `cancel` 이 켜지면 원본처럼 `Operation cancelled.` 오류로 멈춘다.
pub fn run_entries(
    sandbox: &Sandbox,
    source: &str,
    cancel: &Arc<AtomicBool>,
) -> (ExecutionOutcome, Vec<ConsoleEntry>) {
    let outcome = match sandbox.do_string_with_cancel(source, cancel) {
        Ok(values) => ExecutionOutcome::Values(values),
        Err(error) => ExecutionOutcome::Error(error.to_string()),
    };
    let mut entries = Vec::new();
    let env_output = sandbox.drain_output();
    let mut lines: Vec<&str> = env_output.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    for line in lines {
        entries.push(ConsoleEntry {
            kind: EntryKind::Output,
            text: line.to_string(),
        });
    }
    match outcome.clone() {
        ExecutionOutcome::Values(values) if values.is_empty() => entries.push(ConsoleEntry {
            kind: EntryKind::System,
            text: "(반환값 없음)".to_string(),
        }),
        ExecutionOutcome::Values(values) => {
            entries.extend(values.into_iter().map(|text| ConsoleEntry {
                kind: EntryKind::Output,
                text,
            }));
        }
        ExecutionOutcome::Error(text) => entries.push(ConsoleEntry {
            kind: EntryKind::Error,
            text,
        }),
    }
    (outcome, entries)
}

/// 청크를 실행해 결과/오류를 돌려준다.
pub fn execute(sandbox: &mut Sandbox, source: &str) -> ExecutionOutcome {
    match sandbox.do_string(source) {
        Ok(values) => ExecutionOutcome::Values(values),
        Err(error) => ExecutionOutcome::Error(error.to_string()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Command,
    Output,
    Error,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleEntry {
    pub kind: EntryKind,
    pub text: String,
}

/// 콘솔 이력/입력 상태.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsoleModel {
    pub history: Vec<ConsoleEntry>,
    pub input: String,
    /// 실행한 명령(최근 순 아님, 입력 순서).
    pub commands: Vec<String>,
    /// ↑/↓ 탐색 위치.
    pub recall: Option<usize>,
}

impl ConsoleModel {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    /// 입력을 실행하고 이력에 명령/결과를 남긴다. 빈 입력은 무시.
    /// 샌드박스를 이 스레드에서 바로 써서 실행한다(시험용; 패널은 [`LuaWorker`]).
    #[cfg(test)]
    pub fn submit(&mut self, sandbox: &mut Sandbox, source: &str) -> Option<ExecutionOutcome> {
        let source = self.record_command(source)?;
        let (outcome, entries) = run_entries(sandbox, &source, &Arc::new(AtomicBool::new(false)));
        self.history.extend(entries);
        Some(outcome)
    }

    /// 입력 줄을 명령으로 남기고 비운다. 빈 입력이면 `None`.
    fn record_command(&mut self, source: &str) -> Option<String> {
        let source = source.trim();
        if source.is_empty() {
            return None;
        }
        self.history.push(ConsoleEntry {
            kind: EntryKind::Command,
            text: source.to_string(),
        });
        self.commands.push(source.to_string());
        self.recall = None;
        self.input.clear();
        Some(source.to_string())
    }

    /// ↑ — 직전 명령을 입력으로 가져온다.
    pub fn recall_prev(&mut self) -> Option<&str> {
        if self.commands.is_empty() {
            return None;
        }
        let index = match self.recall {
            None => self.commands.len() - 1,
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.recall = Some(index);
        self.input = self.commands[index].clone();
        Some(self.input.as_str())
    }

    /// ↓ — 다음 명령으로 이동. 마지막이면 입력을 비운다.
    pub fn recall_next(&mut self) -> Option<&str> {
        match self.recall {
            None => None,
            Some(i) if i + 1 < self.commands.len() => {
                self.recall = Some(i + 1);
                self.input = self.commands[i + 1].clone();
                Some(self.input.as_str())
            }
            Some(_) => {
                self.recall = None;
                self.input.clear();
                None
            }
        }
    }
}

/// 워커에 맡기는 일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LuaJob {
    /// 청크 실행. `base_dir` 는 스크립트 파일 폴더(원본 `InitLuaEnv(baseDir)`).
    Run {
        source: String,
        base_dir: Option<PathBuf>,
    },
    /// Lua 상태를 새로 만든다(원본 `InitLuaEnv(baseDir, true)`).
    Reset { base_dir: Option<PathBuf> },
}

/// 샌드박스를 든 워커 스레드. `wz_lua::Sandbox` 는 스레드를 넘지 못하므로 그 스레드에서 만들고
/// 그 스레드에서만 쓴다.
pub struct LuaWorker {
    tx: Sender<(LuaJob, Arc<AtomicBool>)>,
    rx: Receiver<Vec<ConsoleEntry>>,
    /// 보냈지만 답이 오지 않은 일마다 하나씩, 보낸 순서대로. 중지는 이것을 모두 켠다.
    /// 일마다 따로 두므로, 보낸 직후의 중지가 워커가 그 일을 꺼내는 순간 지워지지 않는다.
    cancels: std::collections::VecDeque<Arc<AtomicBool>>,
}

impl LuaWorker {
    #[must_use]
    pub fn spawn(waker: Option<egui::Context>) -> Self {
        let (tx, jobs) = crossbeam_channel::unbounded::<(LuaJob, Arc<AtomicBool>)>();
        let (replies, rx) = crossbeam_channel::unbounded::<Vec<ConsoleEntry>>();
        std::thread::spawn(move || {
            let mut base: Option<PathBuf> = None;
            let mut sandbox = sandbox_in(None);
            for (job, cancel) in jobs {
                let entries = match job {
                    LuaJob::Reset { base_dir } => {
                        sandbox = sandbox_in(base_dir.as_deref());
                        base = base_dir;
                        vec![ConsoleEntry {
                            kind: EntryKind::System,
                            text: "콘솔이 초기화되었습니다.".into(),
                        }]
                    }
                    LuaJob::Run { source, base_dir } => {
                        // 원본처럼 실행할 때마다 스크립트 폴더를 다시 잡는다. 전역은 남는다.
                        if base_dir != base {
                            if let Ok(sb) = &mut sandbox {
                                if let Err(error) =
                                    sb.init(None, base_dir.as_deref(), None, None, Path::new("."))
                                {
                                    sandbox = Err(error.to_string());
                                }
                            }
                            base = base_dir;
                        }
                        match &sandbox {
                            Ok(sb) => run_entries(sb, &source, &cancel).1,
                            Err(error) => vec![ConsoleEntry {
                                kind: EntryKind::Error,
                                text: format!("Lua 샌드박스를 만들지 못했습니다: {error}"),
                            }],
                        }
                    }
                };
                if replies.send(entries).is_err() {
                    break;
                }
                if let Some(ctx) = &waker {
                    ctx.request_repaint();
                }
            }
        });
        Self {
            tx,
            rx,
            cancels: std::collections::VecDeque::new(),
        }
    }

    pub fn send(&mut self, job: LuaJob) {
        let cancel = Arc::new(AtomicBool::new(false));
        if self.tx.send((job, Arc::clone(&cancel))).is_ok() {
            self.cancels.push_back(cancel);
        }
    }

    /// 지금 도는 스크립트를 멈춘다(원본 `menuStopRun`).
    pub fn stop(&self) {
        for cancel in &self.cancels {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn running(&self) -> bool {
        !self.cancels.is_empty()
    }

    /// 끝난 일의 콘솔 줄을 모두 받는다.
    pub fn poll(&mut self) -> Vec<ConsoleEntry> {
        let mut out = Vec::new();
        while let Ok(entries) = self.rx.try_recv() {
            self.cancels.pop_front();
            out.extend(entries);
        }
        out
    }

    /// 모든 일이 끝날 때까지 기다린다(시험용).
    #[cfg(test)]
    fn wait(&mut self) -> Vec<ConsoleEntry> {
        let mut out = Vec::new();
        while !self.cancels.is_empty() {
            match self.rx.recv_timeout(std::time::Duration::from_secs(30)) {
                Ok(entries) => {
                    self.cancels.pop_front();
                    out.extend(entries);
                }
                Err(_) => break,
            }
        }
        out
    }
}

/// 편집기 문서 하나(원본 탭 하나).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuaDocument {
    pub path: Option<PathBuf>,
    pub text: String,
    /// 마지막으로 열거나 저장한 내용.
    saved: String,
}

impl Default for LuaDocument {
    fn default() -> Self {
        Self::new(lua_editor::DEFAULT_SCRIPT.to_string())
    }
}

impl LuaDocument {
    #[must_use]
    pub fn new(text: String) -> Self {
        Self {
            path: None,
            saved: text.clone(),
            text,
        }
    }

    /// # Errors
    ///
    /// 파일을 읽지 못하면 그 오류.
    pub fn open(path: &Path) -> std::io::Result<Self> {
        // 원본 예제(`DumpImages.lua` 등)는 BOM 이 붙어 있다. 청크로 실행하면 첫 바이트에서
        // 문법 오류가 나므로 뗀다.
        let text = wz_lua::strip_bom(&std::fs::read_to_string(path)?).to_string();
        Ok(Self {
            path: Some(path.to_path_buf()),
            saved: text.clone(),
            text,
        })
    }

    /// # Errors
    ///
    /// 파일을 쓰지 못하면 그 오류.
    pub fn save_to(&mut self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, &self.text)?;
        self.path = Some(path.to_path_buf());
        self.saved.clone_from(&self.text);
        Ok(())
    }

    #[must_use]
    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }

    /// 탭 제목: 파일 이름(없으면 `새 스크립트`), 고친 뒤 저장하지 않았으면 `*`.
    #[must_use]
    pub fn title(&self) -> String {
        let name = self.path.as_deref().and_then(Path::file_name).map_or_else(
            || "새 스크립트".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        if self.dirty() {
            format!("{name}*")
        } else {
            name
        }
    }

    /// 실행 기준 폴더(파일이 있는 폴더).
    #[must_use]
    pub fn base_dir(&self) -> Option<PathBuf> {
        self.path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }
}

/// 저장하지 않은 변경이 있을 때 기다리는 바꾸기.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replace {
    New,
    Open,
}

/// LuaConsole 패널 상태.
#[derive(Default)]
pub struct LuaConsolePanelState {
    pub document: LuaDocument,
    pub console: ConsoleModel,
    worker: Option<LuaWorker>,
    /// 저장·버리기·취소를 묻는 중인 바꾸기.
    pub confirm: Option<Replace>,
}

impl LuaConsolePanelState {
    fn worker(&mut self, ctx: &egui::Context) -> &mut LuaWorker {
        self.worker
            .get_or_insert_with(|| LuaWorker::spawn(Some(ctx.clone())))
    }

    /// 편집기의 스크립트를 실행한다(원본 `menuRun`, F5).
    pub fn run_document(&mut self, ctx: &egui::Context) {
        if self.worker.as_ref().is_some_and(LuaWorker::running) {
            self.console.history.push(ConsoleEntry {
                kind: EntryKind::System,
                text: "이전 작업을 진행중입니다.".into(),
            });
            return;
        }
        self.console.history.push(ConsoleEntry {
            kind: EntryKind::System,
            text: format!("실행: {}...", self.document.title().trim_end_matches('*')),
        });
        let job = LuaJob::Run {
            source: self.document.text.clone(),
            base_dir: self.document.base_dir(),
        };
        self.worker(ctx).send(job);
    }
}

fn open_document(panel: &mut LuaConsolePanelState) {
    if let Some(path) = rfd::FileDialog::new()
        .add_filter("Lua 스크립트 파일", &["lua"])
        .add_filter("모든 파일", &["*"])
        .pick_file()
    {
        match LuaDocument::open(&path) {
            Ok(document) => panel.document = document,
            Err(error) => panel.console.history.push(ConsoleEntry {
                kind: EntryKind::Error,
                text: format!("{}: {error}", path.display()),
            }),
        }
    }
}

fn save_document(panel: &mut LuaConsolePanelState, save_as: bool) {
    let path = match (&panel.document.path, save_as) {
        (Some(path), false) => Some(path.clone()),
        _ => rfd::FileDialog::new()
            .add_filter("Lua 스크립트 파일", &["lua"])
            .set_file_name("script.lua")
            .save_file(),
    };
    if let Some(path) = path {
        if let Err(error) = panel.document.save_to(&path) {
            panel.console.history.push(ConsoleEntry {
                kind: EntryKind::Error,
                text: format!("{}: {error}", path.display()),
            });
        }
    }
}

/// 문서를 바꾼다. 저장하지 않은 변경이 있으면 바로 바꾸지 않고 먼저 묻는다.
fn request_replace(panel: &mut LuaConsolePanelState, replace: Replace) {
    if panel.document.dirty() {
        panel.confirm = Some(replace);
    } else {
        do_replace(panel, &replace);
    }
}

fn do_replace(panel: &mut LuaConsolePanelState, replace: &Replace) {
    match replace {
        Replace::New => panel.document = LuaDocument::new(String::new()),
        Replace::Open => open_document(panel),
    }
}

/// 묻는 줄: 저장하고 계속 / 버리고 계속 / 취소. 저장을 취소하거나 실패하면 문서를 그대로 둔다.
fn show_confirm(ui: &mut egui::Ui, panel: &mut LuaConsolePanelState) {
    let Some(replace) = panel.confirm.clone() else {
        return;
    };
    ui.horizontal(|ui| {
        ui.colored_label(
            egui::Color32::from_rgb(220, 160, 40),
            format!(
                "{} 에 저장하지 않은 변경이 있습니다.",
                panel.document.title()
            ),
        );
        if ui.button("저장하고 계속").clicked() {
            save_document(panel, false);
            panel.confirm = None;
            if !panel.document.dirty() {
                do_replace(panel, &replace);
            }
        }
        if ui.button("버리고 계속").clicked() {
            panel.confirm = None;
            do_replace(panel, &replace);
        }
        if ui.button("취소").clicked() {
            panel.confirm = None;
        }
    });
}

/// 패널 렌더: 메뉴 줄, 색칠한 편집기, 콘솔 출력, 한 줄 입력.
pub fn show(ui: &mut egui::Ui, panel: &mut LuaConsolePanelState) {
    let ctx = ui.ctx().clone();
    if let Some(worker) = &mut panel.worker {
        panel.console.history.extend(worker.poll());
    }
    let running = panel.worker.as_ref().is_some_and(LuaWorker::running);

    let (f5, shift_f5) = ui.input(|i| {
        let f5 = i.key_pressed(egui::Key::F5);
        (f5 && !i.modifiers.shift, f5 && i.modifiers.shift)
    });
    ui.horizontal(|ui| {
        if ui.button("새로 만들기").clicked() {
            request_replace(panel, Replace::New);
        }
        if ui.button("열기").clicked() {
            request_replace(panel, Replace::Open);
        }
        if ui.button("저장").clicked() {
            save_document(panel, false);
        }
        if ui.button("다른 이름으로 저장").clicked() {
            save_document(panel, true);
        }
        ui.separator();
        if ui
            .add_enabled(!running, egui::Button::new("실행 (F5)"))
            .clicked()
            || f5
        {
            panel.run_document(&ctx);
        }
        if ui
            .add_enabled(running, egui::Button::new("중지 (Shift+F5)"))
            .clicked()
            || shift_f5
        {
            if let Some(worker) = &panel.worker {
                worker.stop();
            }
        }
        if ui
            .add_enabled(!running, egui::Button::new("콘솔 초기화"))
            .clicked()
        {
            let base_dir = panel.document.base_dir();
            panel.worker(&ctx).send(LuaJob::Reset { base_dir });
        }
        if running {
            ui.spinner();
        }
        ui.label(panel.document.title());
    });

    show_confirm(ui, panel);

    // 편집기: 줄 번호와 칸 안 색칠.
    let mut cursor_line = String::from("줄 1, 열 1");
    ui.horizontal_top(|ui| {
        ui.add(
            egui::Label::new(
                egui::RichText::new(lua_editor::gutter_text(&panel.document.text))
                    .monospace()
                    .color(egui::Color32::from_gray(120)),
            )
            .selectable(false),
        );
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
            let mut job = lua_editor::highlighted_job(
                text.as_str(),
                egui::TextStyle::Monospace.resolve(ui.style()),
            );
            job.wrap.max_width = wrap_width;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let output = egui::TextEdit::multiline(&mut panel.document.text)
            .desired_rows(12)
            .desired_width(f32::INFINITY)
            .code_editor()
            .layouter(&mut layouter)
            .show(ui);
        if let Some(range) = output.cursor_range {
            let primary: usize = range.primary.index.into();
            let secondary: usize = range.secondary.index.into();
            cursor_line = lua_editor::cursor_status(&panel.document.text, primary);
            if primary != secondary {
                let kinds = lua_editor::selection_kinds(&panel.document.text, primary, secondary);
                let names: Vec<String> = kinds.iter().map(|k| format!("{k:?}")).collect();
                cursor_line.push_str(&format!(" · 선택 {}", names.join("/")));
            }
        }
    });
    ui.label(egui::RichText::new(cursor_line).weak());
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("lua_console_output")
        .max_height(180.0)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for entry in &panel.console.history {
                let text = match entry.kind {
                    EntryKind::Command => format!("> {}", entry.text),
                    EntryKind::Output => format!("  {}", entry.text),
                    EntryKind::Error => format!("! {}", entry.text),
                    EntryKind::System => entry.text.clone(),
                };
                let rich = egui::RichText::new(text).monospace();
                let rich = match entry.kind {
                    EntryKind::Command => rich.strong(),
                    EntryKind::Output => rich,
                    EntryKind::Error => rich.color(egui::Color32::from_rgb(220, 80, 80)),
                    EntryKind::System => rich.color(egui::Color32::from_gray(150)),
                };
                ui.label(rich);
            }
        });

    ui.horizontal(|ui| {
        ui.label(">");
        let response = ui.add(
            egui::TextEdit::singleline(&mut panel.console.input)
                .hint_text("return 1+2")
                .desired_width(360.0),
        );
        if response.has_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                panel.console.recall_prev();
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                panel.console.recall_next();
            }
        }
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.add_enabled(!running, egui::Button::new("Run")).clicked() || enter) && !running {
            let input = panel.console.input.clone();
            if let Some(source) = panel.console.record_command(&input) {
                let base_dir = panel.document.base_dir();
                panel.worker(&ctx).send(LuaJob::Run { source, base_dir });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox() -> Sandbox {
        new_sandbox().expect("sandbox")
    }

    #[test]
    fn executes_and_returns_values() {
        let mut sb = sandbox();
        assert_eq!(
            execute(&mut sb, "return 1+2, 'lua'"),
            ExecutionOutcome::Values(vec!["3".into(), "lua".into()])
        );
    }

    #[test]
    fn runtime_error_is_reported() {
        let mut sb = sandbox();
        match execute(&mut sb, "error('boom')") {
            ExecutionOutcome::Error(message) => assert!(message.contains("boom"), "{message}"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn history_records_command_and_output() {
        let mut sb = sandbox();
        let mut model = ConsoleModel::new();
        model.input = "return 'hello'".into();
        let outcome = model.submit(&mut sb, "return 'hello'");
        assert_eq!(
            outcome,
            Some(ExecutionOutcome::Values(vec!["hello".into()]))
        );
        assert_eq!(model.history.len(), 2);
        assert_eq!(model.history[0].kind, EntryKind::Command);
        assert_eq!(model.history[0].text, "return 'hello'");
        assert_eq!(model.history[1].kind, EntryKind::Output);
        assert_eq!(model.history[1].text, "hello");
        assert!(model.input.is_empty());
    }

    #[test]
    fn empty_input_is_ignored_and_errors_are_recorded() {
        let mut sb = sandbox();
        let mut model = ConsoleModel::new();
        assert_eq!(model.submit(&mut sb, "   "), None);
        assert!(model.history.is_empty());
        model.submit(&mut sb, "error('nope')");
        assert_eq!(model.history.len(), 2);
        assert_eq!(model.history[1].kind, EntryKind::Error);
        assert!(model.history[1].text.contains("nope"));
    }

    #[test]
    fn command_history_recalls_up_and_down() {
        let mut sb = sandbox();
        let mut model = ConsoleModel::new();
        model.submit(&mut sb, "return 1");
        model.submit(&mut sb, "return 2");
        assert_eq!(model.commands, vec!["return 1", "return 2"]);
        assert_eq!(model.recall_prev(), Some("return 2"));
        assert_eq!(model.recall_prev(), Some("return 1"));
        assert_eq!(model.recall_prev(), Some("return 1"));
        assert_eq!(model.recall_next(), Some("return 2"));
        assert_eq!(model.recall_next(), None);
        assert!(model.input.is_empty());
    }

    #[test]
    fn env_writeline_output_is_recorded_before_return_values() {
        let mut sb = sandbox();
        let mut model = ConsoleModel::new();
        model.submit(&mut sb, "env:WriteLine('hi {0}', 'lua') return 7");
        let kinds: Vec<EntryKind> = model.history.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![EntryKind::Command, EntryKind::Output, EntryKind::Output]
        );
        assert_eq!(model.history[1].text, "hi lua");
        assert_eq!(model.history[2].text, "7");
    }

    #[test]
    fn the_worker_runs_scripts_and_stops_long_ones() {
        let mut worker = LuaWorker::spawn(None);
        worker.send(LuaJob::Run {
            source: "x = 41 env:WriteLine('x={0}', x) return x + 1".into(),
            base_dir: None,
        });
        let entries = worker.wait();
        let texts: Vec<&str> = entries.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["x=41", "42"]);

        // 전역은 다음 실행에도 남는다. 초기화하면 사라진다.
        worker.send(LuaJob::Run {
            source: "return x".into(),
            base_dir: None,
        });
        assert_eq!(worker.wait().last().unwrap().text, "41");
        worker.send(LuaJob::Reset { base_dir: None });
        worker.send(LuaJob::Run {
            source: "return x".into(),
            base_dir: None,
        });
        let entries = worker.wait();
        assert_eq!(entries[0].text, "콘솔이 초기화되었습니다.");
        assert_eq!(entries.last().unwrap().text, "nil");

        // 끝나지 않는 스크립트도 중지하면 원본 문구로 끝난다.
        worker.send(LuaJob::Run {
            source: "while true do end".into(),
            base_dir: None,
        });
        assert!(worker.running());
        std::thread::sleep(std::time::Duration::from_millis(50));
        worker.stop();
        let entries = worker.wait();
        let last = entries.last().unwrap();
        assert_eq!(last.kind, EntryKind::Error);
        assert!(last.text.contains("Operation cancelled."), "{}", last.text);
        // 중지는 다음 실행에 남지 않는다.
        worker.send(LuaJob::Run {
            source: "return 'ok'".into(),
            base_dir: None,
        });
        assert_eq!(worker.wait().last().unwrap().text, "ok");
    }

    #[test]
    fn scripts_require_modules_next_to_their_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("helper.lua"), "return { answer = 7 }").unwrap();
        let script = dir.path().join("main.lua");
        std::fs::write(&script, "return require('helper').answer").unwrap();
        let document = LuaDocument::open(&script).unwrap();
        let mut worker = LuaWorker::spawn(None);
        worker.send(LuaJob::Run {
            source: document.text.clone(),
            base_dir: document.base_dir(),
        });
        assert_eq!(worker.wait().last().unwrap().text, "7");
    }

    #[test]
    fn a_stop_right_after_run_is_not_lost() {
        let mut worker = LuaWorker::spawn(None);
        // 워커가 일을 꺼내기 전에 멈춘다. 그래도 끝나지 않는 스크립트가 돌지 않아야 한다.
        worker.send(LuaJob::Run {
            source: "while true do end".into(),
            base_dir: None,
        });
        worker.stop();
        let entries = worker.wait();
        assert!(entries
            .last()
            .unwrap()
            .text
            .contains("Operation cancelled."));
        worker.send(LuaJob::Run {
            source: "return 1".into(),
            base_dir: None,
        });
        assert_eq!(worker.wait().last().unwrap().text, "1");
    }

    #[test]
    fn bom_scripts_open_and_run() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bom.lua");
        std::fs::write(&path, "\u{feff}return 'bom ok'").unwrap();
        let document = LuaDocument::open(&path).unwrap();
        assert!(!document.text.starts_with('\u{feff}'));
        let mut worker = LuaWorker::spawn(None);
        worker.send(LuaJob::Run {
            source: document.text.clone(),
            base_dir: None,
        });
        assert_eq!(worker.wait().last().unwrap().text, "bom ok");
    }

    #[test]
    fn replacing_a_dirty_document_asks_first() {
        let mut panel = LuaConsolePanelState::default();
        panel.document.text.push_str("-- edit");
        request_replace(&mut panel, Replace::New);
        assert_eq!(panel.confirm, Some(Replace::New));
        assert!(panel.document.text.ends_with("-- edit"), "묻는 동안 그대로");
        panel.confirm = None;
        panel.document = LuaDocument::new("x".into());
        request_replace(&mut panel, Replace::New);
        assert_eq!(panel.confirm, None);
        assert!(panel.document.text.is_empty(), "고친 게 없으면 바로 바꾼다");
    }

    #[test]
    fn documents_track_their_file_and_unsaved_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut document = LuaDocument::new(String::new());
        assert_eq!(document.title(), "새 스크립트");
        assert_eq!(document.base_dir(), None);
        document.text.push_str("return 1");
        assert_eq!(document.title(), "새 스크립트*");
        let path = dir.path().join("a.lua");
        document.save_to(&path).unwrap();
        assert_eq!(document.title(), "a.lua");
        assert_eq!(document.base_dir().as_deref(), Some(dir.path()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "return 1");
        let reopened = LuaDocument::open(&path).unwrap();
        assert!(!reopened.dirty());
        assert_eq!(reopened.text, "return 1");
    }

    #[test]
    fn each_and_host_call_are_available() {
        let mut sb = sandbox();
        let outcome = execute(
            &mut sb,
            "local list = host_call(function(a,b) return a+b end, 2, 5)\nreturn list",
        );
        assert_eq!(outcome, ExecutionOutcome::Values(vec!["7".into()]));
    }
}
