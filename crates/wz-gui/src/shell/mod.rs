//! 화면 방식. 창의 배치를 정하고, 안에 놓이는 것은 모두 같은 [`Desk`] 와 [`TOOLS`] 에서 온다.
//!
//! 방식을 더할 때는 [`Arrangement`] 에 한 줄과 배치 모듈 하나를 더한다. 화면 내용([`parts`])은 다시
//! 만들지 않는다.

mod bench;
mod beside;
mod book;
mod changes;
mod classic;
pub mod menu;
mod offers;
mod parts;
mod path;
mod stage;
mod stage_drawer;
mod tabs;
pub mod theme;

use std::collections::BTreeMap;

pub use menu::Dialogs;

use crate::async_io;
use crate::desk::Desk;
use crate::library::{Key, Library, Located, Subject};
use crate::patch::{Mark, Patch};
use crate::prefs::Prefs;
use crate::tools::{self, Classic, Screen, TOOLS};

/// 화면을 오가는 방식. 옵션 창에서 고른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Arrangement {
    /// 기능을 세로로 늘어놓은 예전 화면.
    Classic,
    /// 찾는 칸 곁에 무대를 늘 둔다.
    #[default]
    Beside,
    /// 고른 것 하나를 네 화면이 번갈아 보여 준다.
    Tabs,
    /// 여는 것마다 오른쪽에 한 장씩 붙는다.
    Path,
}

impl Arrangement {
    pub const ALL: [Self; 4] = [Self::Beside, Self::Tabs, Self::Path, Self::Classic];

    /// 설정 파일에 적는 이름.
    pub fn id(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Beside => "beside",
            Self::Tabs => "tabs",
            Self::Path => "path",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "예전 화면",
            Self::Beside => "무대 곁에 두기",
            Self::Tabs => "탭으로 바꿔 보기",
            Self::Path => "길로 이어 보기",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Classic => "기능이 한 줄로 모두 늘어서 있어요.",
            Self::Beside => "왼쪽에서 찾고, 오른쪽 무대에서 맵을 봐요.",
            Self::Tabs => "고른 것 하나를 화면 전체에서 도감, 무대, 패치, 작업대로 바꿔 가며 봐요.",
            Self::Path => "여는 것마다 오른쪽에 한 장씩 붙어서 지나온 길이 남아요.",
        }
    }
}

/// 내용이 배치에게 부탁하는 이동. 내용은 어디에 나올지 모르고, 배치가 정한다.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    /// 대상을 골라 도감에서 연다.
    Subject(Subject),
    /// 대상을 골라 패치 읽기에서 앞뒤를 본다.
    Change(Subject),
    /// 고른 대상을 그 화면에서 본다.
    Screen(Screen),
    /// 목록으로. 패치 읽기에서는 바뀐 것의 목록이고, 다른 곳에서는 찾은 목록이다.
    List,
    /// 이전에 보던 것으로.
    Back,
    /// 도구([`tools::Tool::id`])를 연다.
    Tool(&'static str),
    /// 길로 이어 볼 때, 누른 장 뒤를 접고 그 장을 마지막으로 삼는다.
    Stay,
}

/// 대상 하나를 보는 자리.
#[derive(Clone, Default)]
pub struct Look {
    pub subject: Option<Subject>,
    /// 보고 있는 움직이는 그림의 가상 경로.
    pub clip: Option<String>,
    /// 작업대에서 보던 파일과 마디.
    spot: Option<Located>,
    /// 무대에 띄우거나 입혔다. 무대를 다시 살릴 때도 그 모습으로 올린다.
    put: bool,
    /// 뒤에 다른 작업대나 무대가 열려 쉬고 있다.
    rested: bool,
    /// 누른 저장. 프레임 끝에 대화상자를 연다.
    save: Option<(&'static offers::Save, offers::Source)>,
}

/// 고를 수 있는 데이터 폴더.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Folder {
    /// 지금 쓰는 것.
    Now,
    /// 패치하기 전의 것.
    Before,
}

/// 지나온 자리 하나. 길로 이어 볼 때는 펼쳐 둔 장이다.
struct Card {
    look: Look,
    side: Screen,
    /// 그 화면에 열어 둔 도구.
    tool: Option<&'static str>,
}

/// 기억하는 지나온 대상 수.
const PAST_KEPT: usize = 50;

/// 새 화면들이 함께 쓰는 자리. 배치를 바꿔도 남는다.
pub struct Shell {
    /// 입힌 모양. 방식이 바뀔 때만 다시 입힌다.
    themed: Option<bool>,
    /// 지금 보는 화면. 무대가 늘 곁에 있는 방식에서는 찾는 칸에 보이는 화면이다.
    side: Screen,
    /// 무대가 늘 곁에 있는지. 아니면 무대도 [`Self::side`] 로 오간다.
    staged: bool,
    /// 화면마다 열어 둔 도구([`tools::Tool::id`]).
    open: BTreeMap<Screen, &'static str>,
    /// 무대의 "올린 것" 칸을 펼쳤는지.
    drawer: bool,
    library: Library,
    patch: Patch,
    /// 패치 읽기에서 거르는 바뀐 모양.
    mark: Option<Mark>,
    stage: stage::Stage,
    /// 지금 보는 대상. 화면 넷이 함께 쓴다.
    look: Look,
    /// 작업대에서 보고 있는 움직이는 그림의 경로.
    raw_clip: Option<String>,
    /// 지나온 자리. 지금 자리는 들어 있지 않다.
    past: Vec<Card>,
    /// 지나온 자리가 모두 펼쳐져 있는지(길로 이어 보기).
    trail: bool,
    /// 장이 붙었다. 다음에 그릴 때 새 장이 보이게 민다.
    grown: bool,
    /// 이번 프레임에 내용이 부탁한 이동.
    go: Option<Go>,
    /// 찾는 칸에서 Enter 를 눌렀다. 결과가 오면 맨 위 것을 연다.
    enter: bool,
    /// 작업대에서 원본 마디를 찾아 준 대상.
    benched: Option<Key>,
    /// 그 원본 마디를 찾지 못했다. 작업대를 다시 누르면 다시 찾는다.
    unfound: bool,
    /// 그 원본 마디가 든 파일. 닫았으면 작업대를 다시 누를 때 다시 연다.
    bench_file: Option<std::path::PathBuf>,
    /// 원본 마디를 보이려고 여는 중인 파일과, 열기를 시작했는지.
    reveal: Option<(Located, bool)>,
    /// 프레임 끝에 고르는 대화상자를 열 데이터 폴더.
    pick: Option<Folder>,
    /// 저장할 이름과 내용.
    ready: Option<(&'static str, Vec<u8>)>,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            themed: None,
            side: Screen::Book,
            staged: true,
            open: BTreeMap::new(),
            drawer: false,
            library: Library::default(),
            patch: Patch::default(),
            mark: None,
            stage: stage::Stage::default(),
            look: Look::default(),
            raw_clip: None,
            past: Vec::new(),
            trail: false,
            grown: false,
            go: None,
            enter: false,
            benched: None,
            unfound: false,
            bench_file: None,
            reveal: None,
            pick: None,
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
        if tool.screen == Screen::Stage {
            self.drawer = true;
        }
        let stays = tool.screen == Screen::Program || (tool.screen == Screen::Stage && self.staged);
        if !stays {
            self.face(tool.screen);
        }
        self.open.insert(tool.screen, tool.id);
    }

    /// 같은 대상을 다른 화면에서 본다. 길로 이어 볼 때는 새 장이 붙는다.
    fn face(&mut self, screen: Screen) {
        if self.trail && self.side != screen {
            let look = Look {
                save: None,
                ..self.look.clone()
            };
            let tool = self.open.get(&self.side).copied();
            self.keep(Card {
                look,
                side: self.side,
                tool,
            });
        }
        self.side = screen;
    }

    fn keep(&mut self, card: Card) {
        self.grown = true;
        self.past.push(card);
        if self.past.len() > PAST_KEPT {
            self.past.remove(0);
        }
    }

    /// 지금 자리를 떼어 낸다.
    fn lift(&mut self) -> Card {
        Card {
            look: std::mem::take(&mut self.look),
            side: self.side,
            tool: self.open.remove(&self.side),
        }
    }

    /// 떼어 둔 자리를 지금 자리로 삼는다.
    fn lay(&mut self, card: Card) {
        self.look = card.look;
        self.side = card.side;
        match card.tool {
            Some(tool) => self.open.insert(card.side, tool),
            None => self.open.remove(&card.side),
        };
    }

    /// 방식에 맞게 무대의 자리와, 지나온 자리를 펼쳐 둘지를 정한다.
    fn stand(&mut self, staged: bool, trail: bool) {
        self.staged = staged;
        self.grown |= trail && !self.trail;
        self.trail = trail;
        if staged && self.side == Screen::Stage {
            self.side = Screen::Book;
        }
    }

    fn open_in(&self, screen: Screen) -> Option<&'static tools::Tool> {
        self.open.get(&screen).and_then(|id| tools::find(id))
    }

    /// 이미 만든 파일 내용을 프레임 끝에 저장 대화상자로 저장한다.
    fn save_ready(&mut self, name: &'static str, bytes: Vec<u8>) {
        self.ready = Some((name, bytes));
    }

    fn can_go_back(&self) -> bool {
        !self.past.is_empty()
    }

    /// 방금 본 대상. 겹치지 않게, 새것부터.
    fn recent(&self, count: usize) -> Vec<Subject> {
        let mut out: Vec<Subject> = Vec::new();
        for subject in self
            .past
            .iter()
            .rev()
            .filter_map(|c| c.look.subject.as_ref())
        {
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

    /// 지금 보는 것을 지나온 것에 넣고 `subject` 를 `screen` 에서 본다.
    fn turn(&mut self, subject: Option<Subject>, screen: Screen) {
        let moved = self.look.subject != subject;
        if moved || (self.trail && self.side != screen) {
            let mut card = self.lift();
            if !self.trail && card.side == Screen::Book {
                card.tool = None;
            }
            let same = self.past.last().is_some_and(|last| {
                last.look.subject == card.look.subject && last.side == card.side
            });
            if self.trail || !same {
                self.keep(card);
            }
            self.look_at(subject);
        }
        self.arrive(screen);
    }

    /// 목록으로. 펼쳐 둔 길에 그 목록이 있으면 거기까지 접고, 없으면 새 장을 붙인다.
    fn list(&mut self, screen: Screen) {
        if !self.trail {
            self.turn(None, screen);
            return;
        }
        let list = |card: &Card| card.look.subject.is_none() && card.side == screen;
        match self.past.iter().rposition(list) {
            Some(at) => self.past.truncate(at),
            None if self.look.subject.is_none() && self.side == screen => {}
            None => {
                let card = self.lift();
                self.keep(card);
            }
        }
        self.look_at(None);
        self.arrive(screen);
    }

    fn arrive(&mut self, screen: Screen) {
        self.close_tool(screen);
        self.side = screen;
    }

    /// 화면 이름을 눌러 바꾼다. 작업대에서 아직 이 대상의 원본 마디를 찾은 적이 없으면 찾는다.
    ///
    /// 무대는 고른 것을 보기만 한다. 입히거나 맵에 띄우는 것은 캐릭터와 맵을 바꾸므로 "이어서"에서 골라야
    /// 한다([`stage::put`]).
    fn switch(&mut self, desk: &mut Desk, screen: Screen) {
        let picked = self.look.subject.as_ref().map(Subject::key);
        // 여는 중이면 아직 닫힌 것이 아니다.
        let file = self.bench_file.as_deref().filter(|_| self.reveal.is_none());
        let closed = file.is_some_and(|file| !desk.state.is_open(file));
        let stale = picked != self.benched || self.unfound || closed;
        if screen == Screen::Bench && picked.is_some() && stale {
            self.travel(desk, Go::Screen(Screen::Bench));
        } else {
            self.side = screen;
        }
    }

    /// 트리는 하나뿐이다. 다시 살아난 작업대는 보던 마디로 돌아가고, 살아 있는 작업대는 보는 마디를
    /// 적어 둔다.
    fn sync_bench(&mut self, state: &crate::state::AppState) {
        if std::mem::take(&mut self.look.rested) {
            if let Some(spot) = self.look.spot.clone() {
                self.benched = self.look.subject.as_ref().map(Subject::key);
                // 앞서 묻던 자리가 늦게 와도 그 장에서 보던 마디를 덮지 않는다.
                self.library.stop_locating();
                self.reveal = Some((spot, false));
                return;
            }
        }
        let busy = self.library.locating || self.library.located.is_some();
        if !busy && self.reveal.is_none() && !state.loading {
            let spot = state.archive_path.clone().zip(state.selected.clone());
            self.look.spot = spot;
        }
        if let Some(subject) = &self.look.subject {
            if self.benched != Some(subject.key()) {
                self.library.locate(subject);
                self.benched = Some(subject.key());
            }
        }
    }

    /// 무대도 하나뿐이다. 다시 살아난 무대는 그 장에서 올렸던 모습으로 돌아간다.
    fn sync_stage(&mut self, desk: &mut Desk) {
        if self.side != Screen::Stage || !std::mem::take(&mut self.look.rested) {
            return;
        }
        self.stage.again();
        let Some(subject) = self.look.subject.clone().filter(|_| self.look.put) else {
            return;
        };
        // 다시 올리면서 여는 도구가, 그 장에 열어 둔 도구를 바꾸지 않게 한다.
        let (tool, drawer) = (self.open.get(&Screen::Stage).copied(), self.drawer);
        stage::put(self, desk, &subject);
        self.drawer = drawer;
        match tool {
            Some(tool) => self.open.insert(Screen::Stage, tool),
            None => self.open.remove(&Screen::Stage),
        };
    }

    /// 내용이 부탁한 이동을 한다.
    fn travel(&mut self, desk: &mut Desk, go: Go) {
        // 기다리는 동안 다른 것을 골랐으면 Enter 는 잊는다.
        self.enter &= go == Go::List;
        match go {
            Go::Subject(subject) => self.turn(Some(subject), Screen::Book),
            Go::Change(subject) => self.turn(Some(subject), Screen::Patch),
            Go::List => {
                let screen = match self.side {
                    Screen::Patch => Screen::Patch,
                    _ => Screen::Book,
                };
                self.list(screen);
            }
            Go::Back => {
                if let Some(card) = self.past.pop() {
                    self.lay(card);
                    // 작업대로 돌아왔는데 그사이 다른 것을 보았으면 원본 마디를 다시 찾는다. 길에서는 그 장이
                    // 보던 마디로 돌아간다([`Self::sync_bench`]).
                    if !self.trail {
                        self.switch(desk, self.side);
                    }
                    // 무대는 하나뿐이라 그사이 다른 것을 보고 있었을 수 있다.
                    self.look.rested |= self.side == Screen::Stage;
                    self.sync_stage(desk);
                }
            }
            Go::Tool(id) => self.open_tool(id),
            Go::Stay => {
                self.stage.again();
                if let Some(subject) = self.look.subject.as_ref() {
                    if self.side == Screen::Bench {
                        self.library.locate(subject);
                    }
                }
            }
            Go::Screen(screen) => {
                // 새로 붙는 무대가 앞 무대에서 열어 둔 도구를 물려받지 않게 한다.
                if self.trail && screen == Screen::Stage && self.side != Screen::Stage {
                    self.close_tool(Screen::Stage);
                }
                if let Some(subject) = self.look.subject.clone() {
                    match screen {
                        Screen::Bench => {
                            self.library.locate(&subject);
                            self.benched = Some(subject.key());
                            self.bench_file = None;
                            self.close_tool(Screen::Bench);
                        }
                        Screen::Stage => stage::put(self, desk, &subject),
                        Screen::Book | Screen::Patch | Screen::Program => {}
                    }
                }
                match screen {
                    Screen::Program => {}
                    // 무대는 방금 연 도구를 닫지 않는다.
                    Screen::Stage if self.staged => {}
                    Screen::Stage => self.face(Screen::Stage),
                    side => {
                        self.face(side);
                        self.close_tool(side);
                    }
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
            self.benched = None;
            self.look_at(None);
        }
        self.library.poll(ctx);
        let old = prefs
            .old_root()
            .or_else(|| self.patch.old.root().map(std::path::Path::to_path_buf))
            // 프레임마다 보므로 팩은 열지 않는다. 고를 때 이미 [`data_folder`] 가 확인했다.
            .filter(|dir| {
                ["String", "String.wz", "Packs"]
                    .iter()
                    .any(|n| dir.join(n).exists())
            });
        self.patch.old.set_root(&state.ops, old);
        self.patch.settle(self.library.root());
        self.patch.poll(ctx);
        match self.library.located.take() {
            Some(Ok(at)) => {
                self.bench_file = Some(at.0.clone());
                self.reveal = Some((at, false));
                self.unfound = false;
            }
            Some(Err(why)) => {
                state.status = why;
                self.unfound = true;
            }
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
        if let Some(folder) = self.pick.take() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                if let Err(why) = self.set_folder(prefs, folder, &dir) {
                    desk.state.status = why;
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

    /// 고른 폴더를 설정에 적는다.
    fn set_folder(
        &mut self,
        prefs: &mut Prefs,
        folder: Folder,
        dir: &std::path::Path,
    ) -> Result<(), String> {
        let root = data_folder(dir).ok_or_else(|| {
            let dir = dir.display();
            format!("이 폴더에서 이름표(String)를 찾지 못했어요: {dir}")
        })?;
        match folder {
            Folder::Now => {
                prefs.set_data_root(&root)?;
                // 환경 변수가 고른 폴더를 이긴다. 바뀌지 않는 까닭을 알린다.
                match async_io::data_root_from_env() {
                    Some(_) => {
                        Err("기억했어요. 지금은 환경 변수 WZ_DATA_ROOT의 폴더를 써요.".into())
                    }
                    None => Ok(()),
                }
            }
            Folder::Before if self.library.root() == Some(&root) => {
                Err("지금 쓰는 폴더예요. 패치하기 전에 복사해 둔 폴더를 골라 주세요.".into())
            }
            Folder::Before => prefs.set_old_root(&root),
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
            Arrangement::Tabs => tabs::show(ui, self, desk, dialogs),
            Arrangement::Path => path::show(ui, self, desk, dialogs),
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

    /// 파일을 열라는 안내는 파일에서 시작하는 예전 화면에 한 번만(트리 칸) 나오고, 알릴 말은 어디에나 나온다.
    #[test]
    fn only_the_old_screen_asks_for_a_file() {
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        assert_eq!(desk.state.status, "", "안내는 상태 글이 아니다");
        for arrangement in Arrangement::ALL {
            let mut show = |status: &str| {
                desk.state.status = status.into();
                let texts = draw(&ctx, &mut shell, &mut desk, arrangement, Vec::new());
                let asks = texts.iter().filter(|(t, _)| t.contains("열어 주세요"));
                (asks.count(), has(&texts, "닫힘"))
            };
            let asks = usize::from(arrangement == Arrangement::Classic);
            assert_eq!(show(""), (asks, false), "{arrangement:?}");
            assert_eq!(show("닫힘"), (asks, true), "{arrangement:?}");
        }
        // Unity 폴더를 열었으면 볼 것이 이미 있다.
        desk.state.open_unity_tree("Classic".into());
        let classic = Arrangement::Classic;
        let texts = draw(&ctx, &mut shell, &mut desk, classic, Vec::new());
        let asks = texts.iter().filter(|(t, _)| t.contains("열어 주세요"));
        assert_eq!(asks.count(), 0, "{texts:?}");
    }

    /// 화면을 그려 가며 `done` 이 참이 될 때까지 기다린다(읽는 일은 뒤 스레드가 한다).
    fn draw_until(
        ctx: &egui::Context,
        shell: &mut Shell,
        desk: &mut Desk,
        done: impl Fn(&mut Shell, &Desk, &[(String, egui::Pos2)]) -> bool,
    ) -> Vec<(String, egui::Pos2)> {
        draw_in(ctx, shell, desk, Arrangement::Beside, done)
    }

    fn draw_in(
        ctx: &egui::Context,
        shell: &mut Shell,
        desk: &mut Desk,
        arrangement: Arrangement,
        done: impl Fn(&mut Shell, &Desk, &[(String, egui::Pos2)]) -> bool,
    ) -> Vec<(String, egui::Pos2)> {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            async_io::poll_load_result(&mut desk.state, ctx);
            async_io::poll_map_images(&mut desk.state, ctx);
            let texts = draw(ctx, shell, desk, arrangement, Vec::new());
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
        shell.travel(&mut desk, Go::Subject(mob));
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

    /// 폴더와 그 아래 폴더의 파일.
    fn files_in(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(files_in(&path));
            } else {
                files.push(path);
            }
        }
        files
    }

    /// 두 폴더를 견줘 바뀐 것을 늘어놓고, 고른 것의 앞뒤를 보여 주고, 도감과 오간다.
    #[test]
    fn a_patch_is_read_side_by_side() {
        use corpus_builder::demo::{write_data_root, Edition};
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("Data"));
        write_data_root(&old, Edition::Old).unwrap();
        write_data_root(&new, Edition::New).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        let now = new.clone();
        shell.library.set_root(&desk.state.ops, Some(new));
        shell.side = Screen::Patch;
        let texts = draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert!(has(&texts, "이전 폴더 고르기"), "{texts:?}");

        shell.patch.old.set_root(&desk.state.ops, Some(old));
        let texts = draw_until(&ctx, &mut shell, &mut desk, |s, _, t| {
            s.patch.reading.is_none() && has(t, "노을 젤리")
        });
        assert!(has(&texts, "새로 생김 · 몬스터"), "{texts:?}");

        shell.library.query = "풀잎".into();
        let texts = draw_until(&ctx, &mut shell, &mut desk, |_, _, t| !has(t, "노을 젤리"));
        let row = at(&texts, "바뀜 · 몬스터");
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, click(row));
        let texts = draw_until(&ctx, &mut shell, &mut desk, |_, _, t| {
            has(t, "40") && has(t, "48")
        });
        assert!(has(&texts, "이전") && has(&texts, "지금"), "{texts:?}");
        let x = |text: &str| at(&texts, text).x;
        assert!(x("40") < x("48") && x("이전") < x("지금"), "{texts:?}");

        // 같은 대상을 도감에서 읽고, 도감에서도 바뀐 것을 안다.
        let mob = shell.look.subject.clone().unwrap();
        shell.travel(&mut desk, Go::Screen(Screen::Book));
        draw_until(&ctx, &mut shell, &mut desk, |_, _, t| {
            t.iter().any(|(t, _)| t.contains("이번에 뭐가 바뀌었지?"))
        });
        assert_eq!(shell.look.subject.as_ref(), Some(&mob));
        shell.travel(&mut desk, Go::Screen(Screen::Patch));
        shell.travel(&mut desk, Go::Back);
        assert_eq!((shell.side, &shell.look.subject), (Screen::Patch, &None));

        // 지금 폴더의 파일이 바뀐 뒤 다시 견주면 값도 그 파일의 것이다. Windows 는 읽고 있는 파일을 덮어쓰지
        // 못하게 하므로, 패치하는 프로그램처럼 옛 파일을 옆으로 옮기고 새로 쓴다.
        let aside = dir.path().join("aside");
        std::fs::create_dir(&aside).unwrap();
        for (i, file) in files_in(&now).into_iter().enumerate() {
            std::fs::rename(file, aside.join(i.to_string())).unwrap();
        }
        std::fs::remove_dir_all(&now).unwrap();
        write_data_root(&now, Edition::Old).unwrap();
        shell.patch.again(&mut shell.library);
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            s.patch.reading.is_none() && s.patch.rows.is_empty()
        });
        shell.library.page(&mob);
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            let page = s.library.page(&mob);
            !page.loading && page.detail.facts.iter().any(|(_, value)| value == "40")
        });
    }

    /// 파일을 옮긴 몬스터는 경로가 달라도 같은 움직임을 나란히 보인다. 지금 폴더를 바꾸면 앞에서
    /// 견준 결과는 남지 않는다.
    #[test]
    fn a_moved_thing_keeps_its_motion_and_its_mark_leaves_with_the_folder() {
        use corpus_builder::demo::{write_data_root, Edition};
        let dir = tempfile::tempdir().unwrap();
        let root = |name: &str| dir.path().join(name).join("Data");
        let (old, new, other) = (root("old"), root("new"), root("other"));
        write_data_root(&old, Edition::Old).unwrap();
        write_data_root(&new, Edition::New).unwrap();
        write_data_root(&other, Edition::New).unwrap();
        let moved = new.join("Mob/Moved");
        std::fs::create_dir(&moved).unwrap();
        std::fs::rename(new.join("Mob/Mob_000.wz"), moved.join("Moved_000.wz")).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        shell.library.set_root(&desk.state.ops, Some(new));
        shell.patch.old.set_root(&desk.state.ops, Some(old));
        shell.side = Screen::Patch;
        let key = ("mob", 100_100);
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            s.patch.find(key).is_some()
        });
        let row = shell.patch.find(key).unwrap().clone();
        assert_ne!(row.change.was, row.change.path);
        shell.travel(&mut desk, Go::Change(row.subject.clone()));
        let was = Subject {
            at: Some(row.change.was.clone()),
            ..row.subject.clone()
        };
        let texts = draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            let moves = |page: &crate::library::Page| !page.loading && !page.clips.is_empty();
            moves(s.library.page(&row.subject)) && moves(s.patch.old.page(&was))
        });
        assert!(!has(&texts, "이 움직임은 없어요"), "{texts:?}");

        // 도감이 자리를 모르고 먼저 읽다 실패했어도, 자리를 알면 다시 읽어 그림을 보인다.
        use crate::library::ArtState;
        let mut library = Library::default();
        library.set_root(&desk.state.ops, shell.library.root().map(Into::into));
        let lost = Subject {
            at: None,
            full_path: String::new(),
            ..row.subject.clone()
        };
        let mut read = |subject: &Subject| {
            for _ in 0..2000 {
                library.poll(&ctx);
                let drawn = !matches!(library.still(subject), ArtState::Loading);
                if drawn && !library.page(subject).loading {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let drawn = matches!(library.still(subject), ArtState::Ready(_));
            (drawn, library.page(subject).error.is_none())
        };
        assert_eq!(read(&lost), (false, false));
        assert_eq!(read(&row.subject), (true, true));

        shell.travel(&mut desk, Go::Screen(Screen::Book));
        shell.library.set_root(&desk.state.ops, Some(other));
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert!(shell.patch.find(key).is_none());
    }

    #[test]
    fn the_folder_in_use_is_not_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        let (now, before) = (dir.path().join("Data"), dir.path().join("old"));
        std::fs::create_dir_all(now.join("String")).unwrap();
        std::fs::create_dir_all(before.join("String")).unwrap();
        let (mut shell, desk) = (Shell::default(), Desk::default());
        shell.library.set_root(&desk.state.ops, Some(now.clone()));
        let (mut prefs, _) = Prefs::load(Some(dir.path().join("gui.json")));
        assert!(shell.set_folder(&mut prefs, Folder::Before, &now).is_err());
        assert_eq!(prefs.old_root(), None);
        shell
            .set_folder(&mut prefs, Folder::Before, &before)
            .unwrap();
        assert_eq!(prefs.old_root(), Some(before));
    }

    /// 탭마다 같은 대상을 보고, 방식을 바꿔도 보던 대상이 남는다.
    #[test]
    fn every_tab_shows_the_same_thing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        shell.library.set_root(&desk.state.ops, Some(root));
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            s.library.named("mob", 100_100).is_some()
        });
        let mob = shell.library.named("mob", 100_100).cloned().unwrap();
        shell.travel(&mut desk, Go::Subject(mob.clone()));

        let tabs = Arrangement::Tabs;
        // 탭마다 그 화면에만 나오는 글.
        for (tab, own) in [
            (Screen::Stage, "올린 것"),
            (Screen::Patch, "이전 폴더 고르기"),
            (Screen::Bench, "0100100.img"),
            (Screen::Book, "물리공격력"),
        ] {
            let texts = draw(&ctx, &mut shell, &mut desk, tabs, Vec::new());
            assert!(has(&texts, "풀잎 젤리"), "{texts:?}");
            assert!(!has(&texts, own), "{tab:?}: {texts:?}");
            let name = texts.iter().find(|(t, _)| t.starts_with(tab.name()));
            let at = name.unwrap_or_else(|| panic!("{tab:?}: {texts:?}")).1;
            draw(&ctx, &mut shell, &mut desk, tabs, click(at));
            assert_eq!(shell.side, tab);
            draw_in(&ctx, &mut shell, &mut desk, tabs, |_, _, t| has(t, own));
        }

        // 무대에서 다른 것을 골랐다가 돌아오면 무대로 온다.
        shell.switch(&mut desk, Screen::Stage);
        shell.travel(
            &mut desk,
            Go::Subject(crate::library::nameless(mob.kind, 100_101)),
        );
        shell.travel(&mut desk, Go::Back);
        assert_eq!(
            (shell.side, &shell.look.subject),
            (Screen::Stage, &Some(mob.clone()))
        );

        // 이어서 띄운 이펙트는 무대가 그 대상을 처음 보아도 그림으로 바뀌지 않는다.
        let skill = crate::library::nameless(crate::kinds::find("skill").unwrap(), 1_001_005);
        shell.travel(&mut desk, Go::Subject(skill));
        shell.travel(&mut desk, Go::Screen(Screen::Stage));
        draw(&ctx, &mut shell, &mut desk, tabs, Vec::new());
        assert!(shell.stage.shows_map());
        // 원본 마디가 든 파일을 닫았으면 작업대가 다시 열고, 열려 있으면 보던 마디를 그대로 둔다.
        shell.travel(&mut desk, Go::Subject(mob.clone()));
        shell.switch(&mut desk, Screen::Bench);
        draw_in(&ctx, &mut shell, &mut desk, tabs, |s, d, _| {
            !s.library.locating
                && s.reveal.is_none()
                && d.state.selected.as_deref() == Some("/0100100.img")
        });
        for closes in [false, true] {
            if closes {
                desk.state.close_all();
            }
            shell.switch(&mut desk, Screen::Book);
            shell.switch(&mut desk, Screen::Bench);
            assert_eq!(shell.library.locating, closes);
        }
        draw_in(&ctx, &mut shell, &mut desk, tabs, |s, d, _| {
            let found = d.state.selected.as_deref() == Some("/0100100.img");
            found && !s.library.locating && s.reveal.is_none()
        });
        // 원본 마디를 찾지 못했으면 작업대를 다시 누를 때 다시 찾는다.
        let lost = Subject {
            full_path: String::new(),
            ..mob.clone()
        };
        shell.look_at(Some(lost));
        shell.benched = None;
        shell.switch(&mut desk, Screen::Bench);
        draw_in(&ctx, &mut shell, &mut desk, tabs, |s, _, _| {
            !s.library.locating
        });
        for asks in [true, false] {
            assert!(shell.unfound || !asks);
            shell.unfound = asks;
            shell.switch(&mut desk, Screen::Bench);
            assert_eq!(std::mem::take(&mut shell.library.locating), asks);
        }
        shell.unfound = false;
        // 작업대에서 떠났으면 작업대로 돌아온다.
        shell.side = Screen::Bench;
        shell.travel(
            &mut desk,
            Go::Subject(crate::library::nameless(mob.kind, 100_101)),
        );
        shell.library.locating = false;
        shell.benched = Some(("mob", 100_101));
        shell.travel(&mut desk, Go::Back);
        assert_eq!(shell.side, Screen::Bench);
        assert!(shell.library.locating && shell.benched == Some(mob.key()));
        shell.travel(&mut desk, Go::Subject(mob.clone()));

        // 이어서 무대로 가면 무대 탭이 열리고, 곁에 두는 방식으로 바꾸면 찾는 칸이 도감이 된다.
        shell.travel(&mut desk, Go::Screen(Screen::Stage));
        assert_eq!(shell.side, Screen::Stage);
        draw(&ctx, &mut shell, &mut desk, Arrangement::Beside, Vec::new());
        assert_eq!((shell.side, shell.look.subject), (Screen::Book, Some(mob)));
    }

    /// 여는 것마다 장이 붙고, 앞 장에서 다시 고르면 그 뒤를 접고 이어 간다.
    #[test]
    fn the_path_grows_and_folds() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        let ctx = egui::Context::default();
        let (mut shell, mut desk) = (Shell::default(), Desk::default());
        shell.library.set_root(&desk.state.ops, Some(root));
        let path = Arrangement::Path;
        let sides = |shell: &Shell| -> Vec<Screen> {
            let past = shell.past.iter().map(|card| card.side);
            past.chain([shell.side]).collect()
        };
        shell.library.query = "젤리".into();
        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            !s.library.hits.is_empty()
        });
        let texts = draw(&ctx, &mut shell, &mut desk, path, Vec::new());
        assert!(has(&texts, "풀잎 젤리"), "{texts:?}");
        assert_eq!(sides(&shell), [Screen::Book]);

        draw_until(&ctx, &mut shell, &mut desk, |s, _, _| {
            s.library.named("mob", 100_100).is_some() && s.library.named("mob", 100_101).is_some()
        });
        let mob = shell.library.named("mob", 100_100).cloned().unwrap();
        let other = shell.library.named("mob", 100_101).cloned().unwrap();
        draw(&ctx, &mut shell, &mut desk, path, Vec::new());
        shell.travel(&mut desk, Go::Subject(mob.clone()));
        shell.travel(&mut desk, Go::Screen(Screen::Stage));
        let texts = draw(&ctx, &mut shell, &mut desk, path, Vec::new());
        let bench = click(at(&texts, "+ 작업대"));
        draw(&ctx, &mut shell, &mut desk, path, bench);
        let all = [Screen::Book, Screen::Book, Screen::Stage, Screen::Bench];
        assert_eq!(sides(&shell), all);
        draw(&ctx, &mut shell, &mut desk, path, Vec::new());
        assert_eq!(sides(&shell), all, "그리기만 해서는 장이 바뀌지 않는다");
        assert_eq!(shell.look.subject.as_ref(), Some(&mob));

        // 둘째 장(도감)에서 다른 몬스터를 고른 것처럼.
        shell.past.truncate(2);
        let card = shell.past.pop().unwrap();
        shell.lay(card);
        shell.travel(&mut desk, Go::Subject(other.clone()));
        assert_eq!(sides(&shell), [Screen::Book, Screen::Book, Screen::Book]);
        shell.travel(&mut desk, Go::Back);
        assert_eq!(shell.look.subject.as_ref(), Some(&mob));

        // 뒤의 작업대를 접으면 앞의 작업대가 다시 자기 것을 보인다.
        let tree_shows = |file: &'static str| {
            move |_: &mut Shell, d: &Desk, _: &[(String, egui::Pos2)]| {
                d.state.selected.as_deref() == Some(file)
            }
        };
        shell.travel(&mut desk, Go::Screen(Screen::Bench));
        draw_in(
            &ctx,
            &mut shell,
            &mut desk,
            path,
            tree_shows("/0100100.img"),
        );
        desk.state.select_path("/0100100.img/info".to_owned());
        draw(&ctx, &mut shell, &mut desk, path, Vec::new());
        shell.travel(&mut desk, Go::Subject(other.clone()));
        assert_eq!(shell.look.subject.as_ref(), Some(&other));
        shell.travel(&mut desk, Go::Screen(Screen::Bench));
        draw_in(
            &ctx,
            &mut shell,
            &mut desk,
            path,
            tree_shows("/0100101.img"),
        );
        shell.travel(&mut desk, Go::Back);
        shell.travel(&mut desk, Go::Back);
        assert_eq!(shell.side, Screen::Bench);
        draw_in(
            &ctx,
            &mut shell,
            &mut desk,
            path,
            tree_shows("/0100100.img/info"),
        );

        // 앞 작업대의 "여기서 다시 보기"도 같고, 늦게 온 자리 찾기가 그 마디를 덮지 않는다.
        let bench = shell.past.len();
        shell.travel(&mut desk, Go::Subject(other.clone()));
        shell.travel(&mut desk, Go::Screen(Screen::Bench));
        let second = tree_shows("/0100101.img");
        draw_in(&ctx, &mut shell, &mut desk, path, second);
        draw(&ctx, &mut shell, &mut desk, path, Vec::new());
        shell.past.truncate(bench + 1);
        let card = shell.past.pop().unwrap();
        shell.lay(card);
        shell.travel(&mut desk, Go::Stay);
        for _ in 0..50 {
            draw(&ctx, &mut shell, &mut desk, path, Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let shown = desk.state.selected.as_deref();
        assert_eq!(shown, Some("/0100100.img/info"));

        // 새 무대는 앞 무대에서 열어 둔 도구를 물려받지 않는다.
        shell.travel(&mut desk, Go::Screen(Screen::Stage));
        shell.travel(&mut desk, Go::Tool("minimap"));
        assert!(shell.open_in(Screen::Stage).is_some());
        shell.travel(&mut desk, Go::Screen(Screen::Book));
        shell.travel(&mut desk, Go::Screen(Screen::Stage));
        assert!(shell.open_in(Screen::Stage).is_none());
        shell.travel(&mut desk, Go::Back);
        shell.travel(&mut desk, Go::Back);
        assert!(shell.open_in(Screen::Stage).is_some());

        // 입혀 본 무대로 돌아오면 그림이 아니라 입힌 캐릭터가 다시 나온다.
        let hat = crate::library::nameless(crate::kinds::find("eqp").unwrap(), 1_000_000);
        for revisit in [false, true] {
            shell.travel(&mut desk, Go::Subject(hat.clone()));
            shell.travel(&mut desk, Go::Screen(Screen::Stage));
            let worn = shell.past.len();
            shell.travel(&mut desk, Go::Subject(other.clone()));
            shell.travel(&mut desk, Go::Screen(Screen::Stage));
            let texts = draw(&ctx, &mut shell, &mut desk, path, Vec::new());
            assert!(!has(&texts, "캐릭터"), "{texts:?}");
            if revisit {
                // 앞 장의 "여기서 다시 보기".
                shell.past.truncate(worn + 1);
                let card = shell.past.pop().unwrap();
                shell.lay(card);
                shell.travel(&mut desk, Go::Stay);
            } else {
                // 뒤의 무대를 접으면 앞의 무대가 다시 살아난다.
                shell.travel(&mut desk, Go::Back);
            }
            draw_in(&ctx, &mut shell, &mut desk, path, |_, _, t| {
                has(t, "캐릭터")
            });
        }

        // 목록으로 가면 처음 장까지 접는다.
        shell.travel(&mut desk, Go::List);
        assert_eq!(sides(&shell), [Screen::Book]);
        assert_eq!(shell.look.subject, None);

        // 기억하는 장이 꽉 차도 새로 붙인 장이 보이고, 창 밖의 장은 그리지 않는다.
        for _ in 0..PAST_KEPT {
            shell.travel(&mut desk, Go::Subject(mob.clone()));
            shell.travel(&mut desk, Go::Subject(other.clone()));
        }
        assert_eq!(shell.past.len(), PAST_KEPT);
        for _ in 0..40 {
            draw(&ctx, &mut shell, &mut desk, path, Vec::new());
        }
        let texts = draw(&ctx, &mut shell, &mut desk, path, Vec::new());
        let number = |n: usize| has(&texts, &n.to_string());
        assert!(number(PAST_KEPT + 1) && !number(20), "{texts:?}");
    }
}
