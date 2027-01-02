//! 도구 표. GUI 의 기능은 모두 여기에 한 줄씩 있다.
//!
//! 예전 화면([`crate::shell::classic`])은 이 표를 위에서부터 늘어놓고, 새 화면은 도구가 속한
//! 화면([`Screen`])에서 연다. 표가 하나라서 한쪽 화면에만 있는 기능이 생기지 않는다. 기능을 더할
//! 때는 여기에 한 줄을 더한다. 메뉴나 탭은 늘리지 않는다.

use crate::desk::Desk;
use crate::panels::{
    avatar_panel, catalog, chara_sim, compare, config, help_tooltip, inspector, lua_console,
    minimap_panel, network, overlay_panel, patcher, query, skill_export, unity_panel, updater,
    viewport, world_archive, worldmap_panel,
};

/// 새 화면 넷. 도구는 이 가운데 하나에 속한다. 어디에도 딸리지 않는 일은 [`Screen::Program`] 이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Screen {
    /// 이게 뭐지?
    Book,
    /// 올려 보면 어떨까?
    Stage,
    /// 뭐가 바뀌었지?
    Patch,
    /// 원본엔 어떻게 있지?
    Bench,
    /// 게임 데이터가 아니라 프로그램에 대한 일. 화면이 아니라 메뉴에서 연다.
    Program,
}

impl Screen {
    pub fn name(self) -> &'static str {
        match self {
            Self::Book => "도감",
            Self::Stage => "무대",
            Self::Patch => "패치 읽기",
            Self::Bench => "작업대",
            Self::Program => "프로그램",
        }
    }

    /// 이 화면이 답하는 물음.
    pub fn question(self) -> &'static str {
        match self {
            Self::Book => "이게 뭐지?",
            Self::Stage => "올려 보면 어떨까?",
            Self::Patch => "뭐가 바뀌었지?",
            Self::Bench => "원본엔 어떻게 있지?",
            Self::Program => "이 프로그램에 대한 일",
        }
    }
}

/// 예전 화면에서의 모습.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classic {
    /// 제목 아래 늘 펼쳐져 있다.
    Open(&'static str),
    /// 접는 제목.
    Folded(&'static str),
}

/// 도구 하나.
pub struct Tool {
    /// 바뀌지 않는 이름. 시험과 저장에 쓴다.
    pub id: &'static str,
    /// 새 화면에서 속한 곳.
    pub screen: Screen,
    /// 새 화면에서 보이는 이름.
    pub name: &'static str,
    /// 무엇을 하는지 한 줄.
    pub about: &'static str,
    pub classic: Classic,
    pub show: fn(&mut egui::Ui, &mut Desk),
}

/// 맵 뷰포트. 무대 자체라서 새 화면에서는 도구 목록이 아니라 무대 가운데에 나온다.
pub const VIEWPORT: &str = "viewport";
/// 트리에서 고른 마디. 작업대가 트리 옆에 늘 보여 준다.
pub const NODE: &str = "node";
/// 지금 맵과 맵 열기. 무대가 비어 있을 때도 연다.
pub const MAP: &str = "map";
/// Classic World 폴더.
pub const UNITY: &str = "unity";

/// 도구 전부. 순서는 예전 화면의 순서다.
pub const TOOLS: &[Tool] = &[
    Tool {
        id: "compare",
        screen: Screen::Patch,
        name: "HTML 보고서 만들기",
        about: "WZ 파일 두 개를 견줘 바뀐 것을 폴더에 저장해요.",
        classic: Classic::Folded("비교 (Easy Compare)"),
        show: |ui, desk| compare::show(ui, &mut desk.compare),
    },
    Tool {
        id: NODE,
        screen: Screen::Bench,
        name: "고른 마디",
        about: "트리에서 고른 마디의 값과 그림을 보고 저장해요.",
        classic: Classic::Open("인스펙터"),
        show: |ui, desk| inspector::show_node(ui, &mut desk.state),
    },
    Tool {
        id: "sound",
        screen: Screen::Stage,
        name: "음악과 소리",
        about: "맵 음악을 듣거나 소리 경로를 재생하고 저장해요.",
        classic: Classic::Open("사운드"),
        show: |ui, desk| inspector::show_sound(ui, &mut desk.state),
    },
    Tool {
        id: MAP,
        screen: Screen::Stage,
        name: "지금 맵",
        about: "올린 맵의 음악과 사는 몬스터를 보고, 그림으로 저장해요.",
        classic: Classic::Open("맵"),
        show: |ui, desk| inspector::show_map(ui, &mut desk.state),
    },
    Tool {
        id: "minimap",
        screen: Screen::Stage,
        name: "미니맵",
        about: "게임 안 미니맵 창 그대로 보고 자리를 옮겨요.",
        classic: Classic::Open("미니맵"),
        show: |ui, desk| minimap_panel::show(ui, &mut desk.state),
    },
    Tool {
        id: "worldmap",
        screen: Screen::Stage,
        name: "월드맵",
        about: "월드맵에서 맵을 찾아가요.",
        classic: Classic::Open("월드맵"),
        show: |ui, desk| worldmap_panel::show(ui, &mut desk.state),
    },
    Tool {
        id: "skill",
        screen: Screen::Stage,
        name: "스킬 이펙트",
        about: "스킬 이펙트 하나를 맵 위에 띄워요.",
        classic: Classic::Open("스킬 미리보기"),
        show: |ui, desk| inspector::show_skill(ui, &mut desk.state),
    },
    Tool {
        id: "strings",
        screen: Screen::Book,
        name: "이름표",
        about: "이름과 설명이 든 String 파일을 읽어요.",
        classic: Classic::Open("StringLinker (툴팁)"),
        show: |ui, desk| inspector::show_strings(ui, &mut desk.state),
    },
    Tool {
        id: "avatar",
        screen: Screen::Stage,
        name: "캐릭터 꾸미기",
        about: "장비 29칸, 염색, 의자와 펫을 입혀 봐요.",
        classic: Classic::Open("아바타"),
        show: |ui, desk| avatar_panel::show(ui, &mut desk.state),
    },
    Tool {
        id: "catalog",
        screen: Screen::Bench,
        name: "표로 보기",
        about: "열어 둔 파일을 종류별 표로 보고 CSV와 그림으로 저장해요.",
        classic: Classic::Open("Catalog (Item/Skill/Character)"),
        show: |ui, desk| catalog::show(ui, &mut desk.state),
    },
    Tool {
        id: "chara_sim",
        screen: Screen::Book,
        name: "장비 능력치 맞춰 보기",
        about: "장비를 착용해 능력치와 세트 효과를 계산해요.",
        classic: Classic::Folded("CharaSim (장비 착용·능력치)"),
        show: |ui, desk| chara_sim::show(ui, &desk.state, &mut desk.chara_sim),
    },
    Tool {
        id: "overlay",
        screen: Screen::Bench,
        name: "움직이는 그림 겹치기",
        about: "그림 여러 층을 겹쳐 GIF나 APNG로 저장해요.",
        classic: Classic::Folded("오버레이 (애니메이션 층 겹치기)"),
        show: |ui, desk| overlay_panel::show(ui, &desk.state, &mut desk.overlay),
    },
    Tool {
        id: "patcher",
        screen: Screen::Patch,
        name: "패치 파일 적용하기",
        about: "패치 파일의 내용을 보고 클라이언트에 적용해요.",
        classic: Classic::Folded("Patcher (패치 생성/적용)"),
        show: |ui, desk| patcher::show(ui, &mut desk.patcher),
    },
    Tool {
        id: "config",
        screen: Screen::Program,
        name: "원본 설정 파일",
        about: "Setting.config 와 보고서 색을 고쳐요.",
        classic: Classic::Folded("Config (Setting.config / FrmCustomCSS)"),
        show: |ui, desk| config::show(ui, &mut desk.config),
    },
    Tool {
        id: "help_tooltip",
        screen: Screen::Book,
        name: "게임 도움말",
        about: "게임 안 도움말 글을 읽어요.",
        classic: Classic::Folded("HelpTooltip (String/ToolTipHelp.img)"),
        show: |ui, desk| help_tooltip::show(ui, &mut desk.help_tooltip),
    },
    Tool {
        id: "query",
        screen: Screen::Bench,
        name: "자세히 찾기",
        about: "마디 이름이나 글을 낱말, 똑같이, 정규식으로 찾아요.",
        classic: Classic::Folded("WzQuery (노드/문자열 검색)"),
        show: |ui, desk| query::show(ui, &mut desk.state, &mut desk.query),
    },
    Tool {
        id: "world_archive",
        screen: Screen::Book,
        name: "세계 기록",
        about: "게임 안 도감과 대사를 읽어요.",
        classic: Classic::Folded("WorldArchive (도감/대사)"),
        show: |ui, desk| world_archive::show(ui, &desk.state, &mut desk.world_archive),
    },
    Tool {
        id: "skill_export",
        screen: Screen::Book,
        name: "스킬 설명창 모두 저장",
        about: "고른 직업의 스킬 설명창을 한꺼번에 저장해요.",
        classic: Classic::Folded("SkillTooltipExport (스킬 툴팁 일괄 내보내기)"),
        show: |ui, desk| skill_export::show(ui, &desk.state, &mut desk.skill_export),
    },
    Tool {
        id: "updater",
        screen: Screen::Program,
        name: "업데이트 계획",
        about: "업데이트가 무엇을 바꿀지 미리 봐요.",
        classic: Classic::Folded("Updater (업데이트 계획)"),
        show: |ui, desk| updater::show(ui, &mut desk.updater),
    },
    Tool {
        id: "network",
        screen: Screen::Program,
        name: "네트워크 시험",
        about: "원본 네트워크 기능을 이 컴퓨터 안에서 시험해요.",
        classic: Classic::Folded("Network (클라이언트/루프백)"),
        show: |ui, desk| network::show(ui, &mut desk.network),
    },
    Tool {
        id: UNITY,
        screen: Screen::Bench,
        name: "클래식 월드 폴더",
        about: "클래식 월드(Unity) 폴더의 그림과 소리를 봐요.",
        classic: Classic::Folded("Unity Classic World (폴더 탐색·그림)"),
        show: |ui, desk| unity_panel::show(ui, &mut desk.unity),
    },
    Tool {
        id: "lua",
        screen: Screen::Bench,
        name: "Lua 스크립트",
        about: "스크립트를 쓰고 돌려요.",
        classic: Classic::Folded("LuaConsole (편집기·실행)"),
        show: |ui, desk| lua_console::show(ui, &mut desk.lua_console),
    },
    Tool {
        id: VIEWPORT,
        screen: Screen::Stage,
        name: "맵",
        about: "맵을 끌어서 둘러봐요.",
        classic: Classic::Open("맵 뷰포트"),
        show: |ui, desk| viewport::show(ui, &mut desk.state),
    },
];

/// `id` 도구.
pub fn find(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

/// `screen` 에서 목록으로 보여 줄 도구. 화면이 늘 보여 주는 것([`VIEWPORT`]·[`NODE`])은 뺀다.
pub fn listed(screen: Screen) -> impl Iterator<Item = &'static Tool> {
    TOOLS
        .iter()
        .filter(move |t| t.screen == screen && t.id != VIEWPORT && t.id != NODE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_names_are_unique_and_filled() {
        let mut ids = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        for t in TOOLS {
            assert!(ids.insert(t.id), "겹친 id {}", t.id);
            assert!(names.insert(t.name), "겹친 이름 {}", t.name);
            assert!(!t.about.is_empty(), "{}", t.id);
        }
    }

    /// 예전 화면에 있던 기능은 표에서 빠지지 않고, 예전 화면의 순서를 지킨다.
    #[test]
    fn the_old_features_are_all_here() {
        let ids: Vec<&str> = TOOLS.iter().map(|tool| tool.id).collect();
        let old = [
            "compare",
            NODE,
            "sound",
            MAP,
            "minimap",
            "worldmap",
            "skill",
            "strings",
            "avatar",
            "catalog",
            "chara_sim",
            "overlay",
            "patcher",
            "config",
            "help_tooltip",
            "query",
            "world_archive",
            "skill_export",
            "updater",
            "network",
            UNITY,
            "lua",
            VIEWPORT,
        ];
        assert_eq!(ids, old);
    }

    /// 새 화면에서 모든 도구에 닿는다: 목록에 나오거나, 화면이 늘 보여 준다.
    #[test]
    fn every_tool_is_reachable_in_the_new_screens() {
        let mut reached: Vec<&str> = [
            Screen::Book,
            Screen::Stage,
            Screen::Patch,
            Screen::Bench,
            Screen::Program,
        ]
        .into_iter()
        .flat_map(listed)
        .map(|t| t.id)
        .collect();
        reached.extend([VIEWPORT, NODE]);
        reached.sort_unstable();
        let mut all: Vec<&str> = TOOLS.iter().map(|t| t.id).collect();
        all.sort_unstable();
        assert_eq!(reached, all);
        for id in [VIEWPORT, NODE, UNITY] {
            assert!(find(id).is_some(), "{id}");
        }
    }
}
