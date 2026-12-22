// wz-gui — Unity Classic World 패널(#151).
// 원본 `Wzjs_Structure`(메인 창 "Unity 폴더 열기") 의 탐색 부분을 따로 된 패널로 옮긴 것이다.
//
// 워크플로 대조 (원본 → Rust):
//   폴더 고르기 → `Wzjs_Structure.Open` → `wz_app::Engine::unity_source` (뒤 스레드)
//   트리 펼치기(`WzjsNodeBuilder`) → `wz_app::ops::unity_list_items` (`unity.list` 과 같다)
//   캔버스 미리보기(`UnityCanvas`) → `UnitySource::image` (지역판 고르기 포함)
//   PNG 저장 → `wz_app::ops::unity_png` (`unity.image` 와 같다)
//   소리 Ogg 저장(`Wz_Sound` FSB5) → `wz_app::ops::unity_ogg` (`unity.sound` 와 같다)

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use rfd::FileDialog;
use wz_app::ops::{
    unity_list_items, unity_ogg, unity_png, unity_regions, unity_rgba, UnityListItem, UnitySource,
};

type OpenResult = Result<(Arc<UnitySource>, String), String>;
type SaveResult = Result<PathBuf, String>;

/// 저장을 기다리는 동안 다시 그리는 간격.
const SAVE_POLL: std::time::Duration = std::time::Duration::from_millis(100);

/// [`UnityPanelState::close_decision`] 의 답.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseDecision {
    /// 하던 대로(닫기 요청이 없거나 저장이 없다).
    Proceed,
    /// 저장이 끝날 때까지 닫기를 취소한다.
    Hold,
    /// 미뤄 둔 닫기를 이제 한다.
    CloseNow,
}

/// 같은 폴더의 임시 파일에 다 쓴 뒤 이름을 바꾼다. 쓰다 멈춰도 기존 파일이 반쯤 바뀌지 않는다.
fn write_replacing(out: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = out.with_file_name(format!(".{name}.{}.part", std::process::id()));
    let result = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, out));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// 패널 상태.
#[derive(Default)]
pub struct UnityPanelState {
    engine: Arc<wz_app::Engine>,
    source: Option<Arc<UnitySource>>,
    pending: Option<Receiver<OpenResult>>,
    /// 뒤 스레드에서 돌고 있는 PNG·Ogg 저장.
    saving: Option<Receiver<SaveResult>>,
    /// 저장 결과 한 줄. 폴더 열기 상태(`status`)와 따로 둬서 서로 덮어쓰지 않는다.
    pub save_status: String,
    /// 창 닫기를 저장이 끝날 때까지 미뤘는지.
    close_pending: bool,
    /// 클라이언트 이름·버전 한 줄.
    pub info: String,
    /// 보고 있는 논리 경로(빈 문자열이면 맨 위).
    pub path: String,
    pub items: Vec<UnityListItem>,
    /// 고른 항목의 논리 경로.
    pub selected: Option<String>,
    /// 고른 항목의 지역판과 지금 보는 지역판(`None` 이면 원본 우선순위).
    pub regions: Vec<String>,
    pub region: Option<String>,
    preview: Option<(egui::TextureHandle, u32, u32)>,
    /// 고른 항목이 소리 조각인지.
    pub selected_sound: bool,
    /// 고른 프리팹 GameObject·컴포넌트의 설명 줄(원본 `UnityPrefabNodeInfo.GetDetails`).
    pub selected_fields: Vec<String>,
    pub status: String,
    /// 방금 연 폴더의 번들 폴더. 앱이 받아 메인 트리에 붙인다(#172).
    opened: Option<PathBuf>,
}

/// `base` 아래 `name`.
pub fn child_path(base: &str, name: &str) -> String {
    if base.is_empty() {
        name.to_string()
    } else {
        format!("{base}/{name}")
    }
}

/// 한 단계 위(맨 위면 그대로).
pub fn parent_path(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(p, _)| p.to_string())
        .unwrap_or_default()
}

/// 들어갈 수 있는 항목(폴더·이미지·프리팹·자식 있는 마디).
pub fn is_container(item: &UnityListItem) -> bool {
    matches!(item.kind.as_str(), "dir" | "image" | "prefab") || item.children.unwrap_or(0) > 0
}

/// 프리팹 정보 마디의 형식 이름(`Type: …` 줄).
fn info_type(item: &UnityListItem) -> &str {
    item.fields
        .first()
        .and_then(|f| f.strip_prefix("Type: "))
        .unwrap_or("info")
}

/// 그림이 있을 수 있는 항목(캔버스·UOL).
pub fn has_picture(item: &UnityListItem) -> bool {
    matches!(item.kind.as_str(), "canvas" | "uol")
}

impl UnityPanelState {
    /// 메인 트리와 같은 엔진을 쓴다. 같은 폴더의 카탈로그·캐시를 한 번만 만든다(#172).
    /// 연 폴더가 없을 때만 바꾼다(열린 원본은 그 엔진의 것이다).
    pub fn share_engine(&mut self, engine: &Arc<wz_app::Engine>) {
        if self.source.is_none() && self.pending.is_none() && !Arc::ptr_eq(&self.engine, engine) {
            self.engine = Arc::clone(engine);
        }
    }

    /// 폴더를 뒤 스레드에서 연다. 번들 색인을 만드는 데 오래 걸릴 수 있다.
    pub fn open(&mut self, root: PathBuf) {
        let engine = Arc::clone(&self.engine);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let result = engine
                .unity_source(&root)
                .map(|source| {
                    let info = wz_unity_info_line(&source);
                    (source, info)
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
        self.pending = Some(rx);
        self.status = "Unity 폴더를 여는 중…".into();
    }

    /// 뒤 스레드 결과를 받는다.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.poll_save(ctx);
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((source, info))) => {
                self.pending = None;
                self.opened = Some(source.catalog().root_path.clone());
                self.source = Some(source);
                self.info = info;
                self.status = "열림".into();
                self.navigate(String::new());
            }
            Ok(Err(e)) => {
                self.pending = None;
                self.status = format!("열지 못했다: {e}");
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint(),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                self.status = "여는 스레드가 멈췄다".into();
            }
        }
    }

    fn poll_save(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.saving else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.saving = None;
                self.save_status = match result {
                    Ok(out) => format!("저장함: {}", out.display()),
                    Err(e) => format!("저장하지 못했다: {e}"),
                };
            }
            // 큰 PNG 를 쓰는 동안 매 프레임 다시 그리지 않는다.
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(SAVE_POLL);
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.saving = None;
                self.save_status = "저장 스레드가 멈췄다".into();
            }
        }
    }

    /// 저장이 진행 중인지(그동안 저장 단추를 잠근다).
    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// `make` 로 바이트를 만들어 `out` 에 쓰는 일을 뒤 스레드로 보낸다(창이 멈추지 않게).
    fn start_save(
        &mut self,
        out: PathBuf,
        make: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static,
    ) {
        let (tx, rx) = channel();
        let shown = out.display().to_string();
        std::thread::spawn(move || {
            let result = make()
                .and_then(|bytes| write_replacing(&out, &bytes).map_err(|e| e.to_string()))
                .map(|()| out);
            let _ = tx.send(result);
        });
        self.saving = Some(rx);
        self.save_status = format!("저장하는 중… {shown}");
    }

    /// 창 닫기 요청을 받았을 때. 저장 중이면 끝날 때까지 미루고, 끝나면 닫으라고 알린다.
    pub fn close_decision(&mut self, close_requested: bool) -> CloseDecision {
        if self.is_saving() {
            if close_requested {
                self.close_pending = true;
                self.save_status = "저장이 끝나면 닫는다…".into();
                return CloseDecision::Hold;
            }
            return CloseDecision::Proceed;
        }
        if std::mem::take(&mut self.close_pending) {
            return CloseDecision::CloseNow;
        }
        CloseDecision::Proceed
    }

    /// 저장 대화상자를 띄운다(취소하면 `None`, 아무것도 만들지 않는다).
    fn ask_save_path(path: &str, filter: &str, ext: &str) -> Option<PathBuf> {
        let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
        FileDialog::new()
            .set_file_name(format!("{name}.{ext}"))
            .add_filter(filter, &[ext])
            .save_file()
    }

    pub fn is_loading(&self) -> bool {
        self.pending.is_some()
    }

    /// `path` 로 들어가 목록을 다시 읽는다.
    pub fn navigate(&mut self, path: String) {
        let Some(source) = &self.source else {
            return;
        };
        match unity_list_items(source, &path) {
            Ok(items) => {
                self.items = items;
                self.path = path;
                self.selected = None;
                self.selected_sound = false;
                self.selected_fields.clear();
                self.preview = None;
                self.regions.clear();
            }
            Err(e) => self.status = format!("목록을 읽지 못했다: {e}"),
        }
    }

    /// 항목을 고르고, 그림이 있으면 미리보기를 만든다.
    fn select(&mut self, ctx: &egui::Context, path: String) {
        self.selected = Some(path.clone());
        self.preview = None;
        let Some(source) = &self.source else {
            return;
        };
        self.regions = unity_regions(source, &path);
        if self
            .region
            .as_ref()
            .is_some_and(|r| !self.regions.contains(r))
        {
            self.region = None;
        }
        match unity_rgba(source, &path, self.region.as_deref()) {
            Ok(Some(image)) => {
                let ci = egui::ColorImage::from_rgba_unmultiplied(
                    [image.width as usize, image.height as usize],
                    &image.rgba,
                );
                let tex = ctx.load_texture("unity_preview", ci, egui::TextureOptions::NEAREST);
                self.preview = Some((tex, image.width, image.height));
                self.status = format!("{path} ({}x{})", image.width, image.height);
            }
            Ok(None) => self.status = format!("그림이 없다: {path}"),
            Err(e) => self.status = format!("그림을 풀지 못했다: {e}"),
        }
    }

    /// 지금 목록에서 `path` 항목을 고른다(그림이 있으면 미리보기, 소리면 Ogg 저장, 프리팹이면 설명 줄).
    fn pick(&mut self, ctx: &egui::Context, path: String) {
        let item = self
            .items
            .iter()
            .find(|i| child_path(&self.path, &i.name) == path);
        self.selected_sound = item.is_some_and(|i| i.kind == "sound");
        self.selected_fields = item.map(|i| i.fields.clone()).unwrap_or_default();
        if item.is_some_and(|i| has_picture(i) || i.kind == "image") {
            self.select(ctx, path);
        } else {
            self.selected = Some(path);
            self.preview = None;
            self.regions.clear();
        }
    }

    /// 메인 트리에서 고른 Unity 마디를 연다(#172): 그 부모 목록으로 가서 고른다. 소리 조각 이름에는
    /// `/` 가 들 수 있어 짧은 부모부터 차례로 맞춰 본다. 찾았으면 true.
    pub fn reveal(&mut self, ctx: &egui::Context, path: &str) -> bool {
        let Some(source) = self.source.as_ref() else {
            return false;
        };
        if path.is_empty() {
            // 맨 위 줄: 맨 위 목록을 보이고 앞서 고른 그림·소리는 놓는다.
            let Ok(items) = unity_list_items(source, "") else {
                return false;
            };
            self.items = items;
            self.path = String::new();
            self.selected = None;
            self.selected_sound = false;
            self.selected_fields.clear();
            self.preview = None;
            self.regions.clear();
            return true;
        }
        let mut parents: Vec<&str> = path.match_indices('/').map(|(i, _)| &path[..i]).collect();
        parents.reverse();
        parents.push("");
        for parent in parents {
            let found = self.source.as_ref().and_then(|source| {
                unity_list_items(source, parent)
                    .ok()
                    .filter(|items| items.iter().any(|i| child_path(parent, &i.name) == path))
            });
            if let Some(items) = found {
                self.items = items;
                self.path = parent.to_string();
                self.pick(ctx, path.to_string());
                return true;
            }
        }
        false
    }

    /// 새로 연 폴더(메인 트리에 붙일 번들 폴더). 한 번만 돌려준다.
    pub fn take_opened(&mut self) -> Option<PathBuf> {
        self.opened.take()
    }

    fn save_ogg(&mut self) {
        let (Some(source), Some(path)) = (self.source.clone(), self.selected.clone()) else {
            return;
        };
        let Some(out) = Self::ask_save_path(&path, "Ogg Vorbis", "ogg") else {
            return;
        };
        self.start_save(out, move || {
            unity_ogg(&source, &path)
                .map(|ogg| ogg.bytes)
                .map_err(|e| e.to_string())
        });
    }

    fn save_png(&mut self) {
        let (Some(source), Some(path)) = (self.source.clone(), self.selected.clone()) else {
            return;
        };
        let Some(out) = Self::ask_save_path(&path, "PNG", "png") else {
            return;
        };
        let region = self.region.clone();
        self.start_save(out, move || {
            unity_png(&source, &path, region.as_deref())
                .map(|png| png.bytes)
                .map_err(|e| e.to_string())
        });
    }
}

fn wz_unity_info_line(source: &UnitySource) -> String {
    let catalog = source.catalog();
    let client = wz_app::ops::unity_client_info(source);
    format!(
        "{} · 번들 {} · 이미지 {}",
        client.unwrap_or_else(|| "이름 없는 클라이언트".into()),
        catalog.bundles.len(),
        source.image_count()
    )
}

/// 메뉴의 "Unity 폴더 열기".
pub fn pick_and_open(state: &mut UnityPanelState) {
    if let Some(dir) = FileDialog::new().pick_folder() {
        state.open(dir);
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut UnityPanelState) {
    state.poll(ui.ctx());
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!state.is_loading(), egui::Button::new("Unity 폴더 열기…"))
            .clicked()
        {
            pick_and_open(state);
        }
        if state.is_loading() {
            ui.spinner();
        }
        ui.label(&state.info);
    });
    if !state.status.is_empty() {
        ui.label(&state.status);
    }
    if !state.save_status.is_empty() {
        ui.label(&state.save_status);
    }
    if state.source.is_none() {
        ui.label(
            "메이플스토리 월드 Classic World 클라이언트 폴더(또는 StreamingAssets/aa)를 고른다.",
        );
        return;
    }

    ui.horizontal(|ui| {
        if ui
            .add_enabled(!state.path.is_empty(), egui::Button::new("⬆ 위로"))
            .clicked()
        {
            let up = parent_path(&state.path);
            state.navigate(up);
        }
        ui.monospace(if state.path.is_empty() {
            "/"
        } else {
            &state.path
        });
    });

    let mut go: Option<String> = None;
    let mut pick: Option<String> = None;
    ui.columns(2, |cols| {
        egui::ScrollArea::vertical()
            .id_salt("unity_items")
            .max_height(360.0)
            .show(&mut cols[0], |ui| {
                for item in &state.items {
                    let path = child_path(&state.path, &item.name);
                    let label = match item.kind.as_str() {
                        "dir" => format!("📁 {}", item.name),
                        "image" => format!("🗎 {}", item.name),
                        "sound" => format!("♪ {}", item.name),
                        "prefab" => format!("🧩 {}", item.name),
                        "info" => format!("{}  [{}]", item.name, info_type(item)),
                        kind => format!("{}  [{kind}]", item.name),
                    };
                    let selected = state.selected.as_deref() == Some(path.as_str());
                    let resp = ui.selectable_label(selected, label);
                    if resp.double_clicked() && is_container(item) {
                        go = Some(path);
                    } else if resp.clicked() {
                        pick = Some(path);
                    }
                }
            });
        let ui = &mut cols[1];
        if let Some(path) = &state.selected {
            ui.monospace(path);
        }
        for line in &state.selected_fields {
            ui.label(line);
        }
        if !state.regions.is_empty() {
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("지역판");
                changed |= ui
                    .selectable_value(&mut state.region, None, "자동")
                    .changed();
                for r in state.regions.clone() {
                    changed |= ui
                        .selectable_value(&mut state.region, Some(r.clone()), r)
                        .changed();
                }
            });
            if changed {
                pick = state.selected.clone();
            }
        }
        let can_save = !state.is_saving();
        if state.selected_sound
            && ui
                .add_enabled(can_save, egui::Button::new("Ogg 저장…"))
                .clicked()
        {
            state.save_ogg();
        }
        if let Some((tex, w, h)) = &state.preview {
            ui.add(egui::Image::new(tex).max_width(320.0).max_height(320.0));
            ui.label(format!("{w}x{h}"));
            if ui
                .add_enabled(can_save, egui::Button::new("PNG 저장…"))
                .clicked()
            {
                state.save_png();
            }
        }
    });
    if let Some(path) = go {
        state.navigate(path);
    } else if let Some(path) = pick {
        state.pick(ui.ctx(), path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, children: Option<usize>) -> UnityListItem {
        UnityListItem {
            name: "x".into(),
            kind: kind.into(),
            class_id: None,
            children,
            fields: Vec::new(),
        }
    }

    #[test]
    fn paths_and_item_kinds() {
        assert_eq!(child_path("", "Character"), "Character");
        assert_eq!(child_path("Character", "a.img"), "Character/a.img");
        assert_eq!(parent_path("Character/a.img/stand"), "Character/a.img");
        assert_eq!(parent_path("Character"), "");
        assert!(is_container(&item("dir", None)));
        assert!(is_container(&item("prefab", None)));
        assert!(is_container(&item("sub", Some(2))));
        assert!(!is_container(&item("int", Some(0))));
        assert!(has_picture(&item("canvas", Some(0))));
        assert!(has_picture(&item("uol", Some(0))));
        assert!(!has_picture(&item("sub", Some(1))));
    }

    fn wait_save(state: &mut UnityPanelState, ctx: &egui::Context) {
        for _ in 0..500 {
            state.poll(ctx);
            if !state.is_saving() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("저장이 끝나지 않았다");
    }

    #[test]
    fn saving_runs_in_the_background_and_reports() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("x.ogg");
        let mut state = UnityPanelState::default();
        let (go, wait) = channel::<()>();
        state.start_save(out.clone(), move || {
            let _ = wait.recv();
            Ok(b"OggS".to_vec())
        });
        // 변환이 끝나기 전에는 창이 돌아오고 저장 단추가 잠긴다.
        assert!(state.is_saving());
        assert!(state.save_status.starts_with("저장하는 중"));
        go.send(()).unwrap();
        wait_save(&mut state, &ctx);
        assert!(
            state.save_status.starts_with("저장함"),
            "{}",
            state.save_status
        );
        assert_eq!(std::fs::read(&out).unwrap(), b"OggS");

        state.start_save(dir.path().join("y.ogg"), || Err("깨진 조각".into()));
        wait_save(&mut state, &ctx);
        assert_eq!(state.save_status, "저장하지 못했다: 깨진 조각");
        assert!(!dir.path().join("y.ogg").exists());
        // 임시 파일이 남지 않는다.
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 1);
    }

    #[test]
    fn save_error_survives_a_finished_folder_open() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut state = UnityPanelState::default();
        state.start_save(dir.path().join("z.png"), || Err("못 씀".into()));
        let (tx, rx) = channel();
        tx.send(Err::<(Arc<UnitySource>, String), String>(
            "없는 폴더".into(),
        ))
        .unwrap();
        state.pending = Some(rx);
        wait_save(&mut state, &ctx);
        assert_eq!(state.save_status, "저장하지 못했다: 못 씀");
        assert!(state.status.starts_with("열지 못했다"), "{}", state.status);
    }

    #[test]
    fn closing_waits_for_the_save() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("w.ogg");
        std::fs::write(&out, b"old").unwrap();
        let mut state = UnityPanelState::default();
        assert_eq!(state.close_decision(true), CloseDecision::Proceed);
        let (go, wait) = channel::<()>();
        state.start_save(out.clone(), move || {
            let _ = wait.recv();
            Ok(b"new".to_vec())
        });
        assert_eq!(state.close_decision(true), CloseDecision::Hold);
        assert_eq!(state.close_decision(false), CloseDecision::Proceed);
        // 저장이 끝나기 전에는 기존 파일이 그대로다.
        assert_eq!(std::fs::read(&out).unwrap(), b"old");
        go.send(()).unwrap();
        wait_save(&mut state, &ctx);
        assert_eq!(state.close_decision(false), CloseDecision::CloseNow);
        assert_eq!(state.close_decision(false), CloseDecision::Proceed);
        assert_eq!(std::fs::read(&out).unwrap(), b"new");
    }

    #[test]
    fn panel_and_main_tree_share_one_classic_source() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let engine = Arc::new(wz_app::Engine::default());
        let mut state = UnityPanelState::default();
        state.share_engine(&engine);
        state.open(dir.path().to_path_buf());
        for _ in 0..500 {
            state.poll(&ctx);
            if !state.is_loading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // 메인 트리(같은 엔진)가 같은 폴더를 열면 패널이 만든 카탈로그를 그대로 쓴다.
        let tree_side = engine.unity_source(dir.path()).unwrap();
        assert!(Arc::ptr_eq(state.source.as_ref().unwrap(), &tree_side));
        // 폴더를 연 뒤에는 엔진을 바꾸지 않는다.
        state.share_engine(&Arc::new(wz_app::Engine::default()));
        assert!(Arc::ptr_eq(&state.engine, &engine));
    }

    #[test]
    fn opened_folder_goes_to_the_main_tree_and_reveal_picks_items() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let mut state = UnityPanelState::default();
        state.open(dir.path().to_path_buf());
        for _ in 0..500 {
            state.poll(&ctx);
            if !state.is_loading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let opened = state.take_opened().expect("연 폴더");
        assert_eq!(
            std::fs::canonicalize(opened).unwrap(),
            std::fs::canonicalize(dir.path()).unwrap()
        );
        assert!(state.take_opened().is_none(), "한 번만 돌려준다");

        // 이름에 `/` 가 든 소리 조각도 부모 목록을 찾아 고른다.
        assert!(state.reveal(&ctx, "Sound/Bgm00.img/Field/Wind"));
        assert_eq!(state.path, "Sound/Bgm00.img");
        assert!(state.selected_sound);
        // 캔버스는 미리보기를 만든다.
        // 값 마디는 상세 영역에 값을 보인다.
        assert!(state.reveal(&ctx, "Character/00002000.img/info"));
        assert_eq!(state.selected_fields, ["Value: 7"]);
        assert!(state.reveal(&ctx, "Character/00002000.img/stand/0"));
        assert_eq!(state.path, "Character/00002000.img/stand");
        assert!(state.status.contains("1x2"), "{}", state.status);
        assert!(!state.reveal(&ctx, "Character/Nope.img"));
        // 맨 위 줄은 맨 위 목록으로 가고, 앞서 고른 캔버스는 미리보기·저장 대상에서 빠진다.
        assert!(state.reveal(&ctx, ""));
        assert_eq!(state.path, "");
        assert!(state.items.iter().any(|i| i.name == "Character"));
        assert!(state.selected.is_none() && state.preview.is_none());
    }
}
