use crate::async_io;
use crate::panels::{
    catalog, chara_sim, compare, config, help_tooltip, inspector, lua_console, lua_editor, network,
    options, overlay_panel, patcher, query, skill_export, tree_panel, unity_panel, updater,
    viewport, world_archive,
};
use crate::state::AppState;

#[derive(Default)]
pub struct PocApp {
    state: AppState,
    compare: compare::ComparePanelState,
    patcher: patcher::PatcherPanelState,
    config: config::ConfigPanelState,
    help_tooltip: help_tooltip::HelpTooltipPanelState,
    query: query::QueryPanelState,
    world_archive: world_archive::WorldArchivePanelState,
    updater: updater::UpdaterPanelState,
    skill_export: skill_export::SkillExportState,
    network: network::NetworkPanelState,
    chara_sim: chara_sim::CharaSimPanelState,
    overlay: overlay_panel::OverlayPanelState,
    lua_console: lua_console::LuaConsolePanelState,
    unity: unity_panel::UnityPanelState,
    /// 메인 트리에서 Unity 마디를 골라 Unity 묶음을 펼쳐야 하는지(한 번).
    unity_show: bool,
    about_open: bool,
    /// 데몬 상태 상세 창(#186).
    daemon_window_open: bool,
    /// 데몬에 붙기를 시작했는지(한 번). 스모크 모드에서는 붙지 않는다.
    daemon_started: bool,
    options: options::OptionsState,
    pub smoke: Option<crate::SmokeConfig>,
    smoke_phase: u8, // 0=open, 1=wait load, 2=load map, 3=render+save, 4=done
    smoke_wait_frames: u32,
}

impl eframe::App for PocApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // 켜질 때 데몬에 붙거나 띄운다(#183). GUI 를 닫아도 데몬은 남아 에이전트가 계속 쓴다.
        if !self.daemon_started {
            self.daemon_started = true;
            self.state.ops.set_waker(ui.ctx());
            if self.smoke.is_none() {
                self.state.ops.start_daemon();
            }
        }
        // Unity 패널과 메인 트리가 같은 연산 창구(데몬 연결·엔진)를 쓴다.
        self.unity.share_ops(&self.state.ops);
        // 원본처럼 시작할 때 Setting.config 의 정렬 옵션을 읽는다.
        if self.options.ensure_loaded() {
            self.state.tree_sort = self.options.applied.tree_sort();
            self.state.open_api_key = self.options.applied.open_api_key.clone();
        }
        // 스모크 모드
        if let Some(cfg) = self.smoke.clone() {
            match self.smoke_phase {
                0 => {
                    // 파일 열기
                    async_io::open_file_dialog_with_path(&mut self.state, cfg.wz_path.clone());
                    self.smoke_phase = 1;
                }
                1 => {
                    async_io::poll_load_result(&mut self.state, ui.ctx());
                    async_io::poll_map_images(&mut self.state, ui.ctx());
                    async_io::poll_ops(&mut self.state, ui.ctx());
                    self.smoke_wait_frames += 1;
                    if self.state.tree.is_some() {
                        self.smoke_phase = 2;
                    } else if self.smoke_wait_frames > 300 {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                2 => {
                    async_io::load_map_by_path(&mut self.state);
                    // 동기적으로 이미지 로딩 완료를 기다린다 (스모크 모드 전용)
                    let mut waited = 0u32;
                    while self.state.map_images_rx.is_some() && waited < 3000 {
                        async_io::poll_map_images(&mut self.state, ui.ctx());
                        waited += 1;
                    }
                    // 첫 이미지에 미니맵이 없으면 미니맵이 있는 맵으로 바꾼다.
                    crate::offscreen::ensure_smoke_minimap_map(&mut self.state);
                    println!(
                        "SMOKE OK: map loaded={} minimap={}",
                        self.state.current_map.is_some(),
                        self.state.map_minimap.is_some(),
                    );
                    self.smoke_phase = 3;
                }
                3 => {
                    // 뷰포트 렌더 (texture 생성)
                    viewport::show(ui, &mut self.state);
                    // 아바타 렌더도 스모크에 포함한다
                    if self.state.avatar_image.is_none() {
                        async_io::load_avatar_body(&mut self.state);
                    }
                    if self.state.avatar_image.is_some() && self.state.avatar_rendered.is_none() {
                        async_io::render_avatar_body(&mut self.state);
                    }
                    // texture 가 생겼으면 성공으로 간주하고 종료한다.
                    if self.state.viewport_texture.is_some() {
                        println!("SMOKE OK: viewport texture produced");
                        if self.state.avatar_rendered.is_some() {
                            println!("SMOKE OK: avatar rendered");
                        }
                        let (tokens, colored, colors) =
                            lua_editor::summary(lua_editor::DEFAULT_SCRIPT);
                        let lines = lua_editor::gutter_text(lua_editor::DEFAULT_SCRIPT)
                            .split('\n')
                            .count();
                        let cursor = lua_editor::cursor_status(lua_editor::DEFAULT_SCRIPT, 8);
                        println!(
                            "SMOKE OK: lua highlight tokens={tokens} colored={colored} colors={colors}"
                        );
                        println!("SMOKE OK: lua editor lines={lines} cursor={cursor}");
                        // 콘솔 실행 모델(검증된 wz_lua 샌드박스) 스모크.
                        if let Some(mut sb) = lua_console::new_sandbox() {
                            let outcome = lua_console::execute(&mut sb, "return 1+2, 'lua'");
                            match outcome {
                                lua_console::ExecutionOutcome::Values(values) => println!(
                                    "SMOKE OK: lua console values={} [{}]",
                                    values.len(),
                                    values.join(", ")
                                ),
                                lua_console::ExecutionOutcome::Error(e) => {
                                    println!("SMOKE FAIL: lua console {e}")
                                }
                            }
                            lua_console::execute(&mut sb, "env:WriteLine('hi {0}', 'lua')");
                            println!("SMOKE OK: lua env output={}", sb.drain_output().trim_end());
                            // 미니맵/월드맵 순수 기하 검증 (실데이터).
                            match crate::offscreen::map_ui_smoke(&mut self.state) {
                                Ok(lines) => {
                                    for line in lines {
                                        println!("{line}");
                                    }
                                }
                                Err(error) => println!("SMOKE FAIL: map ui {error}"),
                            }
                        }
                        // EasyCompare: 자신을 비교해 HTML 0건 출력 스모크.
                        // (스모크 모드에서는 패널을 그리지 않으므로 blocking 경로로 검증한다.)
                        {
                            let out = std::env::temp_dir().join(format!(
                                "wz_easy_gui_smoke_{}_{}",
                                std::process::id(),
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap()
                                    .as_nanos()
                            ));
                            match compare::run_compare_blocking(
                                &cfg.wz_path,
                                &cfg.wz_path,
                                &out,
                                &wz_diff::easy_compare::EasyOptions::default(),
                            ) {
                                Ok((pages, root)) if root.join("index.html").exists() => {
                                    println!(
                                        "SMOKE OK: easy compare pages={} changed={}",
                                        pages.len(),
                                        pages.first().map(|p| p.changed).unwrap_or(0)
                                    );
                                }
                                Ok(_) => println!("SMOKE FAIL: easy compare index missing"),
                                Err(e) => println!("SMOKE FAIL: easy compare {e}"),
                            }
                        }

                        // 오프스크린 wgpu 업로드/샘플링/블렌드 해시.
                        let sprite = crate::offscreen::test_sprite();
                        for (mode, name) in [
                            (crate::offscreen::SampleMode::Nearest, "nearest"),
                            (crate::offscreen::SampleMode::Linear, "linear"),
                        ] {
                            match crate::offscreen::render_sprite_sha256(&sprite, 8, 8, mode) {
                                Some(hash) => {
                                    println!("SMOKE OK: gpu sprite {name} 8x8 sha256={hash}")
                                }
                                None => println!("SMOKE SKIP: no wgpu adapter ({name})"),
                            }
                        }
                        self.smoke_phase = 4;
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                _ => {}
            }
            // 스모크 모드에서는 패널을 그리지 않는다
            return;
        }

        // 일반 모드
        async_io::poll_load_result(&mut self.state, ui.ctx());
        async_io::poll_map_images(&mut self.state, ui.ctx());
        async_io::poll_ops(&mut self.state, ui.ctx());
        // 접힌 패널에서도 Unity 폴더 열기 결과를 받는다(메뉴에서 연 경우).
        self.unity.poll(ui.ctx());
        // 연 Classic World 폴더는 메인 트리에도 붙인다(원본 메인 창의 `Base` 노드, #172).
        if let Some(root) = self.unity.take_opened() {
            self.state.open_unity_tree(root);
        }
        // 메인 트리에서 고른 Unity 마디는 Unity 패널이 미리보기·지역판·저장을 맡는다.
        // 찾는 일은 뒤 스레드에서 하고(데몬에 붙어 있으면 데몬이 읽는다) 다음 프레임들에서 받는다.
        if let Some(path) = self.state.unity_reveal.take() {
            if !self.unity.reveal(&path) {
                self.state.status = format!("Unity 패널에서 찾지 못했다: {path}");
            }
        }
        if let Some((path, found)) = self.unity.take_revealed() {
            if found {
                self.unity_show = true;
            } else {
                self.state.status = format!("Unity 패널에서 찾지 못했다: {path}");
            }
        }
        // Unity PNG·Ogg 저장 중에 창을 닫으면 저장이 끝날 때까지 미룬다(파일이 반쯤 남지 않게).
        let close_requested = ui.ctx().input(|i| i.viewport().close_requested());
        match self.unity.close_decision(close_requested) {
            unity_panel::CloseDecision::Proceed => {}
            unity_panel::CloseDecision::Hold => {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            unity_panel::CloseDecision::CloseNow => {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        egui::Panel::top("menubar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("파일 (File)", |ui| {
                    if ui.button("WZ / MS 열기 (Ctrl+O)").clicked() {
                        async_io::open_file_dialog(&mut self.state);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            !self.unity.is_loading(),
                            egui::Button::new("Unity 폴더 열기 (Classic World)…"),
                        )
                        .clicked()
                    {
                        unity_panel::pick_and_open(&mut self.unity);
                        ui.close();
                    }
                    // A pending load would republish its archive after Close.
                    if ui
                        .add_enabled(!self.state.loading, egui::Button::new("닫기"))
                        .clicked()
                    {
                        self.state.close_active();
                        self.state.status = "닫힘".into();
                        ui.close();
                    }
                    if ui
                        .add_enabled(!self.state.loading, egui::Button::new("모두 닫기"))
                        .clicked()
                    {
                        self.state.close_all();
                        self.state.status = "모두 닫힘".into();
                        ui.close();
                    }
                    if ui.button("종료").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("도구 (Tools)", |ui| {
                    if ui.button("StringLinker 로드 (Data 루트)").clicked() {
                        async_io::load_string_linker(&mut self.state);
                        ui.close();
                    }
                    if ui.button("옵션 (Options)").clicked() {
                        self.options.reload();
                        self.options.open = true;
                        ui.close();
                    }
                    if ui.button("맵 BGM 정지").clicked() {
                        crate::sound_player::stop(&mut self.state);
                        ui.close();
                    }
                });
                ui.menu_button("도움말 (Help)", |ui| {
                    if ui.button("정보 (About)").clicked() {
                        self.about_open = true;
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("열기 (Ctrl+O)").clicked() {
                    async_io::open_file_dialog(&mut self.state);
                }
                if self.state.loading {
                    ui.spinner();
                }
                ui.label(&self.state.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label("WzComparerR2-Rust");
                    ui.separator();
                    let daemon = self.state.ops.daemon_status();
                    if crate::daemon_view::status_button(ui, &daemon) {
                        self.daemon_window_open = !self.daemon_window_open;
                    }
                });
            });
        });

        egui::Panel::left("tree_panel")
            .default_size(320.0)
            .show(ui, |ui| {
                tree_panel::show(ui, &mut self.state);
            });

        egui::CentralPanel::default().show(ui, |ui| {
            egui::CollapsingHeader::new("비교 (Easy Compare)")
                .default_open(false)
                .show(ui, |ui| {
                    let ctx = ui.ctx().clone();
                    compare::show(ui, &mut self.compare, &ctx);
                });
            ui.separator();
            inspector::show(ui, &mut self.state);
            ui.separator();
            catalog::show(ui, &mut self.state);
            ui.separator();
            egui::CollapsingHeader::new("CharaSim (장비 착용·능력치)")
                .default_open(false)
                .show(ui, |ui| {
                    chara_sim::show(ui, &self.state, &mut self.chara_sim);
                });
            ui.separator();
            egui::CollapsingHeader::new("오버레이 (애니메이션 층 겹치기)")
                .default_open(false)
                .show(ui, |ui| {
                    overlay_panel::show(ui, &self.state, &mut self.overlay);
                });
            ui.separator();
            egui::CollapsingHeader::new("Patcher (패치 생성/적용)")
                .default_open(false)
                .show(ui, |ui| {
                    patcher::show(ui, &mut self.patcher);
                });
            ui.separator();
            egui::CollapsingHeader::new("Config (Setting.config / FrmCustomCSS)")
                .default_open(false)
                .show(ui, |ui| {
                    config::show(ui, &mut self.config);
                });
            ui.separator();
            egui::CollapsingHeader::new("HelpTooltip (String/ToolTipHelp.img)")
                .default_open(false)
                .show(ui, |ui| {
                    help_tooltip::show(ui, &mut self.help_tooltip);
                });
            ui.separator();
            egui::CollapsingHeader::new("WzQuery (노드/문자열 검색)")
                .default_open(false)
                .show(ui, |ui| {
                    query::show(ui, &mut self.state, &mut self.query);
                });
            ui.separator();
            egui::CollapsingHeader::new("WorldArchive (도감/대사)")
                .default_open(false)
                .show(ui, |ui| {
                    world_archive::show(ui, &self.state, &mut self.world_archive);
                });
            ui.separator();
            egui::CollapsingHeader::new("SkillTooltipExport (스킬 툴팁 일괄 내보내기)")
                .default_open(false)
                .show(ui, |ui| {
                    skill_export::show(ui, &self.state, &mut self.skill_export);
                });
            ui.separator();
            egui::CollapsingHeader::new("Updater (업데이트 계획)")
                .default_open(false)
                .show(ui, |ui| {
                    updater::show(ui, &mut self.updater);
                });
            ui.separator();
            egui::CollapsingHeader::new("Network (클라이언트/루프백)")
                .default_open(false)
                .show(ui, |ui| {
                    network::show(ui, &mut self.network);
                });
            ui.separator();
            egui::CollapsingHeader::new("Unity Classic World (폴더 탐색·그림)")
                .default_open(false)
                .open(std::mem::take(&mut self.unity_show).then_some(true))
                .show(ui, |ui| {
                    unity_panel::show(ui, &mut self.unity);
                });
            ui.separator();
            egui::CollapsingHeader::new("LuaConsole (편집기·실행)")
                .default_open(false)
                .show(ui, |ui| {
                    lua_console::show(ui, &mut self.lua_console);
                });
            ui.separator();
            ui.heading("맵 뷰포트");
            viewport::show(ui, &mut self.state);
        });

        if options::show(ui.ctx(), &mut self.options) {
            self.state.tree_sort = self.options.applied.tree_sort();
            self.state.open_api_key = self.options.applied.open_api_key.clone();
        }

        let daemon = self.state.ops.daemon_status();
        crate::daemon_view::window(ui.ctx(), &daemon, &mut self.daemon_window_open);

        if self.about_open {
            let mut open = self.about_open;
            egui::Window::new("WzComparerR2-Rust 정보")
                .open(&mut open)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.heading("WzComparerR2-Rust v0.2.0");
                    ui.label("지원 컨테이너: PKG1, PKG2 (KMST1196~1208), MS v1 / v2");
                    ui.label("렌더러: egui + wgpu (DX12 / Metal / Vulkan)");
                });
            self.about_open = open;
        }
    }
}
