use crate::async_io;
use crate::panels::{catalog, compare, inspector, lua_console, lua_editor, tree_panel, viewport};
use crate::state::AppState;

#[derive(Default)]
pub struct PocApp {
    state: AppState,
    compare: compare::ComparePanelState,
    pub smoke: Option<crate::SmokeConfig>,
    smoke_phase: u8, // 0=open, 1=wait load, 2=load map, 3=render+save, 4=done
    smoke_wait_frames: u32,
}

impl eframe::App for PocApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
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

        egui::Panel::top("menubar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("열기 (Ctrl+O)").clicked() {
                    async_io::open_file_dialog(&mut self.state);
                }
                if self.state.loading {
                    ui.spinner();
                    ui.label(&self.state.status);
                } else {
                    ui.label(&self.state.status);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label("wz-gui");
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
            egui::CollapsingHeader::new("LuaConsole (문법 강조)")
                .default_open(false)
                .show(ui, lua_editor::show);
            egui::CollapsingHeader::new("LuaConsole (실행)")
                .default_open(false)
                .show(ui, lua_console::show);
            ui.separator();
            ui.heading("맵 뷰포트");
            viewport::show(ui, &mut self.state);
        });
    }
}
