//! 무대: 고른 것을 크게 본다. 맵이면 맵을, 몬스터면 나오는 맵을, 그 밖의 것은 그림을 올린다.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use super::{book, stage_drawer, theme, Go, Shell};
use crate::async_io;
use crate::desk::Desk;
use crate::library::{Key, Subject};
use crate::panels::avatar_panel;
use crate::state::{AppState, MapTrouble};
use crate::tools;

/// 무대 맵의 가장 작은·큰 한 변. 창이 아주 커도 그릴 픽셀이 끝없이 늘지 않게 한다.
const MAP_MIN: f32 = 64.0;
const MAP_MAX: f32 = 4096.0;

/// 무대에 올라와 있는 것.
#[derive(Default, Clone, PartialEq)]
enum Scene {
    #[default]
    Map,
    /// 대상의 그림.
    Picture(Subject),
    /// 캐릭터([`AppState::avatar_rendered`]).
    Avatar,
}

/// 무대의 상태.
#[derive(Default)]
pub struct Stage {
    /// 무대가 마지막으로 맞춘 대상과 그 데이터 폴더. 둘 가운데 하나가 바뀔 때만 무대를 바꾼다.
    followed: Option<(Option<PathBuf>, Key)>,
    scene: Scene,
    /// 카메라를 맞춘 맵과 그 데이터 폴더.
    framed: Option<u64>,
    /// 마지막으로 본 [`AppState::map_shown`].
    shown: u64,
    /// 맵이 뜨면 가운데에 둘 몬스터.
    focus: Option<i32>,
    /// 발판과 이동 경로 선을 그릴지.
    pub lines: bool,
    worn: Worn,
}

impl Stage {
    /// 데이터 폴더가 바뀌었다. 앞 폴더에서 고른 그림을 새 폴더의 그림으로 그리지 않게 내린다.
    pub fn leave_root(&mut self) {
        self.followed = None;
        if matches!(self.scene, Scene::Picture(_)) {
            self.scene = Scene::Map;
        }
    }
}

/// 올려 둔 캐릭터 그림의 해시와 텍스처.
type Worn = Option<(u64, egui::TextureHandle)>;
impl Stage {
    /// 지금 대상을 처음부터 다시 올린다.
    pub fn again(&mut self) {
        self.followed = None;
    }
}

pub fn show(ui: &mut egui::Ui, shell: &mut Shell, desk: &mut Desk) {
    follow(shell, &mut desk.state);
    let p = theme::palette(ui.ctx());
    egui::Panel::top("stage_top")
        .frame(
            egui::Frame::new()
                .fill(p.stage)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show_separator_line(false)
        .show(ui, |ui| top(ui, shell, &desk.state));
    if shell.drawer {
        egui::Panel::right("stage_drawer")
            .resizable(true)
            .default_size(340.0)
            .size_range(220.0..=(ui.available_width() * 0.7).max(240.0))
            .show(ui, |ui| stage_drawer::show(ui, shell, desk));
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.stage))
        .show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            let state = &mut desk.state;
            match shell.stage.scene.clone() {
                Scene::Map => {}
                Scene::Picture(subject) => {
                    let clip = shell.look.clip.clone();
                    let clip = clip.filter(|_| shell.look.subject.as_ref() == Some(&subject));
                    book::picture_in(ui, &mut shell.library, &subject, clip.as_deref(), area);
                    return;
                }
                Scene::Avatar => {
                    // 옆 칸을 닫아도 캐릭터는 움직인다.
                    avatar_panel::tick(ui, state);
                    avatar(ui, &mut shell.stage.worn, state, area);
                    return;
                }
            }
            if let Some(MapTrouble::Map(why)) = &state.map_trouble {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.38).max(20.0));
                    ui.heading("고른 맵을 열지 못했어요");
                    ui.label(why);
                });
                return;
            }
            if state.current_map.is_none() {
                empty(ui, shell, state);
                return;
            }
            let room = ui.available_size();
            let side = |v: f32| v.clamp(MAP_MIN, MAP_MAX) as u32;
            state.set_viewport_size((side(room.x), side(room.y)));
            frame(&mut shell.stage, state);
            state.map_lines = shell.stage.lines;
            crate::render_bridge::render_viewport(ui, state);
        });
}

fn top(ui: &mut egui::Ui, shell: &mut Shell, state: &AppState) {
    ui.horizontal(|ui| {
        let title = match shell.stage.scene.clone() {
            Scene::Picture(subject) => Some((subject.name, None)),
            Scene::Avatar => Some(("캐릭터".to_owned(), None)),
            Scene::Map if matches!(state.map_trouble, Some(MapTrouble::Map(_))) => None,
            Scene::Map => map_title(shell, state),
        };
        if let Some((name, street)) = title {
            ui.strong(name);
            if let Some(street) = street {
                ui.weak(street);
            }
        }
        if state.map_opening.is_some() || state.map_images_rx.is_some() {
            ui.spinner();
        }
        if let (Scene::Map, Some(MapTrouble::Layers(why))) =
            (&shell.stage.scene, &state.map_trouble)
        {
            ui.label("타일과 오브젝트를 읽지 못했어요")
                .on_hover_text(why);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(egui::Button::selectable(shell.drawer, "올린 것"))
                .on_hover_text("맵, 미니맵, 스킬, 캐릭터와 음악")
                .clicked()
            {
                shell.drawer = !shell.drawer;
            }
            if shell.stage.scene == Scene::Map
                && state.current_map.is_some()
                && ui
                    .button("전체 보기")
                    .on_hover_text("맵은 끌어서 움직이고 휠로 크게 봐요")
                    .clicked()
            {
                shell.stage.framed = None;
            }
            if shell.stage.scene != Scene::Map
                && state.current_map.is_some()
                && ui.button("맵 보기").clicked()
            {
                shell.stage.scene = Scene::Map;
            }
        });
    });
}

/// 꾸민 캐릭터를 크게.
fn avatar(ui: &mut egui::Ui, worn: &mut Worn, state: &AppState, area: egui::Rect) {
    let Some((w, h, rgba)) = &state.avatar_rendered else {
        ui.vertical_centered(|ui| {
            ui.add_space((area.height() * 0.38).max(20.0));
            ui.heading("아직 그린 캐릭터가 없어요");
            ui.label(&state.avatar_status);
        });
        return;
    };
    // 그림이 바뀌었을 때만 텍스처를 다시 올린다.
    let mut hasher = std::hash::DefaultHasher::new();
    (w, h, rgba).hash(&mut hasher);
    let drawn = hasher.finish();
    if worn.as_ref().is_none_or(|(hash, _)| *hash != drawn) {
        let size = [*w as usize, *h as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, rgba);
        let options = egui::TextureOptions::NEAREST;
        let texture = ui.ctx().load_texture("stage_avatar", image, options);
        *worn = Some((drawn, texture));
    }
    let size = egui::vec2(*w as f32, *h as f32);
    if let Some((_, texture)) = worn {
        book::paint_in(ui, area.shrink(12.0), size, texture, 3.0);
    }
}

/// 올린 맵의 이름과 거리. 이름표를 읽기 전이면 번호로 적는다.
pub fn map_title(shell: &mut Shell, state: &AppState) -> Option<(String, Option<String>)> {
    let id = state.current_map.as_ref()?.info.map_id?;
    // 다른 폴더에서 올린 맵에 지금 폴더의 이름을 붙이지 않는다.
    let root = state.map_root.as_deref();
    if root.is_none() || root == shell.library.root() {
        if let Some(subject) = shell.library.named("map", id) {
            return Some((subject.name.clone(), subject.street.clone()));
        }
    }
    let (street, name) = crate::panels::minimap_panel::map_names(state);
    Some((name.unwrap_or_else(|| format!("맵 {id}")), street))
}

fn empty(ui: &mut egui::Ui, shell: &mut Shell, state: &AppState) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.38).max(20.0));
        if state.map_opening.is_some() {
            ui.spinner();
            ui.label("맵을 여는 중이에요.");
            return;
        }
        if state.skill_view.is_some() {
            ui.heading("이펙트를 띄울 맵이 없어요");
            ui.label("도감에서 맵을 고르면 그 위에 나와요.");
        } else {
            ui.heading("아직 올린 것이 없어요");
            ui.label("도감에서 맵이나 몬스터를 고르면 여기에 나와요.");
        }
        if state.tree.is_some() {
            ui.add_space(6.0);
            if ui.button("열어 둔 파일에서 맵 고르기").clicked() {
                shell.go = Some(Go::Tool(tools::MAP));
            }
        }
    });
}

/// 고른 대상이 바뀌면 무대를 그것에 맞춘다. 맵을 직접 올리면(옆 칸, 월드맵, 맵 파일) 그 맵을 보인다.
fn follow(shell: &mut Shell, state: &mut AppState) {
    if std::mem::replace(&mut shell.stage.shown, state.map_shown) != state.map_shown
        && state.map_followed != state.map_shown
    {
        shell.stage.scene = Scene::Map;
    }
    let Some(subject) = shell.look.subject.clone() else {
        // 목록으로 나갔다가 같은 것을 다시 고르면, 그사이 바뀐 무대를 다시 그것에 맞춘다.
        shell.stage.followed = None;
        return;
    };
    let root = shell.library.root().map(PathBuf::from);
    if shell.stage.followed == Some((root.clone(), subject.key())) {
        return;
    }
    let stage = &mut shell.stage;
    match subject.kind.id {
        "map" => {
            stage.scene = Scene::Map;
            stage.focus = None;
            put_map(shell, state, subject.id);
        }
        "mob" => {
            // 나오는 맵을 읽을 때까지는 그림을 보여 준다.
            let page = shell.library.page(&subject);
            let loading = page.loading;
            // 목록에 보이지 않은 나머지까지 본다.
            let groups = page.detail.groups.iter();
            let maps: Vec<i32> = groups
                .filter(|group| group.kind == "map")
                .flat_map(|group| group.ids.iter().copied())
                .collect();
            if loading {
                stage.scene = Scene::Picture(subject);
                return;
            }
            // 지금 맵에도 나오면 맵을 바꾸지 않는다.
            let here = here(state).filter(|(from, _)| *from == root.as_deref());
            let map = here
                .map(|(_, id)| id)
                .filter(|id| maps.contains(id))
                .or(maps.first().copied());
            match map {
                Some(map) => {
                    stage.scene = Scene::Map;
                    stage.focus = Some(subject.id);
                    put_map(shell, state, map);
                }
                None => stage.scene = Scene::Picture(subject.clone()),
            }
        }
        _ => stage.scene = Scene::Picture(subject.clone()),
    }
    shell.stage.followed = Some((root, subject.key()));
}

/// 맵을 올린다. 이미 올라와 있으면 카메라만 다시 맞춘다.
fn put_map(shell: &mut Shell, state: &mut AppState, id: i32) {
    shell.stage.framed = None;
    let Some(root) = shell.library.root() else {
        return;
    };
    let opening = state.map_opening.as_ref();
    let opening = opening.map(|(root, id, _)| (Some(root.as_path()), *id));
    if opening.or(here(state)) != Some((Some(root), id)) {
        async_io::open_map(state, root.to_path_buf(), id);
        state.map_opening_followed = true;
    } else if matches!(state.map_trouble, Some(MapTrouble::Map(_))) {
        // 다른 맵을 열지 못해 가려 둔 맵을 다시 골랐다.
        state.map_trouble = None;
    }
}

/// 지금 맵과 그 데이터 폴더. 다른 폴더의 같은 번호는 다른 맵이다.
fn here(state: &AppState) -> Option<(Option<&Path>, i32)> {
    let id = state.current_map.as_ref()?.info.map_id?;
    Some((state.map_root.as_deref(), id))
}

/// 새로 올린 맵이면 카메라를 맞춘다: 찾던 몬스터가 있으면 그 자리를, 없으면 맵 전체를.
fn frame(stage: &mut Stage, state: &mut AppState) {
    let Some(map) = &state.current_map else {
        return;
    };
    // 번호가 없는 맵도 있으므로 번호가 아니라 올린 횟수로 가른다.
    let now = Some(state.map_shown);
    if state.map_opening.is_some() || stage.framed == now {
        return;
    }
    stage.framed = now;
    let spawn = stage.focus.take().and_then(|mob| {
        let mut lifes = map.life.iter().filter(|l| l.life_type == "m");
        lifes.find(|l| l.id.parse() == Ok(mob))
    });
    let size = state.camera.viewport_size;
    let (center, zoom) = if let Some(life) = spawn {
        let y = life.y as f32 - size.y * 0.2;
        (glam::vec2(life.x as f32, y), 1.0)
    } else {
        let Some(area) = bounds(map) else {
            return;
        };
        let (w, h) = (area.width().max(1.0), area.height().max(1.0));
        let zoom = (size.x / w).min(size.y / h).clamp(0.1, 1.0);
        (glam::vec2(area.center().x, area.center().y), zoom)
    };
    state.camera.center = center;
    state.camera.zoom = zoom;
    state.viewport_dirty = true;
}

/// 맵이 차지하는 자리. `VR` 이 없는 맵은 발판으로 잰다.
fn bounds(map: &wz_db::MapData) -> Option<egui::Rect> {
    if let Some(vr) = &map.info.vrect {
        return Some(egui::Rect::from_min_max(
            egui::pos2(vr.left as f32, vr.top as f32),
            egui::pos2(vr.right as f32, vr.bottom as f32),
        ));
    }
    let mut out: Option<egui::Rect> = None;
    for hold in &map.footholds {
        let line = egui::Rect::from_two_pos(
            egui::pos2(hold.x1 as f32, hold.y1 as f32),
            egui::pos2(hold.x2 as f32, hold.y2 as f32),
        );
        out = Some(out.map_or(line, |all| all.union(line)));
    }
    out.map(|all| all.expand(200.0))
}

#[cfg(test)]
impl Stage {
    pub fn shows_map(&self) -> bool {
        matches!(self.scene, Scene::Map)
    }
}

/// "이어서"에서 무대를 골랐을 때: 스킬은 맵 위에 띄우고, 장비는 캐릭터에 입히고, 나머지는 다시 올린다.
pub fn put(shell: &mut Shell, desk: &mut Desk, subject: &Subject) {
    // 무대가 아직 이 대상을 본 적이 없어도, 부탁한 모습을 처음 모습으로 덮지 않는다.
    let root = shell.library.root().map(PathBuf::from);
    shell.stage.followed = Some((root, subject.key()));
    match subject.kind.id {
        "skill" => put_skill(shell, desk, subject),
        "eqp" => wear(shell, desk, subject),
        _ => {
            shell.stage.again();
            return;
        }
    }
    shell.look.put = true;
}

/// 스킬 이펙트를 지금 보는 자리에 띄운다. 이펙트를 도감에서 고른 동작으로 읽는다.
fn put_skill(shell: &mut Shell, desk: &mut Desk, subject: &Subject) {
    let state = &mut desk.state;
    state.skill_id_input = subject.id.to_string();
    let clip = shell.look.clip.as_deref();
    state.skill_ani_input = clip
        .and_then(|path| action_of(path, subject.id))
        .unwrap_or("effect")
        .to_owned();
    state.skill_x = state.camera.center.x as i32;
    state.skill_y = state.camera.center.y as i32;
    shell.stage.scene = Scene::Map;
    shell.open_tool("skill");
    if let Some(root) = shell.library.root() {
        state.data_root = Some(root.to_path_buf());
    }
    crate::panels::inspector::summon_skill(state);
}

/// 스킬 그림의 경로에서 동작 이름. 경로의 스킬 번호는 일곱 자리로 채워져 있다.
fn action_of(path: &str, skill: i32) -> Option<&str> {
    let (_, name) = path.split_once(&format!("/{skill:07}/"))?;
    Some(name)
}

/// 장비를 캐릭터에 입힌다.
fn wear(shell: &mut Shell, desk: &mut Desk, subject: &Subject) {
    let state = &mut desk.state;
    shell.stage.scene = Scene::Avatar;
    shell.open_tool("avatar");
    if let Some(root) = shell.library.root() {
        state.data_root = Some(root.to_path_buf());
    }
    let Some(slot) = wz_avatar::item_id_to_slot(subject.id) else {
        state.status = format!("캐릭터에 입힐 수 없는 장비예요: {}", subject.name);
        return;
    };
    state.avatar_equipment_input = with_slot(&state.avatar_equipment_input, slot, subject.id);
    async_io::load_avatar_with_equipment_input(state);
}

/// 함께 입을 수 없는 칸. 한벌옷은 상의와 하의를 대신하고, 캐시 무기는 무기를 대신한다.
fn clashes(a: &str, b: &str) -> bool {
    const PAIRS: [(&str, &str); 3] = [
        ("Longcoat", "Coat"),
        ("Longcoat", "Pants"),
        ("CashWeapon", "Weapon"),
    ];
    let is = |x: &str, y: &str| x.eq_ignore_ascii_case(y);
    is(a, b) || (PAIRS.iter()).any(|(x, y)| (is(a, x) && is(b, y)) || (is(a, y) && is(b, x)))
}

/// `"Cap:1000000,Coat:1040000"` 에서 그 칸과, 함께 입을 수 없는 칸을 바꾼다.
fn with_slot(worn: &str, slot: &str, id: i32) -> String {
    let mut parts: Vec<String> = worn
        .split(',')
        .map(str::trim)
        .filter(|part| {
            let name = part.split(':').next().unwrap_or_default().trim();
            !part.is_empty() && !clashes(name, slot)
        })
        .map(str::to_owned)
        .collect();
    parts.push(format!("{slot}:{id}"));
    parts.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wearing_replaces_only_the_same_slot() {
        assert_eq!(with_slot("", "Cap", 1), "Cap:1");
        assert_eq!(
            with_slot("Cap:1, Coat:2", "cap", 3),
            "Coat:2,cap:3",
            "같은 칸은 바꾸고 다른 칸은 둔다"
        );
        let worn = "Cap:1,Coat:2,Pants:3,Weapon:4";
        let long = with_slot(worn, "Longcoat", 5);
        assert_eq!(long, "Cap:1,Weapon:4,Longcoat:5");
        assert_eq!(with_slot(&long, "Pants", 6), "Cap:1,Weapon:4,Pants:6");
        assert_eq!(with_slot("Weapon:4", "CashWeapon", 7), "CashWeapon:7");
    }

    #[test]
    fn the_action_is_read_from_padded_skill_paths() {
        let path = "Skill/000.img/skill/0001005/effect0";
        assert_eq!(action_of(path, 1005), Some("effect0"));
        let path = "Skill/200.img/skill/2001008/hit/0";
        assert_eq!(action_of(path, 2_001_008), Some("hit/0"));
        assert_eq!(action_of(path, 1), None);
    }
}
