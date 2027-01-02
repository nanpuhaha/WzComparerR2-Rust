//! 창 하나가 들고 있는 것 전부: 공유 상태와 도구마다의 상태.
//!
//! 예전 화면도 새 화면도 이것 하나를 본다. 화면 방식을 바꿔도 열어 둔 파일·맵·입력하던 값이 남는다.

use crate::panels::{
    chara_sim, compare, config, help_tooltip, lua_console, network, overlay_panel, patcher, query,
    skill_export, unity_panel, updater, world_archive,
};
use crate::state::AppState;

/// 공유 상태([`AppState`])와 도구([`crate::tools::TOOLS`])가 쓰는 상태.
#[derive(Default)]
pub struct Desk {
    pub state: AppState,
    pub compare: compare::ComparePanelState,
    pub patcher: patcher::PatcherPanelState,
    pub config: config::ConfigPanelState,
    pub help_tooltip: help_tooltip::HelpTooltipPanelState,
    pub query: query::QueryPanelState,
    pub world_archive: world_archive::WorldArchivePanelState,
    pub updater: updater::UpdaterPanelState,
    pub skill_export: skill_export::SkillExportState,
    pub network: network::NetworkPanelState,
    pub chara_sim: chara_sim::CharaSimPanelState,
    pub overlay: overlay_panel::OverlayPanelState,
    pub lua_console: lua_console::LuaConsolePanelState,
    pub unity: unity_panel::UnityPanelState,
    /// 메인 트리에서 Unity 마디를 골라 Unity 도구를 펼쳐야 하는지(한 번).
    pub unity_show: bool,
}
