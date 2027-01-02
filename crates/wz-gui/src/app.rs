use crate::async_io;
use crate::desk::Desk;
use crate::panels::{compare, lua_console, lua_editor, options, unity_panel, viewport};
use crate::prefs::{self, Prefs};
use crate::shell::{menu, Dialogs, Shell};

#[derive(Default)]
pub struct PocApp {
    desk: Desk,
    /// 화면 방식과 새 화면의 자리.
    shell: Shell,
    dialogs: Dialogs,
    prefs: Prefs,
    /// 데몬에 붙기를 시작했는지(한 번). 스모크 모드에서는 붙지 않는다.
    daemon_started: bool,
    pub smoke: Option<crate::SmokeConfig>,
    /// 켜질 때 알릴 것. 상태줄은 파일을 열면 바뀌므로 창으로 띄운다.
    pub notices: Vec<String>,
    /// 켜질 때 열 파일(명령줄 인자).
    pub files: Vec<std::path::PathBuf>,
    smoke_phase: u8, // 0=open, 1=wait load, 2=load map, 3=render+save, 4=done
    smoke_wait_frames: u32,
}

impl eframe::App for PocApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // 켜질 때 데몬에 붙거나 띄운다(#183). GUI 를 닫아도 데몬은 남아 에이전트가 계속 쓴다.
        if !self.daemon_started {
            self.daemon_started = true;
            self.desk.state.ops.set_waker(ui.ctx());
            if self.smoke.is_none() {
                self.desk.state.ops.start_daemon();
                let (prefs, error) = Prefs::load(prefs::default_path());
                self.prefs = prefs;
                self.notices.extend(error);
                self.desk.state.open_queue.extend(self.files.drain(..));
                async_io::open_next(&mut self.desk.state);
            }
        }
        // Unity 패널과 메인 트리가 같은 연산 창구(데몬 연결·엔진)를 쓴다.
        self.desk.unity.share_ops(&self.desk.state.ops);
        // 원본처럼 시작할 때 Setting.config 의 정렬 옵션을 읽는다.
        if self.dialogs.options.ensure_loaded() {
            self.desk.state.tree_sort = self.dialogs.options.applied.tree_sort();
            self.desk.state.open_api_key = self.dialogs.options.applied.open_api_key.clone();
        }
        // 스모크 모드
        if let Some(cfg) = self.smoke.clone() {
            match self.smoke_phase {
                0 => {
                    // 파일 열기
                    async_io::open_file_dialog_with_path(&mut self.desk.state, cfg.wz_path.clone());
                    self.smoke_phase = 1;
                }
                1 => {
                    async_io::poll_load_result(&mut self.desk.state, ui.ctx());
                    async_io::poll_map_images(&mut self.desk.state, ui.ctx());
                    async_io::poll_ops(&mut self.desk.state, ui.ctx());
                    self.smoke_wait_frames += 1;
                    if self.desk.state.tree.is_some() {
                        self.smoke_phase = 2;
                    } else if self.smoke_wait_frames > 300 {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                2 => {
                    async_io::load_map_by_path(&mut self.desk.state);
                    // 동기적으로 이미지 로딩 완료를 기다린다 (스모크 모드 전용)
                    let mut waited = 0u32;
                    while self.desk.state.map_images_rx.is_some() && waited < 3000 {
                        async_io::poll_map_images(&mut self.desk.state, ui.ctx());
                        waited += 1;
                    }
                    // 첫 이미지에 미니맵이 없으면 미니맵이 있는 맵으로 바꾼다.
                    crate::offscreen::ensure_smoke_minimap_map(&mut self.desk.state);
                    println!(
                        "SMOKE OK: map loaded={} minimap={}",
                        self.desk.state.current_map.is_some(),
                        self.desk.state.map_minimap.is_some(),
                    );
                    self.smoke_phase = 3;
                }
                3 => {
                    // 뷰포트 렌더 (texture 생성)
                    viewport::show(ui, &mut self.desk.state);
                    // 아바타 렌더도 스모크에 포함한다
                    if self.desk.state.avatar_image.is_none() {
                        async_io::load_avatar_body(&mut self.desk.state);
                    }
                    if self.desk.state.avatar_image.is_some()
                        && self.desk.state.avatar_rendered.is_none()
                    {
                        async_io::render_avatar_body(&mut self.desk.state);
                    }
                    // texture 가 생겼으면 성공으로 간주하고 종료한다.
                    if self.desk.state.viewport_texture.is_some() {
                        println!("SMOKE OK: viewport texture produced");
                        if self.desk.state.avatar_rendered.is_some() {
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
                            match crate::offscreen::map_ui_smoke(&mut self.desk.state) {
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
        async_io::poll_load_result(&mut self.desk.state, ui.ctx());
        async_io::poll_map_images(&mut self.desk.state, ui.ctx());
        async_io::poll_ops(&mut self.desk.state, ui.ctx());
        // 접힌 패널에서도 Unity 폴더 열기 결과를 받는다(메뉴에서 연 경우).
        self.desk.unity.poll(ui.ctx());
        // 연 Classic World 폴더는 메인 트리에도 붙인다(원본 메인 창의 `Base` 노드, #172).
        if let Some(root) = self.desk.unity.take_opened() {
            self.desk.state.open_unity_tree(root);
        }
        // 메인 트리에서 고른 Unity 마디는 Unity 패널이 미리보기·지역판·저장을 맡는다.
        // 찾는 일은 뒤 스레드에서 하고(데몬에 붙어 있으면 데몬이 읽는다) 다음 프레임들에서 받는다.
        if let Some(path) = self.desk.state.unity_reveal.take() {
            if !self.desk.unity.reveal(&path) {
                self.desk.state.status = format!("Unity 패널에서 찾지 못했다: {path}");
            }
        }
        if let Some((path, found)) = self.desk.unity.take_revealed() {
            if found {
                self.desk.unity_show = true;
            } else {
                self.desk.state.status = format!("Unity 패널에서 찾지 못했다: {path}");
            }
        }
        // Unity PNG·Ogg 저장 중에 창을 닫으면 저장이 끝날 때까지 미룬다(파일이 반쯤 남지 않게).
        let close_requested = ui.ctx().input(|i| i.viewport().close_requested());
        match self.desk.unity.close_decision(close_requested) {
            unity_panel::CloseDecision::Proceed => {}
            unity_panel::CloseDecision::Hold => {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            unity_panel::CloseDecision::CloseNow => {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        if !self.notices.is_empty() {
            let mut open = true;
            egui::Window::new("알려 드려요")
                .open(&mut open)
                .collapsible(false)
                .show(ui.ctx(), |ui| {
                    for notice in &self.notices {
                        ui.add(egui::Label::new(notice).wrap());
                    }
                });
            if !open {
                self.notices.clear();
            }
        }

        if ui.input_mut(|i| i.consume_shortcut(&menu::OPEN)) {
            async_io::open_file_dialog(&mut self.desk.state);
        }

        let arrangement = self.prefs.arrangement();
        self.shell
            .show(ui, &mut self.desk, &mut self.dialogs, arrangement);

        if options::show(ui.ctx(), &mut self.dialogs.options, &mut self.prefs) {
            self.desk.state.tree_sort = self.dialogs.options.applied.tree_sort();
            self.desk.state.open_api_key = self.dialogs.options.applied.open_api_key.clone();
        }

        let daemon = self.desk.state.ops.daemon_status();
        crate::daemon_view::window(ui.ctx(), &daemon, &mut self.dialogs.daemon);

        if self.dialogs.about {
            let mut open = self.dialogs.about;
            egui::Window::new("WzComparerR2-Rust 정보")
                .open(&mut open)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.heading("WzComparerR2-Rust v0.2.0");
                    ui.label("지원 컨테이너: PKG1, PKG2 (KMST1196~1208), MS v1 / v2");
                    ui.label("렌더러: egui + wgpu (DX12 / Metal / Vulkan)");
                });
            self.dialogs.about = open;
        }
    }
}
