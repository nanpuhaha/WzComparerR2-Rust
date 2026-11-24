//! Inspectors for MapleStory Mob, NPC, and Quest domain entities.
//!
//! Provides dedicated inspection panels with formatted stats, badges,
//! actions/animations, requirements, rewards, and raw property tables.

use eframe::egui::{Color32, Frame, Grid, RichText, ScrollArea, Stroke, Ui};
use wz_core::node::NodeId;
use wz_core::tree::Tree;
use wz_model::{DialogueScript, Mob, Npc, Quest, ScriptSegment};

use crate::state::ExplorerState;
use crate::viewport::CanvasViewport;

/// Finds the nearest parent or current node representing a domain entity (.img or numeric ID).
pub fn find_entity_node(tree: &Tree, start_node: NodeId) -> NodeId {
    let mut curr = start_node;
    loop {
        let text = &tree.get(curr).text;
        if text.ends_with(".img") || text.parse::<u32>().is_ok() {
            return curr;
        }
        match tree.get(curr).parent {
            Some(p) if p != curr => curr = p,
            _ => return start_node,
        }
    }
}

/// Render the Monster (Mob.wz) inspector panel.
pub fn render_mob_inspector(
    ui: &mut Ui,
    state: &mut ExplorerState,
    _viewport: &mut CanvasViewport,
) {
    ScrollArea::vertical().show(ui, |ui| {
        let node_id = match state.selected_node {
            Some(n) => n,
            None => {
                ui.add_space(20.0);
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("몬스터(.img) 노드를 선택하거나 WZ 트리를 확인하십시오.")
                            .color(Color32::from_rgb(160, 160, 170)),
                    );
                });
                return;
            }
        };

        let st_arc = match state.structure.clone() {
            Some(s) => s,
            None => return,
        };

        let st_guard = match st_arc.read() {
            Ok(g) => g,
            Err(_) => return,
        };

        let entity_node = find_entity_node(&st_guard.tree, node_id);
        let mob = match Mob::from_wz_node(&st_guard.tree, entity_node, None) {
            Ok(m) => m,
            Err(_) => {
                ui.add_space(20.0);
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("선택된 노드는 몬스터(Mob.wz) 데이터가 아닙니다.")
                            .color(Color32::from_rgb(180, 120, 120)),
                    );
                });
                return;
            }
        };

        // Header
        let mob_name = mob
            .name
            .clone()
            .unwrap_or_else(|| format!("Mob #{}", mob.id));

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new(format!("👾 {} (ID: {:07})", mob_name, mob.id))
                    .color(Color32::from_rgb(255, 180, 60)),
            );

            if mob.boss {
                ui.colored_label(Color32::from_rgb(255, 80, 80), " [BOSS] ");
            }
            if mob.undead {
                ui.colored_label(Color32::from_rgb(180, 100, 255), " [언데드] ");
            }
            if mob.first_attack {
                ui.colored_label(Color32::from_rgb(255, 140, 0), " [선공] ");
            }
            if mob.body_attack {
                ui.colored_label(Color32::from_rgb(255, 220, 50), " [몸체공격] ");
            }
        });

        if let Some(ref desc) = mob.desc {
            ui.label(RichText::new(desc).color(Color32::from_rgb(180, 180, 190)));
        }

        ui.separator();

        // Stats Grid
        ui.heading("📊 기본 능력치 (Stats)");
        ui.add_space(4.0);

        Grid::new("mob_stats_grid")
            .striped(true)
            .min_col_width(120.0)
            .show(ui, |ui| {
                ui.label("레벨 (Level):");
                ui.label(RichText::new(format!("Lv. {}", mob.level)).strong());

                ui.label("경험치 (EXP):");
                ui.label(
                    RichText::new(format!("{}", mob.exp)).color(Color32::from_rgb(100, 220, 100)),
                );
                ui.end_row();

                ui.label("최대 HP:");
                ui.label(
                    RichText::new(format!("{}", mob.max_hp))
                        .color(Color32::from_rgb(255, 100, 100)),
                );

                ui.label("최대 MP:");
                ui.label(
                    RichText::new(format!("{}", mob.max_mp))
                        .color(Color32::from_rgb(100, 180, 255)),
                );
                ui.end_row();

                ui.label("물리 공격력 (PAD):");
                ui.label(format!("{}", mob.pad));

                ui.label("물리 방어력 (PDD):");
                ui.label(format!("{}", mob.pdd));
                ui.end_row();

                ui.label("마법 공격력 (MAD):");
                ui.label(format!("{}", mob.mad));

                ui.label("마법 방어력 (MDD):");
                ui.label(format!("{}", mob.mdd));
                ui.end_row();

                ui.label("명중치 (ACC):");
                ui.label(format!("{}", mob.acc));

                ui.label("회피치 (EVA):");
                ui.label(format!("{}", mob.eva));
                ui.end_row();

                ui.label("이동 속도 (Speed):");
                ui.label(format!("{}", mob.speed));

                ui.label("비행 속도 (FlySpeed):");
                if let Some(fs) = mob.fly_speed {
                    ui.label(format!("{fs}"));
                } else {
                    ui.label("-");
                }
                ui.end_row();

                if let Some(ref elem) = mob.elem_attr {
                    ui.label("속성 내성 (elemAttr):");
                    ui.label(RichText::new(elem).color(Color32::from_rgb(220, 180, 100)));
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                }

                if let Some(link_id) = mob.link {
                    ui.label("리소스 링크 (Link):");
                    ui.label(RichText::new(format!("{:07}", link_id)).monospace());
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                }
            });

        ui.add_space(12.0);

        // Actions & Motions
        ui.heading("🎬 액션 / 모션 (Actions)");
        ui.add_space(4.0);

        if mob.actions.is_empty() {
            ui.label("가용한 애니메이션 액션이 없습니다.");
        } else {
            ui.horizontal_wrapped(|ui| {
                for act in &mob.actions {
                    if ui.button(format!("▶ {act}")).clicked() {
                        // Switch active canvas or preview if possible
                        if let Some(act_node) = st_guard.tree.child(entity_node, act) {
                            if let Some(f0) = st_guard.tree.child(act_node, "0") {
                                state.select_node(f0);
                            }
                        }
                    }
                }
            });
        }

        ui.add_space(12.0);

        // Raw Properties Collapsing Header
        ui.collapsing("⚙️ 원본 속성 (Raw Info)", |ui| {
            Grid::new("mob_raw_info_grid")
                .striped(true)
                .min_col_width(150.0)
                .show(ui, |ui| {
                    let mut keys: Vec<_> = mob.raw_info.keys().collect();
                    keys.sort();
                    for k in keys {
                        ui.label(k);
                        if let Some(v) = mob.raw_info.get(k) {
                            ui.label(format!("{:?}", v));
                        }
                        ui.end_row();
                    }
                });
        });
    });
}

/// Render the Non-Playable Character (Npc.wz) inspector panel.
pub fn render_npc_inspector(
    ui: &mut Ui,
    state: &mut ExplorerState,
    _viewport: &mut CanvasViewport,
) {
    ScrollArea::vertical().show(ui, |ui| {
        let node_id = match state.selected_node {
            Some(n) => n,
            None => {
                ui.add_space(20.0);
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("NPC(.img) 노드를 선택하거나 WZ 트리를 확인하십시오.")
                            .color(Color32::from_rgb(160, 160, 170)),
                    );
                });
                return;
            }
        };

        let st_arc = match state.structure.clone() {
            Some(s) => s,
            None => return,
        };

        let st_guard = match st_arc.read() {
            Ok(g) => g,
            Err(_) => return,
        };

        let entity_node = find_entity_node(&st_guard.tree, node_id);
        let npc = match Npc::from_wz_node(&st_guard.tree, entity_node, None) {
            Ok(n) => n,
            Err(_) => {
                ui.add_space(20.0);
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("선택된 노드는 NPC(Npc.wz) 데이터가 아닙니다.")
                            .color(Color32::from_rgb(180, 120, 120)),
                    );
                });
                return;
            }
        };

        // Header
        let npc_name = npc
            .name
            .clone()
            .unwrap_or_else(|| format!("NPC #{}", npc.id));

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new(format!("👤 {} (ID: {})", npc_name, npc.id))
                    .color(Color32::from_rgb(100, 200, 255)),
            );

            if let Some(ref func) = npc.func {
                ui.colored_label(Color32::from_rgb(140, 220, 140), format!("[{func}]"));
            }
        });

        if let Some(ref desc) = npc.desc {
            ui.label(RichText::new(desc).color(Color32::from_rgb(180, 180, 190)));
        }

        ui.separator();

        // Info Table
        ui.heading("📋 NPC 메타데이터 (Metadata)");
        ui.add_space(4.0);

        Grid::new("npc_meta_grid")
            .striped(true)
            .min_col_width(120.0)
            .show(ui, |ui| {
                ui.label("대화 스크립트 (Script):");
                if let Some(ref sc) = npc.script {
                    ui.label(
                        RichText::new(sc)
                            .color(Color32::from_rgb(255, 200, 100))
                            .monospace(),
                    );
                } else {
                    ui.label("-");
                }
                ui.end_row();

                ui.label("창고 보관료 (TrunkPut):");
                if let Some(tp) = npc.trunk_put {
                    ui.label(format!("{tp} 메소"));
                } else {
                    ui.label("-");
                }
                ui.end_row();

                ui.label("리소스 링크 (Link):");
                if let Some(l) = npc.link {
                    ui.label(format!("{l}"));
                } else {
                    ui.label("-");
                }
                ui.end_row();
            });

        ui.add_space(12.0);

        // Actions
        ui.heading("🎬 액션 / 모션 (Actions)");
        ui.add_space(4.0);

        if npc.actions.is_empty() {
            ui.label("가용한 애니메이션 액션이 없습니다.");
        } else {
            ui.horizontal_wrapped(|ui| {
                for act in &npc.actions {
                    if ui.button(format!("▶ {act}")).clicked() {
                        if let Some(act_node) = st_guard.tree.child(entity_node, act) {
                            if let Some(f0) = st_guard.tree.child(act_node, "0") {
                                state.select_node(f0);
                            }
                        }
                    }
                }
            });
        }

        ui.add_space(12.0);

        // Dialogue Interaction Simulator
        render_npc_dialogue_simulator(ui, state, &npc, &st_guard.tree, entity_node);

        ui.add_space(12.0);

        // Raw Properties
        ui.collapsing("⚙️ 원본 속성 (Raw Info)", |ui| {
            Grid::new("npc_raw_info_grid")
                .striped(true)
                .min_col_width(150.0)
                .show(ui, |ui| {
                    let mut keys: Vec<_> = npc.raw_info.keys().collect();
                    keys.sort();
                    for k in keys {
                        ui.label(k);
                        if let Some(v) = npc.raw_info.get(k) {
                            ui.label(format!("{:?}", v));
                        }
                        ui.end_row();
                    }
                });
        });
    });
}

/// Render the interactive NPC dialogue script inspector and branch simulator.
pub fn render_npc_dialogue_simulator(
    ui: &mut Ui,
    state: &mut ExplorerState,
    npc: &Npc,
    tree: &Tree,
    entity_node: NodeId,
) {
    ui.heading("💬 대화 인터랙션 시뮬레이터 (Dialogue Interaction Simulator)");
    ui.add_space(4.0);

    // Build dialogue script from WZ say child nodes, script property, or default fallback
    let mut raw_pages: Vec<String> = Vec::new();
    if let Some(say_node) = tree.child(entity_node, "say") {
        for &child_id in &tree.get(say_node).children {
            if let Some(ref val) = tree.get(child_id).value {
                if let Some(s) = wz_model::util::value_as_str(val) {
                    raw_pages.push(s.to_string());
                }
            }
        }
    }

    let script = if !raw_pages.is_empty() {
        let refs: Vec<&str> = raw_pages.iter().map(|s| s.as_str()).collect();
        DialogueScript::parse_multipage(&refs, Some(npc.id))
    } else {
        let default_body = if let Some(ref sc) = npc.script {
            format!(
                "안녕하세요, #b#h 0##k님! 저는 #r{}#k입니다.\n스크립트 식별자: #e{}#n\n#L0#1. 마을에 대해 묻는다.#l\n#L1#2. 퀘스트를 요청한다.#l\n#L2#3. 대화를 종료한다.#l",
                npc.name.as_deref().unwrap_or("NPC"),
                sc
            )
        } else {
            format!(
                "안녕하세요, #b#h 0##k님! 저는 #r{}#k입니다.\n#d{}#k\n#L0#1. 말을 건넨다.#l\n#L1#2. 소지품을 정리한다.#l\n#L2#3. 떠난다.#l",
                npc.name.as_deref().unwrap_or("NPC"),
                npc.desc.as_deref().unwrap_or("즐거운 메이플 월드의 하루가 되시길 바랍니다.")
            )
        };
        DialogueScript::parse_raw(&default_body)
    };

    let total_pages = script.pages.len();
    let curr_page_idx = state
        .dialogue_session
        .current_page
        .min(total_pages.saturating_sub(1));

    // Simulation control toolbar
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "페이지: {curr} / {total_pages}",
                curr = curr_page_idx + 1
            ))
            .strong()
            .color(Color32::from_rgb(180, 220, 255)),
        );

        if !state.dialogue_session.history.is_empty() && ui.button("◀ 이전 (Back)").clicked() {
            state.dialogue_session.go_back();
        }

        if ui.button("🔄 처음으로 (Reset)").clicked() {
            state.dialogue_session.reset();
        }

        ui.add(
            eframe::egui::Slider::new(&mut state.player_context.level, 1..=200).text("모의 레벨"),
        );
    });

    ui.add_space(4.0);

    // Dialogue Balloon View
    Frame::NONE
        .fill(Color32::from_rgb(30, 32, 40))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 70, 90)))
        .inner_margin(10.0)
        .corner_radius(6.0)
        .show(ui, |ui| {
            if let Some(page) = script.pages.get(curr_page_idx) {
                // Speaker header
                let speaker_name = npc
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("NPC #{}", npc.id));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("👤 {speaker_name}"))
                            .strong()
                            .color(Color32::from_rgb(255, 200, 100)),
                    );
                });
                ui.separator();

                // Rich text segments
                ui.horizontal_wrapped(|ui| {
                    for seg in &page.segments {
                        match seg {
                            ScriptSegment::Text { text, style } => {
                                let mut rt = RichText::new(text).color(Color32::from_rgb(
                                    style.color_rgb[0],
                                    style.color_rgb[1],
                                    style.color_rgb[2],
                                ));
                                if style.bold {
                                    rt = rt.strong();
                                }
                                ui.label(rt);
                            }
                            ScriptSegment::PlayerName => {
                                ui.colored_label(Color32::from_rgb(80, 200, 255), "[모험가]");
                            }
                            ScriptSegment::ItemIcon { item_id } => {
                                ui.colored_label(
                                    Color32::from_rgb(255, 200, 80),
                                    format!("[아이콘 #{item_id}]"),
                                );
                            }
                            ScriptSegment::MapName { map_id } => {
                                ui.colored_label(
                                    Color32::from_rgb(140, 220, 140),
                                    format!("[맵 #{map_id}]"),
                                );
                            }
                            ScriptSegment::MobName { mob_id } => {
                                ui.colored_label(
                                    Color32::from_rgb(255, 120, 120),
                                    format!("[몬스터 #{mob_id}]"),
                                );
                            }
                            ScriptSegment::ItemName { item_id } => {
                                ui.colored_label(
                                    Color32::from_rgb(240, 200, 100),
                                    format!("[아이템 #{item_id}]"),
                                );
                            }
                            ScriptSegment::ItemCount { item_id } => {
                                ui.colored_label(
                                    Color32::from_rgb(180, 180, 180),
                                    format!("[수량 #{item_id}]"),
                                );
                            }
                        }
                    }
                });

                // Interactive choices
                if !page.choices.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new("선택지:").color(Color32::from_rgb(160, 160, 180)));

                    let mut clicked_choice_id = None;
                    for choice in &page.choices {
                        let can_pick = state
                            .dialogue_session
                            .can_select_choice(choice, Some(&state.player_context));
                        let btn = ui.add_enabled(
                            can_pick,
                            eframe::egui::Button::new(
                                RichText::new(format!("🔘 {}", choice.label)).color(if can_pick {
                                    Color32::from_rgb(120, 200, 255)
                                } else {
                                    Color32::from_rgb(100, 100, 110)
                                }),
                            ),
                        );
                        if btn.clicked() {
                            clicked_choice_id = Some(choice.id);
                        }
                    }

                    if let Some(cid) = clicked_choice_id {
                        let _ = state.dialogue_session.select_choice(
                            &script,
                            cid,
                            Some(&state.player_context),
                        );
                    }
                }
            } else {
                ui.label("대화 페이지 데이터가 없습니다.");
            }
        });

    // Dialogue State Machine Flowchart Tree
    ui.add_space(6.0);
    ui.collapsing(
        "🗺️ 대화 분기 흐름도 (Dialogue Flow Tree)",
        |ui| {
            for (i, page) in script.pages.iter().enumerate() {
                let is_current = i == curr_page_idx;
                ui.horizontal(|ui| {
                    let mark = if is_current { "👉" } else { "  " };
                    let choice_cnt = page.choices.len();
                    ui.label(
                        RichText::new(format!("{mark} [Page {i}] (선택지: {choice_cnt}개)"))
                            .strong()
                            .color(if is_current {
                                Color32::from_rgb(255, 200, 80)
                            } else {
                                Color32::from_rgb(160, 160, 170)
                            }),
                    );

                    for choice in &page.choices {
                        let target_str = match choice.target_page {
                            Some(tp) => format!("──(선택지 {})──> [Page {tp}]", choice.id),
                            None => format!("──(선택지 {})──> [다음/종료]", choice.id),
                        };
                        ui.colored_label(Color32::from_rgb(120, 180, 220), target_str);
                    }
                });
            }
        },
    );
}

/// Render the Quest (Quest.wz) inspector panel.
pub fn render_quest_inspector(ui: &mut Ui, state: &mut ExplorerState) {
    ScrollArea::vertical().show(ui, |ui| {
        let node_id = match state.selected_node {
            Some(n) => n,
            None => {
                ui.add_space(20.0);
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("퀘스트 노드를 선택하거나 WZ 트리를 확인하십시오.")
                            .color(Color32::from_rgb(160, 160, 170)),
                    );
                });
                return;
            }
        };

        let st_arc = match state.structure.clone() {
            Some(s) => s,
            None => return,
        };

        let st_guard = match st_arc.read() {
            Ok(g) => g,
            Err(_) => return,
        };

        let entity_node = find_entity_node(&st_guard.tree, node_id);
        let quest = match Quest::from_wz_node(&st_guard.tree, entity_node, None) {
            Ok(q) => q,
            Err(_) => {
                ui.add_space(20.0);
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("선택된 노드는 퀘스트(Quest.wz) 데이터가 아닙니다.")
                            .color(Color32::from_rgb(180, 120, 120)),
                    );
                });
                return;
            }
        };

        // Header
        let q_name = quest
            .name
            .clone()
            .unwrap_or_else(|| format!("Quest #{}", quest.id));

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new(format!("📜 {} (ID: {})", q_name, quest.id))
                    .color(Color32::from_rgb(255, 215, 0)),
            );

            if quest.auto_start {
                ui.colored_label(Color32::from_rgb(100, 200, 100), "[자동시작]");
            }
            if quest.auto_complete {
                ui.colored_label(Color32::from_rgb(100, 200, 255), "[자동완료]");
            }
        });

        if let Some(ref p) = quest.parent {
            ui.label(
                RichText::new(format!("카테고리: {p}")).color(Color32::from_rgb(180, 180, 190)),
            );
        }

        ui.separator();

        // Level & Timing Grid
        ui.heading("📌 기본 정보 (Overview)");
        ui.add_space(4.0);

        Grid::new("quest_overview_grid")
            .striped(true)
            .min_col_width(120.0)
            .show(ui, |ui| {
                ui.label("시작 가능 레벨:");
                if let Some(max) = quest.max_level {
                    ui.label(format!("Lv. {} ~ Lv. {}", quest.min_level, max));
                } else {
                    ui.label(format!("Lv. {} 이상", quest.min_level));
                }
                ui.end_row();

                ui.label("지역 코드 (Area):");
                if let Some(a) = quest.area {
                    ui.label(format!("{a}"));
                } else {
                    ui.label("-");
                }
                ui.end_row();

                ui.label("제한 시간:");
                if let Some(t) = quest.time_limit {
                    ui.label(format!("{t}초"));
                } else {
                    ui.label("없음");
                }
                ui.end_row();
            });

        ui.add_space(12.0);

        // Check Requirements
        ui.heading("🎯 수행 및 완료 조건 (Requirements)");
        ui.add_space(4.0);

        ui.group(|ui| {
            ui.label(RichText::new("시작 조건 (Check/0):").strong());
            if let Some(npc_id) = quest.check_start.npc {
                ui.label(format!("• 시작 NPC: {}", npc_id));
            }
            if !quest.check_start.jobs.is_empty() {
                ui.label(format!("• 필요 직업군: {:?}", quest.check_start.jobs));
            }
            if !quest.check_start.quests.is_empty() {
                ui.label(format!("• 선행 퀘스트: {:?}", quest.check_start.quests));
            }
            if !quest.check_start.items.is_empty() {
                for (item_id, count) in &quest.check_start.items {
                    ui.label(format!("• 필요 아이템: ID {} ({}개)", item_id, count));
                }
            }

            ui.add_space(6.0);
            ui.label(RichText::new("완료 조건 (Check/1):").strong());
            if let Some(npc_id) = quest.check_end.npc {
                ui.label(format!("• 완료 NPC: {}", npc_id));
            }
            if !quest.check_end.mobs.is_empty() {
                for (mob_id, count) in &quest.check_end.mobs {
                    ui.label(
                        RichText::new(format!("• 처치 몬스터: ID {} ({}마리)", mob_id, count))
                            .color(Color32::from_rgb(255, 120, 120)),
                    );
                }
            }
            if !quest.check_end.items.is_empty() {
                for (item_id, count) in &quest.check_end.items {
                    ui.label(
                        RichText::new(format!("• 수집 아이템: ID {} ({}개)", item_id, count))
                            .color(Color32::from_rgb(120, 200, 255)),
                    );
                }
            }
        });

        ui.add_space(12.0);

        // Rewards
        ui.heading("🎁 완료 보상 (Rewards)");
        ui.add_space(4.0);

        ui.group(|ui| {
            if quest.act_end.exp > 0 {
                ui.label(
                    RichText::new(format!("• 경험치: +{} EXP", quest.act_end.exp))
                        .color(Color32::from_rgb(100, 220, 100)),
                );
            }
            if quest.act_end.meso > 0 {
                ui.label(
                    RichText::new(format!("• 메소: +{} 메소", quest.act_end.meso))
                        .color(Color32::from_rgb(255, 215, 0)),
                );
            }
            if quest.act_end.fame != 0 {
                ui.label(format!("• 인기도: {:+} ", quest.act_end.fame));
            }
            if !quest.act_end.items.is_empty() {
                for (item_id, count) in &quest.act_end.items {
                    ui.label(format!("• 보상 아이템: ID {} ({}개)", item_id, count));
                }
            }
            if quest.act_end.exp == 0
                && quest.act_end.meso == 0
                && quest.act_end.fame == 0
                && quest.act_end.items.is_empty()
            {
                ui.label("보상 데이터가 없습니다.");
            }
        });

        ui.add_space(12.0);

        // Raw Properties
        ui.collapsing("⚙️ 원본 속성 (Raw Info)", |ui| {
            Grid::new("quest_raw_info_grid")
                .striped(true)
                .min_col_width(150.0)
                .show(ui, |ui| {
                    let mut keys: Vec<_> = quest.raw_info.keys().collect();
                    keys.sort();
                    for k in keys {
                        ui.label(k);
                        if let Some(v) = quest.raw_info.get(k) {
                            ui.label(format!("{:?}", v));
                        }
                        ui.end_row();
                    }
                });
        });
    });
}
