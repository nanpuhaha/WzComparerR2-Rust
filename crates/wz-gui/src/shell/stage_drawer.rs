//! 무대의 "올린 것" 칸: 지금 맵, 입힌 것, 무대의 다른 도구.

use std::collections::BTreeMap;
use std::path::Path;

use super::{book, offers, parts, stage, Shell};
use crate::desk::Desk;
use crate::library::{nameless, Subject};
use crate::panels::avatar_panel;
use crate::state::AppState;
use crate::tools::{self, Screen, Tool};
use crate::{async_io, kinds, sound_player};

/// 캐릭터의 동작.
const POSES: [(&str, &str); 10] = [
    ("stand1", "서 있기"),
    ("stand2", "서 있기 (두 손 무기)"),
    ("walk1", "걷기"),
    ("walk2", "걷기 (두 손 무기)"),
    ("jump", "뛰기"),
    ("alert", "경계하기"),
    ("prone", "엎드리기"),
    ("ladder", "사다리"),
    ("rope", "밧줄"),
    ("sit", "앉기"),
];

pub fn show(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk) {
    let tool = shell.open_in(Screen::Stage);
    let Some(tool) = tool.filter(|tool| matches!(tool.id, tools::MAP | "avatar")) else {
        parts::shelf(ui, shell, desk, Screen::Stage);
        return;
    };
    parts::page_top(ui, shell, tool, "목록");
    egui::ScrollArea::vertical()
        .id_salt(("drawer", tool.id))
        .auto_shrink([false, false])
        .show(ui, |ui| match tool.id {
            tools::MAP => map(ui, shell, desk, tool),
            _ => wardrobe(ui, shell, desk, tool),
        });
}

/// 예전 도구 그대로의 모습. 여기에 아직 없는 일과 원본 값은 이 안에 있다.
fn details(ui: &mut egui::Ui, desk: &mut Desk, tool: &Tool, title: &str) {
    ui.add_space(10.0);
    egui::CollapsingHeader::new(title)
        .id_salt(("drawer_detail", tool.id))
        .show(ui, |ui| (tool.show)(ui, desk));
}

/// 지금 맵: 이름, 음악, 사는 것.
fn map(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, tool: &Tool) {
    let state = &mut desk.state;
    let Some(map) = &state.current_map else {
        ui.label("아직 올린 맵이 없어요. 도감에서 맵을 고르면 올라와요.");
        details(ui, desk, tool, "열어 둔 파일에서 열기");
        return;
    };
    let (town, portals, song) = (
        map.info.town,
        map.portals.len(),
        map.info.bgm.clone().filter(|song| !song.is_empty()),
    );
    let mut lives: BTreeMap<(&'static str, i32), usize> = BTreeMap::new();
    for life in &map.life {
        let kind = if life.life_type == "n" { "npc" } else { "mob" };
        if let Ok(id) = life.id.parse() {
            *lives.entry((kind, id)).or_default() += 1;
        }
    }

    if let Some((name, street)) = stage::map_title(shell, state) {
        ui.heading(name);
        if let Some(street) = street {
            ui.weak(street);
        }
    }
    let kind = if town { "마을" } else { "사냥터나 길" };
    ui.label(format!("{kind}, 포탈 {portals}개"));
    ui.checkbox(&mut shell.stage.lines, "발판과 이동 경로 선 보기");

    ui.add_space(6.0);
    ui.strong("음악");
    if let Some(song) = song {
        ui.horizontal_wrapped(|ui| {
            ui.label(song.rsplit('/').next().unwrap_or(&song));
            if ui.button("듣기").clicked() {
                state.sound_status = match sound_player::play_map_bgm(state) {
                    Ok(()) => String::new(),
                    Err(err) => format!("음악을 틀지 못했어요: {err}"),
                };
            }
            if ui.button("멈추기").clicked() {
                sound_player::stop(state);
            }
        });
        if !state.sound_status.is_empty() {
            ui.add(egui::Label::new(&state.sound_status).wrap());
        }
    } else {
        ui.weak("이 맵에는 정해진 음악이 없어요.");
    }

    for (group, title, unit) in [("mob", "몬스터", "마리"), ("npc", "NPC", "명")] {
        let here: Vec<(i32, usize)> = lives
            .iter()
            .filter(|((kind, _), _)| *kind == group)
            .map(|((_, id), count)| (*id, *count))
            .collect();
        if here.is_empty() {
            continue;
        }
        let all: usize = here.iter().map(|(_, count)| count).sum();
        ui.add_space(6.0);
        ui.strong(format!("{title} {all}{unit}"));
        let root = desk.state.map_root.as_deref();
        for (id, _) in here {
            row(ui, shell, root, group, id);
        }
    }

    if let Some(source) = map_source(shell, &desk.state) {
        book::save_row(ui, &mut shell.look, source);
    }
    details(ui, desk, tool, "열어 둔 파일에서 열기, 자세한 값");
}

/// 저장할 맵. 도감의 맵과 같은 표를 쓰되, 그사이 데이터 폴더를 바꿨어도 무대에 올린 것을 저장한다.
pub fn map_source(shell: &mut Shell, state: &AppState) -> Option<offers::Source> {
    let id = state.current_map.as_ref()?.info.map_id?;
    let root = state.map_root.clone()?;
    let (name, _) = stage::map_title(shell, state)?;
    Some(offers::Source {
        name,
        subject: Some(nameless(kinds::find("map")?, id)),
        file: Some(root),
        path: async_io::map_loader::map_path(id),
        clip: None,
        still: None,
    })
}

/// `root` 에서 올린 것 한 줄. 지금 도감이 다른 데이터 폴더를 보고 있으면 그 폴더의 이름과 그림이 다른 것일
/// 수 있어 번호만 적는다.
fn row(ui: &mut egui::Ui, shell: &mut Shell, root: Option<&Path>, kind: &'static str, id: i32) {
    if root.is_some() && root != shell.library.root() {
        let name = kinds::find(kind).map_or(kind, |kind| kind.name);
        ui.weak(format!("{name} {id}"))
            .on_hover_text("다른 데이터 폴더에서 올린 것이라 번호로 보여요.");
    } else if let Some(subject) = subject(shell, kind, id) {
        book::row(ui, &mut shell.library, &mut shell.go, &subject);
    }
}

/// 번호로 찾은 대상. 이름을 찾기 전이거나 이름표에 없으면 번호로 보인다.
fn subject(shell: &mut Shell, kind: &'static str, id: i32) -> Option<Subject> {
    shell.library.root()?;
    let named = shell.library.named(kind, id).cloned();
    named.or_else(|| Some(nameless(kinds::find(kind)?, id)))
}

/// 입힌 것: 하나씩 벗기고, 동작을 고르고, 그림으로 저장한다.
fn wardrobe(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk, tool: &Tool) {
    let state = &mut desk.state;
    avatar_panel::tick(ui, state);
    let worn = worn(&state.avatar_equipment_input);
    if worn.is_empty() {
        ui.label("아직 입힌 것이 없어요. 도감에서 장비를 고르고 \"입으면 어떨까?\"를 눌러 보세요.");
    }
    let mut take_off = None;
    for (slot, id) in &worn {
        ui.horizontal(|ui| {
            let wide = (ui.available_width() - 64.0).max(80.0);
            ui.allocate_ui(egui::vec2(wide, 46.0), |ui| {
                row(ui, shell, state.avatar_root.as_deref(), "eqp", *id);
            });
            if ui.button("벗기기").clicked() {
                take_off = Some(slot.clone());
            }
        });
    }
    let mut again = false;
    if let Some(slot) = take_off {
        state.avatar_equipment_input = without(&state.avatar_equipment_input, &slot);
        again = true;
    }
    if !worn.is_empty() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("동작");
            let now = POSES.iter().find(|(id, _)| *id == state.body_action);
            egui::ComboBox::from_id_salt("pose")
                .selected_text(now.map_or(state.body_action.as_str(), |(_, name)| *name))
                .show_ui(ui, |ui| {
                    for (id, name) in POSES {
                        let picked =
                            ui.selectable_value(&mut state.body_action, id.to_owned(), name);
                        again |= picked.changed();
                    }
                });
        });
        if state.action_frames.len() > 1 {
            ui.checkbox(&mut state.action_auto_play, "움직이기");
        }
    }
    if again {
        // 남은 것은 입힐 때 읽은 폴더에서 다시 읽는다.
        if state.avatar_root.is_some() {
            state.data_root.clone_from(&state.avatar_root);
        }
        if state.avatar_equipment_input.is_empty() {
            async_io::clear_avatar(state);
        } else {
            async_io::load_avatar_with_equipment_input(state);
        }
    }
    if let Some((w, h, rgba)) = &state.avatar_rendered {
        if ui.button("PNG로 저장").clicked() {
            let png = wz_image::encode_png_rgba8(*w, *h, rgba);
            shell.save_ready("캐릭터.png", png);
        }
    }
    details(ui, desk, tool, "자세히 꾸미기");
}

/// `"Cap:1000000,Coat:1040000"` 을 칸과 번호로.
fn worn(input: &str) -> Vec<(String, i32)> {
    input
        .split(',')
        .filter_map(|part| {
            let (slot, id) = part.trim().split_once(':')?;
            Some((slot.trim().to_owned(), id.trim().parse().ok()?))
        })
        .collect()
}

/// `slot` 칸을 벗긴 것. 읽지 못하는 조각은 손으로 적은 것이라 그대로 둔다.
fn without(input: &str, slot: &str) -> String {
    let off = |part: &&str| part.split_once(':').is_none_or(|(s, _)| s.trim() != slot);
    input.split(',').filter(off).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worn_things_are_read_from_the_shared_input() {
        assert_eq!(worn(""), []);
        assert_eq!(
            worn("Cap:1000000, Coat : 1040000,,Pants:x"),
            [
                ("Cap".to_owned(), 1_000_000),
                ("Coat".to_owned(), 1_040_000)
            ]
        );
        assert_eq!(
            without("Cap:1000000,Coat:1040000,Pants:x", "Coat"),
            "Cap:1000000,Pants:x"
        );
    }
}
