// wz-gui — CharaSim 창(#110). 원본의 능력치·장비·인벤토리 창(AfrmStat·AfrmEquip·AfrmItem)을
// egui 로 옮긴다.
//
// 계산은 `wz character` 와 MCP `character.stats` 가 쓰는 `wz_app::ops::simulate_character` 를
// 그대로 부른다. 그래서 화면의 숫자가 CLI·MCP 와 어긋나지 않는다. 장비를 바꿀 때마다 워커
// 스레드에서 처음부터 다시 착용한다(원본처럼 인벤토리에 넣고 차례로 `change_gear`).
// 원본의 UI.wz 스킨(창 테두리·슬롯 그림)은 옮기지 않는다(ADR-0008: GDI+ 픽셀 일치는 범위 밖).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::Receiver;
use wz_app::ops::{simulate_character, CharacterRequest, SimulatedCharacter, MAX_EQUIPS};
use wz_app::{ArtifactPolicy, OpContext};
use wz_avatar::FormulaVersion;
use wz_db::CharaProp;

use crate::state::AppState;

/// 인벤토리 칸 수(원본 장비 탭 한 장, `Character::TAB_SIZE`).
pub const INVENTORY_SIZE: usize = wz_avatar::TAB_SIZE;

/// 계산 중인 요청.
struct Pending {
    rx: Receiver<Result<SimulatedCharacter, String>>,
    cancel: Arc<AtomicBool>,
    /// 이 계산에 넘긴 착용 순서. 결과가 올 때 아직 같으면 결과대로 목록을 맞춘다.
    equips: Vec<i32>,
}

/// CharaSim 창 상태.
pub struct CharaSimPanelState {
    pub job: i32,
    pub level: i32,
    pub version: FormulaVersion,
    /// 인벤토리(장비 탭)에 넣은 아이템 ID.
    pub inventory: Vec<i32>,
    /// 착용 요청 순서대로 장비 ID.
    pub equips: Vec<i32>,
    /// ID 입력 칸.
    pub id_input: String,
    /// 마지막 알림.
    pub message: String,
    result: Option<Result<SimulatedCharacter, String>>,
    pending: Option<Pending>,
    /// 입력이 바뀌어 다시 계산해야 한다.
    dirty: bool,
    /// 마지막으로 계산을 맡긴 데이터 루트. 바뀌면 다시 계산한다.
    root: Option<PathBuf>,
}

impl Default for CharaSimPanelState {
    fn default() -> Self {
        Self {
            job: 0,
            level: 1,
            version: FormulaVersion::Bigbang,
            inventory: Vec::new(),
            equips: Vec::new(),
            id_input: String::new(),
            message: String::new(),
            result: None,
            pending: None,
            dirty: true,
            root: None,
        }
    }
}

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

impl CharaSimPanelState {
    /// 인벤토리에 넣는다(원본 `AfrmItem.AddItem`). 장비만, 칸이 남아 있을 때만.
    ///
    /// # Errors
    ///
    /// 장비가 아니거나 칸이 다 찼으면 알림 문장.
    pub fn add_item(&mut self, id: i32) -> Result<(), String> {
        if !is_gear_id(id) {
            return Err(format!("{id}: 장비(1xxxxxx)만 넣을 수 있습니다"));
        }
        if self.inventory.len() >= INVENTORY_SIZE {
            return Err("인벤토리에 더 이상 넣을 수 없습니다".into());
        }
        self.inventory.push(id);
        Ok(())
    }

    /// 인벤토리 `index` 칸을 착용 목록으로 옮긴다.
    ///
    /// # Errors
    ///
    /// 칸이 없거나 착용 목록이 다 찼으면 알림 문장.
    pub fn equip(&mut self, index: usize) -> Result<(), String> {
        if index >= self.inventory.len() {
            return Err("빈 칸입니다".into());
        }
        if self.equips.len() >= MAX_EQUIPS {
            return Err(format!("장비는 {MAX_EQUIPS}개까지 착용할 수 있습니다"));
        }
        let id = self.inventory.remove(index);
        self.equips.push(id);
        self.dirty = true;
        Ok(())
    }

    /// 착용 목록 `index` 를 벗어 인벤토리 끝으로 돌린다. 인벤토리가 차 있으면 버린다.
    pub fn unequip(&mut self, index: usize) {
        if index >= self.equips.len() {
            return;
        }
        let id = self.equips.remove(index);
        if self.inventory.len() < INVENTORY_SIZE {
            self.inventory.push(id);
        }
        self.dirty = true;
    }

    /// 직업·레벨·공식 버전을 바꾼다.
    pub fn set_status(&mut self, job: i32, level: i32, version: FormulaVersion) {
        if (job, level, version) != (self.job, self.level, self.version) {
            self.job = job;
            self.level = level;
            self.version = version;
            self.dirty = true;
        }
    }

    /// 계산 결과(없으면 아직 계산하지 않았거나 계산 중).
    #[must_use]
    pub fn result(&self) -> Option<&Result<SimulatedCharacter, String>> {
        self.result.as_ref()
    }

    /// 계산 중인지.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// 입력이 바뀌었으면 이전 계산을 취소하고 워커에서 다시 계산한다.
    /// 데이터 루트가 바뀌어도 다시 계산한다(이전 데이터의 결과는 버린다).
    pub fn refresh(&mut self, root: PathBuf, waker: Option<egui::Context>) {
        if self.root.as_ref() != Some(&root) {
            self.root = Some(root.clone());
            self.result = None;
            self.dirty = true;
        }
        if !self.dirty {
            return;
        }
        self.dirty = false;
        if let Some(old) = self.pending.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = crossbeam_channel::bounded(1);
        let (job, level, version, equips) =
            (self.job, self.level, self.version, self.equips.clone());
        let worker_cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let cx = OpContext::new(
                worker_cancel,
                ArtifactPolicy::new(std::env::temp_dir().join("wzcr-gui-artifacts")),
            );
            let version = match version {
                FormulaVersion::Bigbang => "bigbang",
                FormulaVersion::Chaos => "chaos",
            };
            let result = simulate_character(
                &root,
                &CharacterRequest {
                    job,
                    level,
                    version,
                    equips: &equips,
                },
                &cx,
            )
            .map_err(|err| err.message);
            let _ = tx.send(result);
            if let Some(ctx) = waker {
                ctx.request_repaint();
            }
        });
        self.pending = Some(Pending {
            rx,
            cancel,
            equips: self.equips.clone(),
        });
    }

    /// 끝난 계산을 받는다. 받았으면 `true`.
    pub fn poll(&mut self) -> bool {
        let Some(pending) = &self.pending else {
            return false;
        };
        match pending.rx.try_recv() {
            Ok(result) => {
                let requested = self.pending.take().map(|p| p.equips);
                self.accept(result, requested);
                true
            }
            Err(crossbeam_channel::TryRecvError::Empty) => false,
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                self.result = Some(Err("계산 스레드가 끝났습니다".into()));
                self.pending = None;
                true
            }
        }
    }

    /// 계산 결과를 받아 둔다. 그 사이 입력이 바뀌지 않았으면 착용 목록을 결과에 맞춘다.
    fn accept(&mut self, result: Result<SimulatedCharacter, String>, requested: Option<Vec<i32>>) {
        if let (Ok(sim), Some(requested)) = (&result, requested) {
            if !self.dirty && requested == self.equips {
                self.reconcile(sim);
            }
        }
        self.result = Some(result);
    }

    /// 원본처럼 실제로 장비 칸에 들어간 것만 착용 목록에 남긴다. 같은 칸의 다음 장비에 밀려나거나
    /// 착용하지 못한 장비는 인벤토리로 돌아간다(원본 `change_gear` 가 인벤토리에 두는 것과 같다).
    /// 그렇지 않으면 벗기를 누를 때 밀려났던 장비가 다시 착용된다.
    fn reconcile(&mut self, sim: &SimulatedCharacter) {
        let mut slots: std::collections::HashMap<i32, usize> = std::collections::HashMap::new();
        let equip = &sim.character.equip;
        for gear in equip
            .gear_slots
            .iter()
            .chain(&equip.cash_gear_slots)
            .flatten()
        {
            *slots.entry(gear.item_id).or_default() += 1;
        }
        // 같은 ID 가 여럿이면 나중에 착용한 쪽이 남는다.
        let mut kept = Vec::with_capacity(self.equips.len());
        let mut returned = Vec::new();
        for id in self.equips.iter().rev() {
            match slots.get_mut(id) {
                Some(count) if *count > 0 => {
                    *count -= 1;
                    kept.push(*id);
                }
                _ => returned.push(*id),
            }
        }
        if returned.is_empty() {
            return;
        }
        kept.reverse();
        returned.reverse();
        self.equips = kept;
        for id in &returned {
            if self.inventory.len() < INVENTORY_SIZE {
                self.inventory.push(*id);
            }
        }
        let ids: Vec<String> = returned.iter().map(ToString::to_string).collect();
        self.message = format!("착용되지 않아 인벤토리로 돌아감: {}", ids.join(", "));
    }

    /// 계산 결과를 기다린다(시험용).
    #[cfg(test)]
    fn wait(&mut self) {
        if let Some(pending) = self.pending.take() {
            let requested = Some(pending.equips);
            match pending.rx.recv() {
                Ok(result) => self.accept(result, requested),
                Err(_) => self.result = None,
            }
        }
    }
}

/// 능력치 창(AfrmStat)의 줄: `(이름, 값)`.
#[must_use]
pub fn stat_rows(sim: &SimulatedCharacter) -> Vec<(&'static str, String)> {
    let status = &sim.character.status;
    let (max, min) = sim.character.calc_attack();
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

/// 착용 요청한 장비가 실제로 어디 들어갔는지: 장비 칸이면 `Some(상태)`, 못 끼웠으면 `None`.
#[must_use]
pub fn equipped_state(sim: &SimulatedCharacter, item_id: i32) -> Option<&'static str> {
    let equip = &sim.character.equip;
    equip
        .gear_slots
        .iter()
        .chain(equip.cash_gear_slots.iter())
        .flatten()
        .find(|gear| gear.item_id == item_id)
        .map(|gear| gear.state.name())
}

fn item_name(state: &AppState, id: i32) -> String {
    state
        .string_linker
        .as_ref()
        .and_then(|linker| linker.string_eqp.get(&id))
        .map_or_else(|| id.to_string(), |sr| format!("{id} {}", sr.name))
}

/// 데이터 루트: 맵을 읽으며 잡은 루트, 없으면 `WZ_DATA_ROOT` 나 열린 파일 위의 `Data` 폴더.
fn data_root(state: &AppState) -> Option<PathBuf> {
    state
        .data_root
        .clone()
        .or_else(|| crate::async_io::canvas::find_data_root(state.archive_path.as_deref()))
}

pub fn show(ui: &mut egui::Ui, state: &AppState, panel: &mut CharaSimPanelState) {
    if panel.poll() {
        ui.ctx().request_repaint();
    }
    let Some(root) = data_root(state) else {
        ui.label("Data 폴더 안의 WZ 파일을 열거나 WZ_DATA_ROOT 를 설정하면 계산할 수 있습니다.");
        return;
    };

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
            panel.message = match panel.id_input.trim().parse::<i32>() {
                Ok(id) => panel
                    .add_item(id)
                    .map_or_else(|e| e, |()| format!("{id} 추가")),
                Err(_) => "숫자 ID 를 넣으세요".into(),
            };
        }
        let selected = state.selected.as_deref().and_then(item_id_from_path);
        if ui
            .add_enabled(selected.is_some(), egui::Button::new("선택한 아이템 추가"))
            .on_hover_text("트리에서 고른 장비 이미지(예: 01002140.img)를 인벤토리에 넣습니다")
            .clicked()
        {
            if let Some(id) = selected {
                panel.message = panel
                    .add_item(id)
                    .map_or_else(|e| e, |()| format!("{id} 추가"));
            }
        }
    });
    if !panel.message.is_empty() {
        ui.label(&panel.message);
    }

    ui.columns(3, |cols| {
        cols[0].strong(format!(
            "인벤토리 ({}/{INVENTORY_SIZE})",
            panel.inventory.len()
        ));
        let mut equip_at = None;
        let mut remove_at = None;
        egui::ScrollArea::vertical()
            .id_salt("chara_sim_inventory")
            .max_height(260.0)
            .show(&mut cols[0], |ui| {
                for (index, id) in panel.inventory.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("착용").clicked() {
                            equip_at = Some(index);
                        }
                        if ui.small_button("버리기").clicked() {
                            remove_at = Some(index);
                        }
                        ui.label(item_name(state, *id));
                    });
                }
            });
        if let Some(index) = equip_at {
            if let Err(error) = panel.equip(index) {
                panel.message = error;
            }
        } else if let Some(index) = remove_at {
            panel.inventory.remove(index);
        }

        cols[1].strong(format!("장비 ({})", panel.equips.len()));
        let mut unequip_at = None;
        egui::ScrollArea::vertical()
            .id_salt("chara_sim_equips")
            .max_height(260.0)
            .show(&mut cols[1], |ui| {
                for (index, id) in panel.equips.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("벗기").clicked() {
                            unequip_at = Some(index);
                        }
                        let state_text = match panel.result() {
                            Some(Ok(sim)) => equipped_state(sim, *id).unwrap_or("착용 실패"),
                            _ => "",
                        };
                        ui.label(format!("{} {state_text}", item_name(state, *id)));
                    });
                }
            });
        if let Some(index) = unequip_at {
            panel.unequip(index);
        }

        cols[2].strong("능력치");
        match panel.result() {
            None => {
                cols[2].label("계산 중…");
            }
            Some(Err(error)) => {
                cols[2].colored_label(egui::Color32::RED, error);
            }
            Some(Ok(sim)) => {
                egui::ScrollArea::vertical()
                    .id_salt("chara_sim_stats")
                    .max_height(260.0)
                    .show(&mut cols[2], |ui| {
                        egui::Grid::new("chara_sim_stat_grid")
                            .num_columns(2)
                            .striped(true)
                            .show(ui, |ui| {
                                for (name, value) in stat_rows(sim) {
                                    ui.label(name);
                                    ui.label(value);
                                    ui.end_row();
                                }
                            });
                        let sets: Vec<_> = sim
                            .sets
                            .iter()
                            .filter(|set| set.current_count > 0)
                            .collect();
                        if !sets.is_empty() {
                            ui.separator();
                            ui.strong("세트 효과");
                            for set in sets {
                                let name = set
                                    .set_item_name
                                    .clone()
                                    .unwrap_or_else(|| set.set_item_id.to_string());
                                ui.label(format!("{name} ({}개)", set.current_count));
                            }
                        }
                        for failure in &sim.failures {
                            ui.colored_label(egui::Color32::YELLOW, failure);
                        }
                    });
            }
        }
    });

    panel.refresh(root, Some(ui.ctx().clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            item_id_from_path("/Map/Map0/000010000.img/12"),
            Some(10_000)
        );
        assert_eq!(item_id_from_path(""), None);
    }

    #[test]
    fn inventory_and_equips_move_items_back_and_forth() {
        let mut panel = CharaSimPanelState::default();
        assert!(panel.add_item(2_000_000).is_err());
        panel.add_item(1_000_000).unwrap();
        panel.add_item(1_040_000).unwrap();
        panel.dirty = false;
        panel.equip(1).unwrap();
        assert!(panel.dirty);
        assert_eq!(
            (panel.inventory.clone(), panel.equips.clone()),
            (vec![1_000_000], vec![1_040_000])
        );
        assert!(panel.equip(5).is_err());
        panel.unequip(0);
        assert_eq!(panel.inventory, vec![1_000_000, 1_040_000]);
        assert!(panel.equips.is_empty());
        for _ in panel.inventory.len()..INVENTORY_SIZE {
            panel.add_item(1_000_000).unwrap();
        }
        assert!(panel.add_item(1_000_000).is_err());

        panel.dirty = false;
        panel.set_status(0, 1, FormulaVersion::Bigbang);
        assert!(!panel.dirty, "같은 값이면 다시 계산하지 않는다");
        panel.set_status(100, 30, FormulaVersion::Chaos);
        assert!(panel.dirty);
    }

    #[test]
    fn equipping_matches_the_character_stats_op() {
        // `character.stats` 시험과 같은 합성 데이터: 모자 01000000(STR 3·DEX 1·LUK 2, 요구 레벨 10).
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Data");
        let wz = data.join("Character/Cap/Cap_000.wz");
        std::fs::create_dir_all(wz.parent().unwrap()).unwrap();
        std::fs::write(&wz, corpus_builder::props_pkg1()).unwrap();

        let mut panel = CharaSimPanelState::default();
        panel.add_item(1_000_000).unwrap();
        panel.add_item(1_999_999).unwrap();
        panel.equip(0).unwrap();
        panel.equip(0).unwrap();
        panel.set_status(0, 10, FormulaVersion::Bigbang);
        panel.refresh(data.clone(), None);
        panel.wait();
        let sim = panel.result().unwrap().as_ref().unwrap();
        assert_eq!(equipped_state(sim, 1_000_000), Some("enable"));
        assert_eq!(equipped_state(sim, 1_999_999), None);
        assert_eq!(sim.failures, ["1999999: 장비 이미지를 찾지 못했습니다"]);
        // 착용하지 못한 장비는 인벤토리로 돌아간다.
        assert_eq!(panel.equips, vec![1_000_000]);
        assert_eq!(panel.inventory, vec![1_999_999]);
        let rows = stat_rows(sim);
        let row = |name: &str| rows.iter().find(|(n, _)| *n == name).unwrap().1.clone();
        assert_eq!(row("레벨"), "10");
        assert_eq!(row("STR"), sim.character.status.strength.format_sum());
        assert_eq!(sim.character.status.strength.gear_add, 3);

        // 같은 칸에 두 번 끼우면 앞의 것이 밀려나 인벤토리로 돌아가고, 벗기면 칸이 빈다.
        panel.add_item(1_000_000).unwrap();
        panel.equip(1).unwrap();
        assert_eq!(panel.equips, vec![1_000_000, 1_000_000]);
        panel.refresh(data.clone(), None);
        panel.wait();
        assert_eq!(panel.equips, vec![1_000_000]);
        assert_eq!(panel.inventory, vec![1_999_999, 1_000_000]);

        // 벗으면 다시 계산하고 장비 능력치가 빠진다.
        panel.unequip(0);
        panel.refresh(data.clone(), None);
        panel.wait();
        let sim = panel.result().unwrap().as_ref().unwrap();
        assert_eq!(sim.character.status.strength.gear_add, 0);
        assert!(panel.equips.is_empty());

        // 데이터 루트가 바뀌면 입력이 같아도 다시 계산한다.
        panel.refresh(dir.path().join("Other"), None);
        assert!(panel.busy());
        assert!(panel.result().is_none(), "이전 데이터의 결과는 버린다");
        panel.wait();
        assert!(matches!(panel.result(), Some(Err(_))));
    }

    #[test]
    fn a_missing_root_reports_an_error() {
        let mut panel = CharaSimPanelState::default();
        panel.refresh(PathBuf::from("/nonexistent/wz-data-root"), None);
        assert!(panel.busy());
        panel.wait();
        assert!(matches!(panel.result(), Some(Err(_))));
        // 다시 부르면 바뀐 것이 없으므로 계산하지 않는다.
        panel.refresh(PathBuf::from("/nonexistent/wz-data-root"), None);
        assert!(!panel.busy());
    }
}
