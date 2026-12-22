// wz-gui — CharaSim 창(#110). 원본의 능력치·장비·인벤토리 창(AfrmStat·AfrmEquip·AfrmItem)을
// egui 로 옮긴다.
//
// 창은 살아 있는 `wz_avatar::Character` 하나를 워커 스레드에 두고, 누를 때마다 원본 C#
// `Character` 처럼 그 상태를 한 걸음씩 바꾼다(인벤토리에 넣기 → `change_gear` → 벗기). 처음부터
// 다시 착용하지 않으므로, 앞서 낀 장비가 채워 준 능력치 덕에 착용된 장비가 순서 때문에 빠지는 일이
// 없고, 조건이 모자라면 원본처럼 착용된 채 `disable` 로 남는다. 인벤토리는 창이 따로 든다: C# 은
// 착용한 장비 객체를 인벤토리 배열에도 남겨 두어 바꿔 끼우면 같은 장비가 두 칸에 보인다(원본 GUI 는
// 착용을 부르지 않아 드러나지 않던 모습). 착용할 때만 장비를 캐릭터 인벤토리에 잠깐 넣고
// `change_gear` 를 부른 뒤 밀려난 장비를 창의 인벤토리로 거둔다. 계산 코드는 `wz character`·MCP
// `character.stats`(`wz_app::ops::simulate_character`)와 같은 `Character` 라 숫자가 어긋나지 않는다
// (시험이 같은 장비로 비교한다). 원본 UI.wz 스킨(창 테두리·슬롯 그림)은 옮기지 않는다
// (ADR-0008: GDI+ 픽셀 일치는 범위 밖). 원본 GUI 는 장비 창으로 끌어 놓기가 비어 있어(`frmEquip_DragDrop`)
// 착용을 못 하지만, 여기서는 `Character.ChangeGear` 를 버튼으로 부른다.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use wz_avatar::{
    load_gear_by_id_with, load_set_items, Character, FormulaVersion, GearDeps, GearState, SetItem,
};
use wz_db::CharaProp;

use crate::state::AppState;

/// 인벤토리 칸 수(원본 장비 탭 한 장).
pub const INVENTORY_SIZE: usize = wz_avatar::TAB_SIZE;

/// 장비 ID(1xxxxxx)인지.
#[must_use]
pub fn is_gear_id(id: i32) -> bool {
    (1_000_000..2_000_000).contains(&id)
}

/// 트리 경로에서 아이템 ID 를 읽는다. 마지막부터 보며 `01002140.img` 나 `01002140` 처럼 숫자로만
/// 된 이름(뒤의 `.img` 는 빼고)을 찾는다. 원본 퀵뷰의 대상 아이템과 같은 노드다.
#[must_use]
pub fn item_id_from_path(path: &str) -> Option<i32> {
    path.rsplit('/').find_map(|segment| {
        let name = segment.strip_suffix(".img").unwrap_or(segment);
        if name.len() < 7 || !name.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        name.parse().ok()
    })
}

/// 창에 보이는 장비 한 개.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GearView {
    /// 인벤토리 칸, 또는 장비 칸 번호.
    pub slot: usize,
    pub cash: bool,
    pub item_id: i32,
    pub state: GearState,
}

/// 캐릭터를 바꾼 뒤 창에 그릴 내용.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// 인벤토리(장비 탭).
    pub inventory: Vec<GearView>,
    pub equipped: Vec<GearView>,
    pub rows: Vec<(&'static str, String)>,
    /// 켜진 세트: `(이름, 개수)`.
    pub sets: Vec<(String, i32)>,
}

/// 창이 보내는 일.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Status {
        job: i32,
        level: i32,
        version: FormulaVersion,
    },
    Add(i32),
    Equip(usize),
    Unequip {
        slot: usize,
        cash: bool,
    },
    Drop(usize),
}

/// 데이터 루트 하나에 묶인 캐릭터.
pub struct Session {
    root: PathBuf,
    deps: GearDeps,
    sets: Vec<SetItem>,
    character: Character,
    /// 창의 인벤토리(장비 탭 한 장).
    bag: Vec<Option<wz_avatar::Gear>>,
}

impl Session {
    /// # Errors
    ///
    /// 데이터 루트가 폴더가 아니면 알림 문장.
    pub fn open(root: &Path) -> Result<Self, String> {
        if !root.is_dir() {
            return Err(format!("데이터 루트가 없습니다: {}", root.display()));
        }
        Ok(Self {
            root: root.to_path_buf(),
            deps: GearDeps::load(root),
            sets: load_set_items(root),
            character: Character::new(),
            bag: vec![None; INVENTORY_SIZE],
        })
    }

    /// 일 하나를 한다. 돌려준 문장은 알림 줄에 보인다.
    ///
    /// # Errors
    ///
    /// 하지 못했으면 그 이유.
    pub fn apply(
        &mut self,
        command: &Command,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<String, String> {
        let result = self.step(command, cancelled);
        // 실패해도 다시 맞춘다: `change_gear` 가 실패하면 원래 장비를 되돌려 놓지만 능력치는 다시
        // 계산하지 않아, 그대로 두면 낮은 능력치로 다음 착용 조건을 본다.
        self.character.check_gear_enabled(&mut self.sets);
        self.character.update_props(&mut self.sets);
        result
    }

    fn step(&mut self, command: &Command, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
        Ok(match *command {
            Command::Status {
                job,
                level,
                version,
            } => {
                self.character.status.job = job;
                self.character.status.level = level;
                self.character.version = version;
                String::new()
            }
            Command::Add(id) => self.add(id, cancelled)?,
            Command::Equip(index) => self.equip(index)?,
            Command::Unequip { slot, cash } => self.unequip(slot, cash)?,
            Command::Drop(index) => {
                let id = self.inventory_id(index)?;
                self.bag[index] = None;
                format!("{id} 버림")
            }
        })
    }

    fn inventory_id(&self, index: usize) -> Result<i32, String> {
        self.bag
            .get(index)
            .and_then(Option::as_ref)
            .map(|gear| gear.item_id)
            .ok_or_else(|| "빈 칸입니다".into())
    }

    /// 원본 `AfrmItem.AddItem`: 장비 탭의 첫 빈칸에 넣는다.
    fn add(&mut self, id: i32, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
        if !is_gear_id(id) {
            return Err(format!("{id}: 장비(1xxxxxx)만 넣을 수 있습니다"));
        }
        let Some(index) = self.bag.iter().position(Option::is_none) else {
            return Err("인벤토리에 더 이상 넣을 수 없습니다".into());
        };
        let mut gear = load_gear_by_id_with(&self.root, id, &self.deps, cancelled)
            .map_err(|_| "취소됨".to_string())?
            .ok_or_else(|| format!("{id}: 장비 이미지를 찾지 못했습니다"))?;
        gear.state = GearState::ItemList;
        self.bag[index] = Some(gear);
        Ok(format!("{id} 추가"))
    }

    /// 원본 `Character.ChangeGear`. 캐릭터 인벤토리를 비운 채 장비 하나만 넣고 부른 뒤, 밀려난
    /// 장비(`itemList` 상태로 남은 것)를 창의 인벤토리로 거둔다.
    fn equip(&mut self, index: usize) -> Result<String, String> {
        let id = self.inventory_id(index)?;
        let gear = self.bag[index].clone();
        let slots = &mut self.character.item_slots[0];
        slots.iter_mut().for_each(|slot| *slot = None);
        slots[0] = gear;
        let result = self.character.change_gear(0, &mut self.sets);
        let displaced: Vec<wz_avatar::Gear> = self.character.item_slots[0]
            .iter_mut()
            .filter_map(Option::take)
            .filter(|gear| gear.state == GearState::ItemList)
            .collect();
        // 인벤토리 칸 추적은 잠깐 쓴 칸을 가리키므로 지운다.
        for cash in [false, true] {
            self.character
                .origins_mut(cash)
                .iter_mut()
                .for_each(|origin| *origin = None);
        }
        if let Err(error) = result {
            return Err(format!("{id}: {}", error.message()));
        }
        // 원본은 한벌옷을 밀어낸 바지처럼 충돌 장비를 장비 칸에서 지우지 않고 `itemList` 로만
        // 둔다(같은 객체를 인벤토리에도 넣으므로). 창의 인벤토리로 거뒀으니 장비 칸에서는 뺀다.
        // 그대로 두면 다음 `check_gear_enabled` 가 다시 켜서 두 벌이 된다.
        for cash in [false, true] {
            let stale: Vec<usize> = {
                let list = if cash {
                    &self.character.equip.cash_gear_slots
                } else {
                    &self.character.equip.gear_slots
                };
                list.iter()
                    .enumerate()
                    .filter(|(_, gear)| {
                        gear.as_ref()
                            .is_some_and(|g| g.state == GearState::ItemList)
                    })
                    .map(|(slot, _)| slot)
                    .collect()
            };
            for slot in stale {
                self.character.remove_equip_slot(slot, cash);
            }
        }
        self.bag[index] = None;
        let mut lost = Vec::new();
        for gear in displaced {
            match self.bag.iter().position(Option::is_none) {
                Some(free) => self.bag[free] = Some(gear),
                None => lost.push(gear.item_id.to_string()),
            }
        }
        if lost.is_empty() {
            Ok(format!("{id} 착용"))
        } else {
            Ok(format!(
                "{id} 착용(인벤토리가 가득 차 밀려난 장비를 버렸습니다: {})",
                lost.join(", ")
            ))
        }
    }

    /// 장비 칸을 비우고 창의 인벤토리 첫 빈칸에 넣는다.
    fn unequip(&mut self, slot: usize, cash: bool) -> Result<String, String> {
        let mut gear = self
            .character
            .remove_equip_slot(slot, cash)
            .ok_or_else(|| "빈 장비 칸입니다".to_string())?;
        let id = gear.item_id;
        if let Some(empty) = self.bag.iter().position(Option::is_none) {
            gear.state = GearState::ItemList;
            self.bag[empty] = Some(gear);
            Ok(format!("{id} 벗음"))
        } else {
            Ok(format!("{id} 벗음(인벤토리가 가득 차 버렸습니다)"))
        }
    }

    #[must_use]
    pub fn view(&self) -> View {
        let character = &self.character;
        let inventory = self
            .bag
            .iter()
            .enumerate()
            .filter_map(|(slot, gear)| {
                gear.as_ref().map(|gear| GearView {
                    slot,
                    cash: gear.cash(),
                    item_id: gear.item_id,
                    state: gear.state,
                })
            })
            .collect();
        let equipped = [
            (false, &character.equip.gear_slots),
            (true, &character.equip.cash_gear_slots),
        ]
        .into_iter()
        .flat_map(|(cash, list)| {
            list.iter().enumerate().filter_map(move |(slot, gear)| {
                gear.as_ref().map(|gear| GearView {
                    slot,
                    cash,
                    item_id: gear.item_id,
                    state: gear.state,
                })
            })
        })
        .collect();
        let sets = self
            .sets
            .iter()
            .filter(|set| set.current_count > 0)
            .map(|set| {
                let name = set
                    .set_item_name
                    .clone()
                    .unwrap_or_else(|| set.set_item_id.to_string());
                (name, set.current_count)
            })
            .collect();
        View {
            inventory,
            equipped,
            rows: stat_rows(character),
            sets,
        }
    }
}

/// 능력치 창(AfrmStat)의 줄: `(이름, 값)`.
#[must_use]
pub fn stat_rows(character: &Character) -> Vec<(&'static str, String)> {
    let status = &character.status;
    let (max, min) = character.calc_attack();
    let prop = |p: &CharaProp| p.format_sum();
    vec![
        ("직업", status.job.to_string()),
        ("레벨", status.level.to_string()),
        ("HP", format!("{} / {}", status.hp(), prop(&status.max_hp))),
        ("MP", format!("{} / {}", status.mp(), prop(&status.max_mp))),
        ("AP", status.ap().to_string()),
        ("STR", prop(&status.strength)),
        ("DEX", prop(&status.dexterity)),
        ("INT", prop(&status.intelligence)),
        ("LUK", prop(&status.luck)),
        ("공격력 범위", format!("{min:.0} ~ {max:.0}")),
        ("공격력", prop(&status.pa_damage)),
        ("마력", prop(&status.ma_damage)),
        ("물리 방어력", prop(&status.pd_damage)),
        ("마법 방어력", prop(&status.md_damage)),
        ("명중률", prop(&status.p_accurate)),
        ("마법 명중률", prop(&status.m_accurate)),
        ("회피율", prop(&status.p_evasion)),
        ("마법 회피율", prop(&status.m_evasion)),
        ("데미지", prop(&status.damage_rate)),
        ("보스 몬스터 데미지", prop(&status.boss_damage_rate)),
        ("최종 데미지", prop(&status.final_damage_rate)),
        ("방어율 무시", prop(&status.ignore_mob_defence_rate)),
        ("크리티컬 확률", prop(&status.critical_rate)),
        ("크리티컬 데미지", prop(&status.critical_damage)),
        ("숙련도", prop(&status.mastery)),
        ("상태이상 내성", prop(&status.status_resistance)),
        ("스탠스", prop(&status.knockback_resistance)),
        ("이동속도", prop(&status.move_speed)),
        ("점프력", prop(&status.jump)),
    ]
}

/// 워커가 돌려주는 것: 알림 문장(또는 오류)과 그 뒤의 모습.
type Reply = (Result<String, String>, Result<View, String>);

/// 데이터 루트 하나를 맡은 워커. 루트가 바뀌면 새로 띄우고 이전 것은 취소한다.
struct Worker {
    root: PathBuf,
    tx: Sender<Command>,
    rx: Receiver<Reply>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Worker {
    fn spawn(root: PathBuf, first: Command, waker: Option<egui::Context>) -> Self {
        let (tx, commands) = crossbeam_channel::unbounded::<Command>();
        let (replies, rx) = crossbeam_channel::unbounded::<Reply>();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let thread_root = root.clone();
        std::thread::spawn(move || {
            let cancelled = || flag.load(Ordering::Relaxed);
            let mut session = Session::open(&thread_root);
            for command in std::iter::once(first).chain(commands.iter()) {
                if cancelled() {
                    break;
                }
                let reply = match &mut session {
                    Ok(session) => (session.apply(&command, &cancelled), Ok(session.view())),
                    Err(error) => (Err(error.clone()), Err(error.clone())),
                };
                if replies.send(reply).is_err() {
                    break;
                }
                if let Some(ctx) = &waker {
                    ctx.request_repaint();
                }
            }
        });
        Self {
            root,
            tx,
            rx,
            cancel,
        }
    }
}

/// CharaSim 창 상태.
pub struct CharaSimPanelState {
    pub job: i32,
    pub level: i32,
    pub version: FormulaVersion,
    /// ID 입력 칸.
    pub id_input: String,
    /// 마지막 알림.
    pub message: String,
    view: Option<Result<View, String>>,
    worker: Option<Worker>,
    /// 보냈지만 아직 답이 오지 않은 일 수.
    in_flight: usize,
}

impl Default for CharaSimPanelState {
    fn default() -> Self {
        Self {
            job: 0,
            level: 1,
            version: FormulaVersion::Bigbang,
            id_input: String::new(),
            message: String::new(),
            view: None,
            worker: None,
            in_flight: 0,
        }
    }
}

impl CharaSimPanelState {
    fn status_command(&self) -> Command {
        Command::Status {
            job: self.job,
            level: self.level,
            version: self.version,
        }
    }

    /// 데이터 루트에 맞는 워커를 둔다. 루트가 바뀌면 새 캐릭터로 다시 시작하고 이전 계산은 취소한다.
    pub fn attach(&mut self, root: &Path, waker: Option<egui::Context>) {
        if self.worker.as_ref().is_some_and(|w| w.root == root) {
            return;
        }
        self.view = None;
        self.in_flight = 1;
        self.worker = Some(Worker::spawn(
            root.to_path_buf(),
            self.status_command(),
            waker,
        ));
    }

    /// 일을 워커에 보낸다. 워커가 없으면 아무것도 하지 않는다.
    pub fn send(&mut self, command: Command) {
        if let Some(worker) = &self.worker {
            if worker.tx.send(command).is_ok() {
                self.in_flight += 1;
            }
        }
    }

    /// 직업·레벨·공식 버전을 바꾼다.
    pub fn set_status(&mut self, job: i32, level: i32, version: FormulaVersion) {
        if (job, level, version) != (self.job, self.level, self.version) {
            self.job = job;
            self.level = level;
            self.version = version;
            self.send(self.status_command());
        }
    }

    /// 끝난 일을 모두 받는다. 받았으면 `true`.
    pub fn poll(&mut self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let mut got = false;
        while let Ok((message, view)) = worker.rx.try_recv() {
            self.in_flight = self.in_flight.saturating_sub(1);
            match message {
                Ok(text) if !text.is_empty() => self.message = text,
                Ok(_) => {}
                Err(error) => self.message = error,
            }
            self.view = Some(view);
            got = true;
        }
        got
    }

    #[must_use]
    pub fn view(&self) -> Option<&Result<View, String>> {
        self.view.as_ref()
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        self.in_flight > 0
    }

    /// 보낸 일이 모두 끝날 때까지 기다린다(시험용).
    #[cfg(test)]
    fn wait(&mut self) {
        while self.in_flight > 0 {
            let Some(worker) = &self.worker else { return };
            match worker.rx.recv_timeout(std::time::Duration::from_secs(30)) {
                Ok((message, view)) => {
                    self.in_flight -= 1;
                    let (Ok(text) | Err(text)) = message;
                    if !text.is_empty() {
                        self.message = text;
                    }
                    self.view = Some(view);
                }
                Err(_) => return,
            }
        }
    }
}

fn item_name(state: &AppState, id: i32) -> String {
    state
        .string_linker
        .as_ref()
        .and_then(|linker| linker.string_eqp.get(&id))
        .map_or_else(|| id.to_string(), |sr| format!("{id} {}", sr.name))
}

/// 데이터 루트: `WZ_DATA_ROOT`, 아니면 지금 보는 파일 위의 `Data` 폴더, 그것도 없으면 맵을 읽으며
/// 잡은 루트. 다른 `Data` 폴더의 파일로 바꾸면 그쪽으로 따라간다(맵 루트는 맵을 다시 읽어야 바뀐다).
fn data_root(state: &AppState) -> Option<PathBuf> {
    crate::async_io::canvas::find_data_root(state.archive_path.as_deref())
        .or_else(|| state.data_root.clone())
}

pub fn show(ui: &mut egui::Ui, state: &AppState, panel: &mut CharaSimPanelState) {
    let Some(root) = data_root(state) else {
        ui.label("Data 폴더 안의 WZ 파일을 열거나 WZ_DATA_ROOT 를 설정하면 계산할 수 있습니다.");
        return;
    };
    panel.attach(&root, Some(ui.ctx().clone()));
    if panel.poll() {
        ui.ctx().request_repaint();
    }

    let (mut job, mut level, mut version) = (panel.job, panel.level, panel.version);
    ui.horizontal(|ui| {
        ui.label("직업 ID");
        ui.add(egui::DragValue::new(&mut job).range(0..=99_999));
        ui.label("레벨");
        ui.add(egui::DragValue::new(&mut level).range(1..=300));
        ui.label("공식");
        egui::ComboBox::from_id_salt("chara_sim_version")
            .selected_text(match version {
                FormulaVersion::Bigbang => "빅뱅",
                FormulaVersion::Chaos => "카오스",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut version, FormulaVersion::Bigbang, "빅뱅");
                ui.selectable_value(&mut version, FormulaVersion::Chaos, "카오스");
            });
        if panel.busy() {
            ui.spinner();
        }
    });
    panel.set_status(job, level, version);

    ui.horizontal(|ui| {
        ui.label("아이템 ID");
        let response = ui.add(egui::TextEdit::singleline(&mut panel.id_input).desired_width(90.0));
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("추가").clicked() || enter {
            match panel.id_input.trim().parse::<i32>() {
                Ok(id) => panel.send(Command::Add(id)),
                Err(_) => panel.message = "숫자 ID 를 넣으세요".into(),
            }
        }
        let selected = state.selected.as_deref().and_then(item_id_from_path);
        if ui
            .add_enabled(selected.is_some(), egui::Button::new("선택한 아이템 추가"))
            .on_hover_text("트리에서 고른 장비 이미지(예: 01002140.img)를 인벤토리에 넣습니다")
            .clicked()
        {
            if let Some(id) = selected {
                panel.send(Command::Add(id));
            }
        }
    });
    if !panel.message.is_empty() {
        ui.label(&panel.message);
    }

    let view = match panel.view() {
        None => {
            ui.label("불러오는 중…");
            return;
        }
        Some(Err(error)) => {
            ui.colored_label(egui::Color32::RED, error);
            return;
        }
        Some(Ok(view)) => view.clone(),
    };

    // 일이 밀려 있으면 칸 번호가 곧 바뀔 수 있으므로(밀려난 장비가 그 칸에 들어온다) 칸을 고르는
    // 버튼은 답이 다 올 때까지 잠근다.
    let idle = !panel.busy();
    let mut commands = Vec::new();
    ui.columns(3, |cols| {
        cols[0].strong(format!(
            "인벤토리 ({}/{INVENTORY_SIZE})",
            view.inventory.len()
        ));
        egui::ScrollArea::vertical()
            .id_salt("chara_sim_inventory")
            .max_height(260.0)
            .show(&mut cols[0], |ui| {
                for gear in &view.inventory {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(idle, egui::Button::new("착용").small())
                            .clicked()
                        {
                            commands.push(Command::Equip(gear.slot));
                        }
                        if ui
                            .add_enabled(idle, egui::Button::new("버리기").small())
                            .clicked()
                        {
                            commands.push(Command::Drop(gear.slot));
                        }
                        ui.label(item_name(state, gear.item_id));
                    });
                }
            });

        cols[1].strong(format!("장비 ({})", view.equipped.len()));
        egui::ScrollArea::vertical()
            .id_salt("chara_sim_equips")
            .max_height(260.0)
            .show(&mut cols[1], |ui| {
                for gear in &view.equipped {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(idle, egui::Button::new("벗기").small())
                            .clicked()
                        {
                            commands.push(Command::Unequip {
                                slot: gear.slot,
                                cash: gear.cash,
                            });
                        }
                        let cash = if gear.cash { "캐시 " } else { "" };
                        ui.label(format!(
                            "{cash}{}: {} {}",
                            gear.slot,
                            item_name(state, gear.item_id),
                            if gear.state == GearState::Disable {
                                "(조건 미달)"
                            } else {
                                ""
                            }
                        ));
                    });
                }
            });

        cols[2].strong("능력치");
        egui::ScrollArea::vertical()
            .id_salt("chara_sim_stats")
            .max_height(260.0)
            .show(&mut cols[2], |ui| {
                egui::Grid::new("chara_sim_stat_grid")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for (name, value) in &view.rows {
                            ui.label(*name);
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                if !view.sets.is_empty() {
                    ui.separator();
                    ui.strong("세트 효과");
                    for (name, count) in &view.sets {
                        ui.label(format!("{name} ({count}개)"));
                    }
                }
            });
    });
    for command in commands {
        panel.send(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn never() -> bool {
        false
    }

    /// `character.stats` 시험과 같은 합성 데이터: 모자 01000000(STR 3·DEX 1·LUK 2, 요구 레벨 10).
    fn data_root(dir: &Path) -> PathBuf {
        let data = dir.join("Data");
        let wz = data.join("Character/Cap/Cap_000.wz");
        std::fs::create_dir_all(wz.parent().unwrap()).unwrap();
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();
        data
    }

    fn row(view: &View, name: &str) -> String {
        view.rows
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap()
            .1
            .clone()
    }

    #[test]
    fn item_ids_come_from_image_or_node_names() {
        assert_eq!(item_id_from_path("/Cap/01002140.img"), Some(1_002_140));
        assert_eq!(
            item_id_from_path("/Character/Weapon/01302000.img/info"),
            Some(1_302_000)
        );
        assert_eq!(
            item_id_from_path("/Consume/0200.img/02000000"),
            Some(2_000_000)
        );
        assert_eq!(item_id_from_path("/Cap/info"), None);
        assert_eq!(item_id_from_path(""), None);
    }

    #[test]
    fn equipping_matches_the_character_stats_op() {
        let dir = tempfile::tempdir().unwrap();
        let root = data_root(dir.path());
        let mut session = Session::open(&root).unwrap();
        let status = Command::Status {
            job: 0,
            level: 10,
            version: FormulaVersion::Bigbang,
        };
        session.apply(&status, &never).unwrap();
        assert!(session.apply(&Command::Add(2_000_000), &never).is_err());
        assert_eq!(
            session.apply(&Command::Add(1_999_999), &never).unwrap_err(),
            "1999999: 장비 이미지를 찾지 못했습니다"
        );
        session.apply(&Command::Add(1_000_000), &never).unwrap();
        session.apply(&Command::Equip(0), &never).unwrap();
        let view = session.view();
        assert_eq!(view.equipped.len(), 1);
        assert_eq!(view.equipped[0].item_id, 1_000_000);
        assert_eq!(view.equipped[0].state, GearState::Enable);
        assert!(
            view.inventory.is_empty(),
            "착용한 장비는 인벤토리에서 빠진다"
        );

        // CLI·MCP 와 같은 숫자.
        let cx = wz_app::OpContext::new(
            Arc::new(AtomicBool::new(false)),
            wz_app::ArtifactPolicy::new(dir.path().to_path_buf()),
        );
        let sim = wz_app::ops::simulate_character(
            &root,
            &wz_app::ops::CharacterRequest {
                job: 0,
                level: 10,
                version: "bigbang",
                equips: &[1_000_000],
            },
            &cx,
        )
        .unwrap();
        assert_eq!(view.rows, stat_rows(&sim.character));
        assert_eq!(
            row(&view, "STR"),
            sim.character.status.strength.format_sum()
        );
        assert_eq!(session.character.status.strength.gear_add, 3);

        // 벗으면 인벤토리로 돌아가 능력치가 빠진다.
        assert!(session.apply(&Command::Drop(0), &never).is_err(), "빈 칸");
        session
            .apply(
                &Command::Unequip {
                    slot: view.equipped[0].slot,
                    cash: false,
                },
                &never,
            )
            .unwrap();
        let view = session.view();
        assert!(view.equipped.is_empty());
        assert_eq!(view.inventory.len(), 1);
        assert_eq!(view.inventory[0].state, GearState::ItemList);
        assert_eq!(session.character.status.strength.gear_add, 0);
        session.apply(&Command::Drop(0), &never).unwrap();
        assert!(session.view().inventory.is_empty());
    }

    #[test]
    fn a_second_hat_displaces_the_first_and_unequip_leaves_the_slot_empty() {
        let dir = tempfile::tempdir().unwrap();
        let root = data_root(dir.path());
        let mut session = Session::open(&root).unwrap();
        session
            .apply(
                &Command::Status {
                    job: 0,
                    level: 10,
                    version: FormulaVersion::Bigbang,
                },
                &never,
            )
            .unwrap();
        session.apply(&Command::Add(1_000_000), &never).unwrap();
        session.apply(&Command::Add(1_000_000), &never).unwrap();
        session.apply(&Command::Equip(0), &never).unwrap();
        session.apply(&Command::Equip(1), &never).unwrap();
        let view = session.view();
        assert_eq!(view.equipped.len(), 1, "같은 칸이라 하나만 낀다");
        assert_eq!(
            view.inventory.len(),
            1,
            "밀려난 모자는 인벤토리로 한 번만 돌아간다"
        );

        // 벗으면 칸이 빈다. 밀려난 모자가 다시 끼워지지 않는다.
        let slot = view.equipped[0].slot;
        session
            .apply(&Command::Unequip { slot, cash: false }, &never)
            .unwrap();
        let view = session.view();
        assert!(view.equipped.is_empty());
        assert_eq!(view.inventory.len(), 2);
        assert!(view
            .inventory
            .iter()
            .all(|g| g.state == GearState::ItemList));
    }

    #[test]
    fn lowering_the_level_keeps_gear_on_but_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let root = data_root(dir.path());
        let mut session = Session::open(&root).unwrap();
        let status = |level| Command::Status {
            job: 0,
            level,
            version: FormulaVersion::Bigbang,
        };
        session.apply(&status(10), &never).unwrap();
        session.apply(&Command::Add(1_000_000), &never).unwrap();
        session.apply(&Command::Equip(0), &never).unwrap();
        session.apply(&status(1), &never).unwrap();
        let view = session.view();
        assert_eq!(view.equipped.len(), 1);
        assert_eq!(view.equipped[0].state, GearState::Disable);
        assert_eq!(session.character.status.strength.gear_add, 0);
        session.apply(&status(10), &never).unwrap();
        assert_eq!(session.view().equipped[0].state, GearState::Enable);
    }

    fn handmade(id: i32, gear_type: i32, props: &[(i32, i32)]) -> wz_avatar::Gear {
        wz_avatar::Gear {
            item_id: id,
            gear_type,
            state: GearState::ItemList,
            props: props
                .iter()
                .map(|&(prop, value)| (wz_db::gear_prop::GearPropType(prop), value))
                .collect(),
            ..wz_avatar::Gear::default()
        }
    }

    const INC_STR: i32 = 3;
    const REQ_STR: i32 = 1001;

    #[test]
    fn a_failed_swap_keeps_the_old_hats_stats() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::open(dir.path()).unwrap();
        // 기본 STR 12. 모자 A 는 STR+3, 모자 B 는 STR 15 가 필요하다.
        session.bag[0] = Some(handmade(1_000_001, 100, &[(INC_STR, 3)]));
        session.bag[1] = Some(handmade(1_000_002, 100, &[(REQ_STR, 15)]));
        session.apply(&Command::Equip(0), &never).unwrap();
        assert_eq!(session.character.status.strength.get_sum(), 15);
        // A 를 빼면 STR 12 라 B 는 실패하고 A 가 돌아온다. 능력치도 A 가 낀 그대로다.
        assert!(session.apply(&Command::Equip(1), &never).is_err());
        assert_eq!(session.character.status.strength.get_sum(), 15);
        let view = session.view();
        assert_eq!(view.equipped.len(), 1);
        assert_eq!(view.equipped[0].item_id, 1_000_001);
        assert_eq!(view.inventory.len(), 1);
        assert_eq!(view.inventory[0].item_id, 1_000_002);
    }

    #[test]
    fn pants_take_the_longcoat_off_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::open(dir.path()).unwrap();
        session.bag[0] = Some(handmade(1_050_000, 105, &[(INC_STR, 5)]));
        session.bag[1] = Some(handmade(1_060_000, 106, &[]));
        session.apply(&Command::Equip(0), &never).unwrap();
        session.apply(&Command::Equip(1), &never).unwrap();
        let view = session.view();
        let equipped: Vec<i32> = view.equipped.iter().map(|g| g.item_id).collect();
        assert_eq!(equipped, vec![1_060_000], "한벌옷은 장비 칸에서 빠진다");
        let inventory: Vec<i32> = view.inventory.iter().map(|g| g.item_id).collect();
        assert_eq!(inventory, vec![1_050_000]);
        assert_eq!(session.character.status.strength.gear_add, 0);
    }

    #[test]
    fn the_open_files_data_folder_wins_over_an_older_map_root() {
        if std::env::var_os("WZ_DATA_ROOT").is_some() {
            return; // 환경 변수가 먼저라 이 시험의 뜻이 없다.
        }
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState {
            data_root: Some(dir.path().join("Old/Data")),
            ..AppState::default()
        };
        assert_eq!(super::data_root(&state), state.data_root);
        state.archive_path = Some(dir.path().join("New/Data/Character/Cap/Cap_000.wz"));
        assert_eq!(super::data_root(&state), Some(dir.path().join("New/Data")));
    }

    #[test]
    fn the_panel_restarts_when_the_data_root_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = data_root(dir.path());
        let mut panel = CharaSimPanelState::default();
        panel.attach(&dir.path().join("missing"), None);
        panel.wait();
        assert!(matches!(panel.view(), Some(Err(_))));

        panel.attach(&root, None);
        assert!(panel.view().is_none(), "이전 데이터의 결과는 버린다");
        panel.send(Command::Add(1_000_000));
        panel.set_status(0, 10, FormulaVersion::Bigbang);
        panel.send(Command::Equip(0));
        panel.wait();
        let Some(Ok(view)) = panel.view() else {
            panic!("{:?}", panel.view())
        };
        assert_eq!(view.equipped.len(), 1);
        assert_eq!(row(view, "레벨"), "10");

        // 같은 루트로 다시 붙이면 그대로다.
        panel.attach(&root, None);
        assert!(panel.view().is_some());
    }
}
