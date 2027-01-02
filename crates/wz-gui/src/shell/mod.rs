//! 화면 방식. 창의 배치를 정하고, 안에 놓이는 것은 모두 같은 [`Desk`] 와 [`TOOLS`] 에서 온다.
//!
//! 방식을 더할 때는 [`Arrangement`] 에 한 줄과 배치 모듈 하나를 더한다. 화면 내용([`parts`])은 다시
//! 만들지 않는다.

mod bench;
mod beside;
mod book;
mod classic;
pub mod menu;
mod offers;
mod parts;
mod stage;
mod stage_drawer;
pub mod theme;

use std::collections::BTreeMap;

pub use menu::Dialogs;

use crate::async_io;
use crate::desk::Desk;
use crate::library::{Library, Located, Subject};
use crate::prefs::Prefs;
use crate::tools::{self, Classic, Screen, TOOLS};

/// 화면을 오가는 방식. 옵션 창에서 고른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Arrangement {
    /// 기능을 세로로 늘어놓은 예전 화면. 새 화면이 다 갖춰질 때까지 처음 값이다(#256).
    #[default]
    Classic,
    /// 찾는 칸 곁에 무대를 늘 둔다.
    Beside,
}

impl Arrangement {
    pub const ALL: [Self; 2] = [Self::Classic, Self::Beside];

    /// 설정 파일에 적는 이름.
    pub fn id(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Beside => "beside",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "예전 화면",
            Self::Beside => "무대 곁에 두기 (만드는 중)",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Classic => "기능이 한 줄로 모두 늘어서 있어요.",
            Self::Beside => "왼쪽에서 찾고, 오른쪽 무대에서 맵을 봐요.",
        }
    }
}

/// 내용이 배치에게 부탁하는 이동. 내용은 어디에 나올지 모르고, 배치가 정한다.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    /// 대상을 골라 도감에서 연다.
    Subject(Subject),
    /// 고른 대상을 그 화면에서 본다.
    Screen(Screen),
    /// 찾은 목록으로.
    List,
    /// 이전에 보던 것으로.
    Back,
}

/// 대상 하나를 보는 자리.
#[derive(Default)]
pub struct Look {
    pub subject: Option<Subject>,
    /// 보고 있는 움직이는 그림의 가상 경로.
    pub clip: Option<String>,
    /// 누른 저장. 프레임 끝에 대화상자를 연다.
    save: Option<(&'static offers::Save, offers::Source)>,
}

/// 기억하는 지나온 대상 수.
const PAST_KEPT: usize = 50;

/// 새 화면들이 함께 쓰는 자리. 배치를 바꿔도 남는다.
pub struct Shell {
    /// 입힌 모양. 방식이 바뀔 때만 다시 입힌다.
    themed: Option<bool>,
    /// 찾는 칸에 보이는 화면.
    side: Screen,
    /// 화면마다 열어 둔 도구([`tools::Tool::id`]).
    open: BTreeMap<Screen, &'static str>,
    /// 무대의 "올린 것" 칸을 펼쳤는지.
    drawer: bool,
    library: Library,
    stage: stage::Stage,
    /// 지금 보는 대상. 화면 넷이 함께 쓴다.
    look: Look,
    /// 작업대에서 보고 있는 움직이는 그림의 경로.
    raw_clip: Option<String>,
    /// 지나온 대상(목록은 `None`).
    past: Vec<Option<Subject>>,
    /// 이번 프레임에 내용이 부탁한 이동.
    go: Option<Go>,
    /// 찾는 칸에서 Enter 를 눌렀다. 결과가 오면 맨 위 것을 연다.
    enter: bool,
    /// 원본 마디를 보이려고 여는 중인 파일과, 열기를 시작했는지.
    reveal: Option<(Located, bool)>,
    /// 데이터 폴더를 고르는 대화상자를 열지.
    pick: bool,
    /// 저장할 이름과 내용.
    ready: Option<(&'static str, Vec<u8>)>,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            themed: None,
            side: Screen::Book,
            open: BTreeMap::new(),
            drawer: false,
            library: Library::default(),
            stage: stage::Stage::default(),
            look: Look::default(),
            raw_clip: None,
            past: Vec::new(),
            go: None,
            enter: false,
            reveal: None,
            pick: false,
            ready: None,
        }
    }
}

impl Shell {
    /// 도구를 그 도구가 속한 화면에서 연다.
    fn open_tool(&mut self, id: &'static str) {
        let Some(tool) = tools::find(id) else {
            return;
        };
        self.open.insert(tool.screen, tool.id);
        match tool.screen {
            Screen::Stage => self.drawer = true,
            Screen::Program => {}
            side => self.side = side,
        }
    }

    fn open_in(&self, screen: Screen) -> Option<&'static tools::Tool> {
        self.open.get(&screen).and_then(|id| tools::find(id))
    }

    /// 이미 만든 파일 내용을 프레임 끝에 저장 대화상자로 저장한다.
    fn save_ready(&mut self, name: &'static str, bytes: Vec<u8>) {
        self.ready = Some((name, bytes));
    }

    /// 프레임 끝에 데이터 폴더를 고르는 대화상자를 연다.
    fn pick_folder(&mut self) {
        self.pick = true;
    }

    fn can_go_back(&self) -> bool {
        !self.past.is_empty()
    }

    /// 방금 본 대상. 겹치지 않게, 새것부터.
    fn recent(&self, count: usize) -> Vec<Subject> {
        let mut out: Vec<Subject> = Vec::new();
        for subject in self.past.iter().rev().flatten() {
            if !out.contains(subject) {
                out.push(subject.clone());
            }
            if out.len() == count {
                break;
            }
        }
        out
    }

    fn look_at(&mut self, subject: Option<Subject>) {
        self.look = Look {
            subject,
            ..Look::default()
        };
    }

    fn remember(&mut self) {
        let now = self.look.subject.take();
        if self.past.last() != Some(&now) {
            self.past.push(now);
        }
        if self.past.len() > PAST_KEPT {
            self.past.remove(0);
        }
    }

    /// 내용이 부탁한 이동을 한다.
    fn travel(&mut self, desk: &mut Desk, go: Go) {
        // 기다리는 동안 다른 것을 골랐으면 Enter 는 잊는다.
        self.enter &= go == Go::List;
        match go {
            Go::Subject(subject) => {
                self.remember();
                self.look_at(Some(subject));
                self.close_tool(Screen::Book);
                self.side = Screen::Book;
            }
            Go::List => {
                if self.look.subject.is_some() {
                    self.remember();
                    self.look_at(None);
                }
                self.close_tool(Screen::Book);
                self.side = Screen::Book;
            }
            Go::Back => {
                if let Some(subject) = self.past.pop() {
                    self.look_at(subject);
                    self.close_tool(Screen::Book);
                    self.side = Screen::Book;
                }
            }
            Go::Screen(screen) => {
                if let Some(subject) = self.look.subject.clone() {
                    match screen {
                        Screen::Bench => {
                            self.library.locate(&subject);
                            self.close_tool(Screen::Bench);
                        }
                        Screen::Stage => stage::put(self, desk, &subject),
                        Screen::Book | Screen::Patch | Screen::Program => {}
                    }
                }
                if !matches!(screen, Screen::Stage | Screen::Program) {
                    self.side = screen;
                }
            }
        }
    }

    fn close_tool(&mut self, screen: Screen) {
        self.open.remove(&screen);
    }

    /// 뒤에서 끝난 일(찾기, 그림, 원본 자리, 저장)을 받는다.
    fn settle(&mut self, ctx: &egui::Context, desk: &mut Desk, prefs: &Prefs) {
        let state = &mut desk.state;
        self.library.share(&state.ops);
        let root = async_io::data_root_from_env()
            .or_else(|| prefs.data_root().filter(|dir| dir.is_dir()))
            .or_else(|| async_io::find_data_root(state.archive_path.as_deref()))
            // 다른 폴더의 파일을 열거나 파일을 닫아도 보던 도감은 남는다.
            .or_else(|| self.library.root().map(std::path::Path::to_path_buf));
        let before = self.library.root().map(std::path::Path::to_path_buf);
        self.library.set_root(&state.ops, root);
        // 다른 폴더에서 고른 것은 이름과 설명이 그 폴더의 것이라 새 폴더의 그림과 섞이지 않게 잊는다.
        if before.is_some() && before.as_deref() != self.library.root() {
            self.past.clear();
            // 앞 폴더에서 열던 맵은 받지 않는다.
            state.map_opening = None;
            self.stage.leave_root();
            self.look_at(None);
        }
        self.library.poll(ctx);
        match self.library.located.take() {
            Some(Ok(at)) => self.reveal = Some((at, false)),
            Some(Err(why)) => state.status = why,
            None => {}
        }
        if let Some((out, result)) = self.library.saved.take() {
            state.status = match result {
                Ok(()) => format!("저장했어요: {}", out.display()),
                Err(why) => format!("저장하지 못했어요 ({}): {why}", out.display()),
            };
        }
        if let Some(((file, path), opening)) = self.reveal.take() {
            if state.loading {
                self.reveal = Some(((file, path), opening));
            } else if async_io::reveal_in_file(state, &file, &path) {
                state.status = format!("원본 마디: {path}");
            } else if !opening {
                async_io::open_file_dialog_with_path(state, file.clone());
                state.open_to_look = state.loading;
                self.reveal = Some(((file, path), true));
            }
        }
    }

    /// 이번 프레임에 부탁받은 대화상자를 연다.
    fn dialogs(&mut self, desk: &mut Desk, prefs: &mut Prefs) {
        if std::mem::take(&mut self.pick) {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                match data_folder(&dir) {
                    Some(root) => {
                        if let Err(why) = prefs.set_data_root(&root) {
                            desk.state.status = why;
                        }
                    }
                    None => {
                        desk.state.status = format!(
                            "이 폴더에서 이름표(String)를 찾지 못했어요: {}",
                            dir.display()
                        );
                    }
                }
            }
        }
        if let Some((name, bytes)) = self.ready.take() {
            let mut dialog = rfd::FileDialog::new().set_file_name(name);
            if let Some(dir) = desk.state.save_dir() {
                dialog = dialog.set_directory(dir);
            }
            if let Some(out) = dialog.save_file() {
                desk.state.remember_save_dir(&out);
                desk.state.status = match std::fs::write(&out, bytes) {
                    Ok(()) => format!("저장했어요: {}", out.display()),
                    Err(why) => format!("저장하지 못했어요 ({}): {why}", out.display()),
                };
            }
        }
        let Some((save, source)) = self.look.save.take() else {
            return;
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter(save.extension.to_uppercase(), &[save.extension])
            .set_file_name(offers::file_name(save, &source));
        if let Some(dir) = desk.state.save_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(out) = dialog.save_file() {
            desk.state.remember_save_dir(&out);
            desk.state.status = format!("저장하는 중이에요: {}", out.display());
            self.library
                .save(source.file.clone(), out, move |ops, root| {
                    (save.make)(ops, root, &source)
                });
        }
    }

    /// 창 안쪽을 그린다. 대화 창(옵션·데몬·정보)은 부르는 쪽이 그린다.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        desk: &mut Desk,
        dialogs: &mut Dialogs,
        prefs: &mut Prefs,
    ) {
        let arrangement = prefs.arrangement();
        let new = arrangement != Arrangement::Classic;
        if self.themed != Some(new) {
            theme::apply(ui.ctx(), new);
            self.themed = Some(new);
        }
        if !new {
            classic::show(ui, desk, dialogs);
            return;
        }
        // 메인 트리에서 고른 Unity 마디는 Unity 도구가 보여 준다.
        if std::mem::take(&mut desk.unity_show) {
            self.open_tool(tools::UNITY);
        }
        self.settle(ui.ctx(), desk, prefs);
        match arrangement {
            Arrangement::Classic => {}
            Arrangement::Beside => beside::show(ui, self, desk, dialogs),
        }
        if let Some(go) = self.go.take() {
            self.travel(desk, go);
            ui.ctx().request_repaint();
        }
        self.dialogs(desk, prefs);
    }
}

/// 고른 폴더에서 데이터 루트를 찾는다. 이름표(`String`)가 있는 폴더이거나, 그 안의 `Data` 다.
fn data_folder(picked: &std::path::Path) -> Option<std::path::PathBuf> {
    [picked.to_path_buf(), picked.join("Data")]
        .into_iter()
        .find(|dir| crate::library::is_data_root(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: egui::Vec2 = egui::vec2(1024.0, 640.0);

    /// 두 프레임을 그리고(첫 프레임은 크기만 잰다) 화면에 나온 글을 모두 돌려준다.
    fn draw(
        ctx: &egui::Context,
        shell: &mut Shell,
        desk: &mut Desk,
        arrangement: Arrangement,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), t.pos + t.galley.size() / 2.0));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        // 무대와 예전 화면은 하나뿐인 렌더 장치로 맵을 그린다.
        let _serial = crate::render_bridge::render_lock();
        let mut dialogs = Dialogs::default();
        let mut prefs = Prefs::default();
        let _ = prefs.set_arrangement(arrangement);
        let mut out = Vec::new();
        for events in [events, Vec::new()] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, LAPTOP)),
                events,
                ..Default::default()
            };
            let mut full = ctx.run_ui(input, |ui| shell.show(ui, desk, &mut dialogs, &mut prefs));
            full.textures_delta.clear();
            out.clear();
            for clipped in &full.shapes {
                texts(&clipped.shape, &mut out);
            }
        }
        out
    }

    fn has(texts: &[(String, egui::Pos2)], text: &str) -> bool {
        texts.iter().any(|(t, _)| t == text)
    }

    fn click(at: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(at), button(true), button(false)]
    }

    #[test]
    fn arrangement_ids_are_unique_and_read_back() {
        for a in Arrangement::ALL {
            assert_eq!(Arrangement::from_id(a.id()), Some(a));
        }
        assert_eq!(Arrangement::from_id("없는 것"), None);
    }

    /// 어느 화면에 속한 도구든 열면 그 이름이 창에 나온다.
    #[test]
    fn every_tool_opens_beside_the_stage() {
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        for screen in [
            Screen::Book,
            Screen::Patch,
            Screen::Bench,
            Screen::Stage,
            Screen::Program,
        ] {
            for tool in tools::listed(screen) {
                shell.open_tool(tool.id);
                let texts = draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
                // 목록의 이름이 아니라 연 도구의 머리인지 본다.
                let (at, _) = texts
                    .iter()
                    .enumerate()
                    .find(|(_, (t, _))| t == tool.name)
                    .unwrap_or_else(|| panic!("{}", tool.id));
                let back = at > 0 && texts[at - 1].0.starts_with('◀');
                assert!(back || screen == Screen::Program, "{}: {texts:?}", tool.id);
            }
        }
    }

    #[test]
    fn the_classic_screen_still_draws() {
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        let texts = draw(
            &ctx,
            &mut shell,
            &mut desk,
            Arrangement::Classic,
            Vec::new(),
        );
        // 창 밖으로 밀린 것은 그리지 않으므로 맨 위 도구만 본다.
        assert!(has(&texts, "인스펙터"), "{texts:?}");
    }

    /// 탭을 누르면 화면이 바뀌고, 방식을 바꿨다 돌아와도 연 도구와 고른 탭이 남는다.
    #[test]
    fn switching_the_arrangement_keeps_the_place() {
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        let beside = Arrangement::Beside;
        let texts = draw(&ctx, &mut shell, &mut desk, beside, Vec::new());
        let tab = texts.iter().find(|(t, _)| t == Screen::Patch.name());
        let at = tab.map(|(_, at)| *at).expect("패치 읽기 탭");
        let texts = draw(&ctx, &mut shell, &mut desk, beside, click(at));
        assert!(has(&texts, Screen::Patch.question()), "{texts:?}");

        shell.open_tool("patcher");
        desk.state.map_path = "100000000.img".into();
        draw(
            &ctx,
            &mut shell,
            &mut desk,
            Arrangement::Classic,
            Vec::new(),
        );
        let texts = draw(&ctx, &mut shell, &mut desk, beside, Vec::new());
        assert!(has(&texts, "패치 파일 적용하기"), "{texts:?}");
        assert_eq!(desk.state.map_path, "100000000.img");
    }
    /// 화면을 그려 가며 `done` 이 참이 될 때까지 기다린다(읽는 일은 뒤 스레드가 한다).
    fn draw_until(
        ctx: &egui::Context,
        shell: &mut Shell,
        desk: &mut Desk,
        done: impl Fn(&mut Shell, &Desk, &[(String, egui::Pos2)]) -> bool,
    ) -> Vec<(String, egui::Pos2)> {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            async_io::poll_load_result(&mut desk.state, ctx);
            async_io::poll_map_images(&mut desk.state, ctx);
            let texts = draw(ctx, shell, desk, Arrangement::Beside, Vec::new());
            if done(shell, desk, &texts) {
                return texts;
            }
            assert!(std::time::Instant::now() < end, "{texts:?}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn at(texts: &[(String, egui::Pos2)], text: &str) -> egui::Pos2 {
        let found = texts.iter().find(|(t, _)| t == text);
        found.unwrap_or_else(|| panic!("{text}: {texts:?}")).1
    }

    /// 찾는 중에 Enter 를 누르면 앞서 찾은 것이 아니라 지금 찾는 말의 것을 연다.
    #[test]
    fn enter_waits_for_the_words_on_screen() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        shell.library.set_root(&desk.state.ops, Some(root));
        shell.library.query = "풀잎".into();
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            !s.library.hits.is_empty()
        });
        shell.library.query = "노을".into();
        shell.enter = true;
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            s.look.subject.is_some()
        });
        assert_eq!(shell.look.subject.unwrap().name, "노을 젤리");
        assert!(!shell.enter);
    }

    /// 데이터 폴더를 바꾸면 앞 폴더에서 고른 것을 남기지 않는다.
    #[test]
    fn a_new_folder_forgets_what_was_picked_in_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        for root in [&a, &b] {
            std::fs::create_dir_all(root.join("String")).unwrap();
        }
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        let (mut prefs, _) = Prefs::load(Some(dir.path().join("gui.json")));
        prefs.set_data_root(&a).unwrap();
        shell.settle(&ctx, &mut desk, &prefs);
        let mob = crate::library::nameless(crate::kinds::find("mob").unwrap(), 1);
        shell.look_at(Some(mob));
        shell.remember();
        shell.settle(&ctx, &mut desk, &prefs);
        assert_eq!(shell.past.len(), 1);
        prefs.set_data_root(&b).unwrap();
        shell.settle(&ctx, &mut desk, &prefs);
        assert!(shell.past.is_empty() && shell.look.subject.is_none());
    }

    /// 이름으로 찾아 고르고, 나오는 맵으로 넘어갔다가 돌아와, 원본 마디까지 간다.
    #[test]
    fn a_search_leads_to_the_page_and_the_raw_node() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        // 파일을 하나 열면 그 파일이 든 데이터 폴더를 도감이 쓴다.
        let map = root.join("Map/Map/Map1/Map1_000.wz");
        async_io::open_file_dialog_with_path(&mut desk.state, map);
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            s.library.root().is_some()
        });

        shell.library.query = "풀잎 젤리".into();
        let texts = draw_until(&ctx, &mut shell, &mut desk, |s, _, t| {
            s.library.hits.len() == 1 && has(t, "몬스터 · 100100")
        });
        let hit = at(&texts, "몬스터 · 100100");
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, click(hit));
        let mob = shell.look.subject.clone().unwrap();
        assert_eq!(mob.key(), ("mob", 100_100));
        draw_until(&ctx, &mut shell, &mut desk, |_, _, t| has(t, "레벨"));

        let links = shell.library.page(&mob).links.clone();
        shell.travel(&mut desk, Go::Subject(links[0].subjects[0].clone()));
        draw_until(&ctx, &mut shell, &mut desk, |_, _, t| has(t, "젤리 들판"));
        assert!(shell.can_go_back());
        shell.travel(&mut desk, Go::Back);
        assert_eq!(shell.look.subject.as_ref(), Some(&mob));
        assert_eq!(
            shell.recent(5).first(),
            None,
            "되돌아가면 지나온 것에서 뺀다"
        );

        shell.travel(&mut desk, Go::Screen(Screen::Bench));
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            s.reveal.is_none() && !s.library.locating && s.library.located.is_none()
        });
        assert_eq!(shell.side, Screen::Bench);
        assert_eq!(desk.state.selected.as_deref(), Some("/0100100.img"));
        assert!(desk
            .state
            .archive_path
            .as_deref()
            .unwrap()
            .ends_with("Mob/Mob_000.wz"));

        // 고른 마디는 그림과 읽을 수 있는 값으로 나오고, 파일 안 자리는 펼쳐야 나온다.
        let texts = draw_until(&ctx, &mut shell, &mut desk, |_, _, t| has(t, "걷기"));
        assert!(has(&texts, "GIF로 저장"), "{texts:?}");
        assert!(!texts.iter().any(|(t, _)| t.starts_with("data_len")));
        desk.state.select_path("/0100100.img/info".to_owned());
        draw_until(&ctx, &mut shell, &mut desk, |_, _, t| has(t, "maxHP"));
    }

    /// 이름이 같은 이미지가 여럿이면 트리에서 고른 것이 아닌 그림을 보이지 않는다.
    #[test]
    fn the_bench_does_not_show_another_image_of_the_same_name() {
        let image = |level| {
            let mut b = corpus_builder::WzBuilder::new();
            let marker = b.root_property_begin();
            b.canvas_plain("icon", 2, 2, 2, 0, 1, &[level; 16]);
            b.root_property_end(marker, 1);
            b.into_vec()
        };
        let (a, b) = (image(1), image(2));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Mob_000.wz");
        let bodies: [(&str, &[u8]); 3] = [("1.img", &a), ("2.img", &a), ("2.img", &b)];
        std::fs::write(&file, corpus_builder::pkg1_with_images(&bodies)).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        shell.side = Screen::Bench;
        shell.reveal = Some(((file, "/1.img".to_owned()), false));
        draw_until(&ctx, &mut shell, &mut desk, |s, _, t| {
            s.reveal.is_none() && has(t, "PNG로 저장")
        });
        desk.state.select_path("/2.img".to_owned());
        let texts = draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert!(!has(&texts, "PNG로 저장"), "{texts:?}");
        assert!(texts
            .iter()
            .any(|(t, _)| t.contains("이름이 같은 이미지가 둘 이상")));
    }

    #[test]
    fn a_data_folder_is_found_inside_the_game_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(data_folder(dir.path()), None);
        let root = dir.path().join("Data");
        std::fs::create_dir_all(root.join("String")).unwrap();
        assert_eq!(data_folder(dir.path()), Some(root.clone()));
        assert_eq!(data_folder(&root), Some(root));
    }

    /// 맵 파일을 열지 않아도 고른 맵이 올라오고, 몬스터를 고르면 나오는 맵의 그 자리로 간다.
    #[test]
    fn the_stage_follows_the_picked_thing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        shell.library.set_root(&desk.state.ops, Some(root));
        let pick = |shell: &mut Shell, desk: &mut Desk, kind: &'static str, id| {
            draw_until(&ctx, shell, desk, |s, _, _| {
                s.library.named(kind, id).is_some()
            });
            let subject = shell.library.named(kind, id).cloned().unwrap();
            shell.travel(desk, Go::Subject(subject));
        };
        let map_of = |desk: &Desk| desk.state.current_map.as_ref()?.info.map_id;

        pick(&mut shell, &mut desk, "map", 100_000_000);
        draw_until(&ctx, &mut shell, &mut desk, |_, d, _| {
            map_of(d) == Some(100_000_000) && d.state.map_images_rx.is_none()
        });
        // 나무(150x210, origin 은 아래 가운데)는 배치점의 왼쪽 위에서 시작한다.
        let map = desk.state.current_map.as_ref().unwrap();
        let (x, y) = (map.objects[0].x, map.objects[0].y);
        let trees: Vec<(i32, i32)> = desk
            .state
            .map_layer_images
            .iter()
            .filter(|l| !l.tile)
            .map(|l| (l.x, l.y))
            .collect();
        assert!(trees.contains(&(x - 75, y - 210)), "{trees:?} {x},{y}");

        pick(&mut shell, &mut desk, "mob", 100_100);
        draw_until(&ctx, &mut shell, &mut desk, |_, d, _| {
            map_of(d) == Some(100_000_100) && d.state.map_opening.is_none()
        });
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        let map = desk.state.current_map.as_ref().unwrap();
        let spawns: Vec<f32> = map
            .life
            .iter()
            .filter(|l| l.id.parse() == Ok(100_100))
            .map(|l| l.x as f32)
            .collect();
        assert!(spawns.contains(&desk.state.camera.center.x), "{spawns:?}");

        // 번호가 없는 맵이라도 끌어 둔 자리에 그대로 있다.
        let id = desk.state.current_map.as_mut().unwrap().info.map_id.take();
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        desk.state.camera.center.x += 50.0;
        let dragged = desk.state.camera.center;
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert_eq!(desk.state.camera.center, dragged);
        desk.state.current_map.as_mut().unwrap().info.map_id = id;

        // 작업대가 몬스터 파일을 열어도 무대의 맵은 그대로다.
        shell.travel(&mut desk, Go::Screen(Screen::Bench));
        draw_until(&ctx, &mut shell, &mut desk, |s, d, _| {
            s.reveal.is_none() && d.state.selected.as_deref() == Some("/0100100.img")
        });
        assert_eq!(map_of(&desk), Some(100_000_100));

        // 열지 못한 맵이면 앞 맵을 고른 것처럼 보이지 않는다.
        let missing = crate::library::nameless(crate::kinds::find("map").unwrap(), 999_999_990);
        shell.travel(&mut desk, Go::Subject(missing));
        let texts = draw_until(&ctx, &mut shell, &mut desk, |_, _, t| {
            has(t, "고른 맵을 열지 못했어요")
        });
        assert!(!has(&texts, "젤리 들판"), "{texts:?}");

        // 가려 둔 앞 맵을 다시 고르면 그 맵이 바로 나온다.
        pick(&mut shell, &mut desk, "map", 100_000_100);
        let texts = draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert!(!has(&texts, "고른 맵을 열지 못했어요"), "{texts:?}");
        assert!(has(&texts, "젤리 들판"), "{texts:?}");

        // 그 맵의 원본을 보려고 맵 파일을 열어도 파일의 첫 맵으로 바뀌지 않는다.
        shell.travel(&mut desk, Go::Screen(Screen::Bench));
        draw_until(&ctx, &mut shell, &mut desk, |s, d, _| {
            let selected = d.state.selected.as_deref();
            s.reveal.is_none() && selected == Some("/100000100.img")
        });
        assert!(desk.state.map_opening.is_none());
        assert_eq!(map_of(&desk), Some(100_000_100));

        // 다른 기능으로 맵을 바꾼 뒤 목록에서 같은 맵을 다시 고르면 그 맵으로 돌아온다.
        let root = shell.library.root().unwrap().to_path_buf();
        async_io::open_map(&mut desk.state, root.clone(), 100_000_000);
        draw_until(&ctx, &mut shell, &mut desk, |_, d, _| {
            map_of(d) == Some(100_000_000)
        });
        shell.travel(&mut desk, Go::List);
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert_eq!(map_of(&desk), Some(100_000_000));
        pick(&mut shell, &mut desk, "map", 100_000_100);
        draw_until(&ctx, &mut shell, &mut desk, |_, d, _| {
            map_of(d) == Some(100_000_100)
        });

        // 그림을 보던 중에 다른 기능으로 맵을 올리면 무대에 그 맵이 나온다.
        pick(&mut shell, &mut desk, "item", 2_000_000);
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert!(!shell.stage.shows_map());
        async_io::open_map(&mut desk.state, root, 100_000_000);
        draw_until(&ctx, &mut shell, &mut desk, |s, d, _| {
            map_of(d) == Some(100_000_000) && s.stage.shows_map()
        });
        pick(&mut shell, &mut desk, "map", 100_000_100);
        draw_until(&ctx, &mut shell, &mut desk, |_, d, _| {
            map_of(d) == Some(100_000_100)
        });

        // 다른 데이터 폴더로 바꾸면 같은 번호라도 그 폴더의 것을 다시 올린다.
        let other = dir.path().join("Other/Data");
        corpus_builder::demo::write_data_root(&other, corpus_builder::demo::Edition::Old).unwrap();
        desk.state.archive_path = None;
        shell.library.set_root(&desk.state.ops, Some(other.clone()));
        // 새로 고르기 전에는 무대에 남은 맵을 앞 폴더에서 저장한다.
        let source = stage_drawer::map_source(&mut shell, &desk.state).unwrap();
        assert_eq!(source.file, desk.state.map_root);
        assert_ne!(source.file.as_deref(), shell.library.root());
        assert!(desk
            .state
            .ops
            .call(
                "node.get",
                &serde_json::json!({
                    "root": source.file.unwrap().to_string_lossy(), "path": source.path, "depth": 0,
                })
            )
            .is_ok());
        // 사는 것에도 지금 폴더의 이름과 그림을 붙이지 않는다.
        shell.drawer = true;
        shell.open_tool(tools::MAP);
        draw_until(&ctx, &mut shell, &mut desk, |_, _, t| {
            has(t, "몬스터 100100")
        });
        pick(&mut shell, &mut desk, "map", 100_000_100);
        draw_until(&ctx, &mut shell, &mut desk, |_, d, _| {
            map_of(d) == Some(100_000_100) && d.state.map_root.as_deref() == Some(&*other)
        });
        draw_until(&ctx, &mut shell, &mut desk, |_, _, t| {
            !has(t, "몬스터 100100")
        });
    }

    /// 무대에 그림을 올린 채 데이터 폴더를 바꾸면, 앞 폴더에서 고른 이름이 남지 않는다.
    #[test]
    fn a_picture_leaves_the_stage_with_its_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (root, other) = (dir.path().join("Data"), dir.path().join("Other/Data"));
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        corpus_builder::demo::write_data_root(&other, corpus_builder::demo::Edition::Old).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        let mut prefs = Prefs::default();
        let _ = prefs.set_data_root(&root);
        shell.settle(&ctx, &mut desk, &prefs);
        let kind = crate::kinds::find("item").unwrap();
        let mut picked = crate::library::nameless(kind, 2_000_000);
        picked.name = "앞 폴더의 물약".into();
        shell.travel(&mut desk, Go::Subject(picked));
        let texts = draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert!(has(&texts, "앞 폴더의 물약"), "{texts:?}");
        let _ = prefs.set_data_root(&other);
        shell.settle(&ctx, &mut desk, &prefs);
        assert_eq!(shell.library.root(), Some(&*other));
        let texts = draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert!(!has(&texts, "앞 폴더의 물약"), "{texts:?}");
    }

    /// "올린 것" 칸을 닫아도 무대의 캐릭터는 움직이고, 다 벗기면 다시 나오지 않는다.
    #[test]
    fn the_character_moves_without_the_drawer() {
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        let hat = crate::library::nameless(crate::kinds::find("eqp").unwrap(), 1_000_000);
        stage::put(&mut shell, &mut desk, &hat);
        shell.drawer = false;
        let part = crate::state::AvatarPartData::default();
        desk.state.action_frames = vec![vec![part.clone()], vec![part]];
        desk.state.action_auto_play = true;
        let frames = |shell: &mut Shell, desk: &mut Desk| {
            let mut seen = std::collections::HashSet::new();
            for _ in 0..40 {
                draw(&ctx, shell, desk, Arrangement::Beside, Vec::new());
                seen.insert(desk.state.action_frame);
            }
            seen.len()
        };
        assert_eq!(frames(&mut shell, &mut desk), 2);

        async_io::clear_avatar(&mut desk.state);
        frames(&mut shell, &mut desk);
        assert!(desk.state.avatar_rendered.is_none());
        assert!(desk.state.avatar_loaded_parts.is_empty());
    }
}
