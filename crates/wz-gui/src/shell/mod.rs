//! 화면 방식. 창의 배치를 정하고, 안에 놓이는 것은 모두 같은 [`Desk`] 와 [`TOOLS`] 에서 온다.
//!
//! 방식을 더할 때는 [`Arrangement`] 에 한 줄과 배치 모듈 하나를 더한다. 화면 내용([`parts`])은 다시
//! 만들지 않는다.

mod beside;
mod classic;
pub mod menu;
mod parts;
pub mod theme;

use std::collections::BTreeMap;

pub use menu::Dialogs;

use crate::desk::Desk;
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

/// 새 화면들이 함께 쓰는 자리. 배치를 바꿔도 남는다.
#[derive(Debug)]
pub struct Shell {
    /// 입힌 모양. 방식이 바뀔 때만 다시 입힌다.
    themed: Option<bool>,
    /// 찾는 칸에 보이는 화면.
    side: Screen,
    /// 화면마다 열어 둔 도구([`tools::Tool::id`]).
    open: BTreeMap<Screen, &'static str>,
    /// 무대의 "올린 것" 칸을 펼쳤는지.
    drawer: bool,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            themed: None,
            side: Screen::Bench,
            open: BTreeMap::new(),
            drawer: false,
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

    /// 창 안쪽을 그린다. 대화 창(옵션·데몬·정보)은 부르는 쪽이 그린다.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        desk: &mut Desk,
        dialogs: &mut Dialogs,
        arrangement: Arrangement,
    ) {
        let new = arrangement != Arrangement::Classic;
        if self.themed != Some(new) {
            theme::apply(ui.ctx(), new);
            self.themed = Some(new);
        }
        // 메인 트리에서 고른 Unity 마디는 Unity 도구가 보여 준다.
        if new && std::mem::take(&mut desk.unity_show) {
            self.open_tool(tools::UNITY);
        }
        match arrangement {
            Arrangement::Classic => classic::show(ui, desk, dialogs),
            Arrangement::Beside => beside::show(ui, self, desk, dialogs),
        }
    }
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
        let mut out = Vec::new();
        for events in [events, Vec::new()] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, LAPTOP)),
                events,
                ..Default::default()
            };
            let mut full = ctx.run_ui(input, |ui| shell.show(ui, desk, &mut dialogs, arrangement));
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
}
