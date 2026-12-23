// wz-gui — Unity Classic World 패널(#151).
// 원본 `Wzjs_Structure`(메인 창 "Unity 폴더 열기") 의 탐색 부분을 따로 된 패널로 옮긴 것이다.
//
// 워크플로 대조 (원본 → Rust):
//   폴더 고르기 → `Wzjs_Structure.Open` → `unity.info` (뒤 스레드)
//   트리 펼치기(`WzjsNodeBuilder`) → `unity.list` (뒤 스레드)
//   캔버스 미리보기(`UnityCanvas`) → `unity.image` (지역판 고르기 포함, 뒤 스레드)
//   PNG 저장 → `unity.image`
//   소리 Ogg 저장(`Wz_Sound` FSB5) → `unity.sound`
//
// 연산은 모두 `AppOps` 를 거친다. 데몬에 붙어 있으면 데몬이 색인·캐시를 들고(CLI·MCP 와 같이 쓴다),
// 아니면 프로세스 안에서 같은 함수로 돈다(#195). 그래서 목록·미리보기도 UI 스레드에서 부르지 않는다.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use rfd::FileDialog;
use wz_app::ops::UnityListItem;

use crate::app_ops::{AppOps, UnityPreview};

type OpenResult = Result<(PathBuf, String), String>;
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

/// 뒤 스레드에서 끝난 목록·미리보기 요청 하나.
enum ViewDone {
    /// `path` 목록.
    List {
        path: String,
        result: Result<Vec<UnityListItem>, String>,
    },
    /// 메인 트리에서 고른 마디의 부모 목록을 찾았다(`None` 이면 못 찾음).
    Reveal {
        target: String,
        found: Option<(String, Vec<UnityListItem>)>,
    },
    /// `path` 미리보기.
    Picture { path: String, result: UnityPreview },
}

/// 패널 상태.
#[derive(Default)]
pub struct UnityPanelState {
    ops: AppOps,
    /// 연 폴더(고른 그대로). 목록·그림·소리 연산의 `root` 다.
    root: Option<PathBuf>,
    pending: Option<Receiver<OpenResult>>,
    /// 뒤 스레드에서 도는 목록·미리보기 하나. 새 요청은 이 수신기를 바꿔 끼운다: 앞 워커는 멈추지
    /// 않고 끝까지 돌지만 그 결과는 버린 채널로 가서 보이지 않는다(마지막 요청만 반영한다).
    view: Option<Receiver<ViewDone>>,
    /// 메인 트리에서 고른 마디를 찾은 결과(찾았는지). 앱이 받아 패널을 보이거나 상태 줄에 적는다.
    revealed: Option<(String, bool)>,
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
    /// 앱과 같은 연산 창구(데몬 연결·엔진)를 쓴다. 메인 트리와 같은 Classic World 원본을 나눈다.
    /// 연 폴더가 없을 때만 바꾼다.
    pub fn share_ops(&mut self, ops: &AppOps) {
        if self.root.is_none()
            && self.pending.is_none()
            && !std::sync::Arc::ptr_eq(self.ops.engine(), ops.engine())
        {
            self.ops = ops.clone();
        }
    }

    /// 폴더를 뒤 스레드에서 연다. 번들 색인을 만드는 데 오래 걸릴 수 있다.
    pub fn open(&mut self, root: PathBuf) {
        let ops = self.ops.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(
                ops.unity_open(&root)
                    .map(|info| (root, info))
                    .map_err(|e| e.message),
            );
        });
        self.pending = Some(rx);
        self.status = "Unity 폴더를 여는 중…".into();
    }

    /// 뒤 스레드 결과를 받는다.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.poll_save(ctx);
        self.poll_view(ctx);
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((root, info))) => {
                self.pending = None;
                // 앞 폴더의 고른 항목·미리보기를 바로 놓는다. 새 목록이 오기 전에 저장하면 앞 폴더의
                // 경로를 새 폴더에서 읽게 된다.
                self.show_list(String::new(), Vec::new());
                self.region = None;
                self.opened = Some(root.clone());
                self.root = Some(root);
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

    /// `work` 를 뒤 스레드로 보낸다. 앞서 보낸 목록·미리보기 결과는 버린다([`Self::view`]).
    fn start_view(&mut self, work: impl FnOnce(&AppOps) -> ViewDone + Send + 'static) {
        let ops = self.ops.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(work(&ops));
        });
        self.view = Some(rx);
    }

    /// 목록·미리보기가 진행 중인지.
    pub fn is_viewing(&self) -> bool {
        self.view.is_some()
    }

    fn poll_view(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.view else {
            return;
        };
        let done = match rx.try_recv() {
            Ok(done) => done,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(SAVE_POLL);
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.view = None;
                self.status = "목록을 읽는 스레드가 멈췄다".into();
                return;
            }
        };
        self.view = None;
        match done {
            ViewDone::List { path, result } => match result {
                Ok(items) => self.show_list(path, items),
                Err(e) => self.status = format!("목록을 읽지 못했다: {e}"),
            },
            ViewDone::Reveal { target, found } => {
                let ok = found.is_some();
                if let Some((parent, items)) = found {
                    self.show_list(parent, items);
                    if !target.is_empty() {
                        self.pick(target.clone());
                    }
                }
                self.revealed = Some((target, ok));
            }
            ViewDone::Picture { path, result } => {
                if self.selected.as_deref() != Some(path.as_str()) {
                    return;
                }
                // 그림이 없거나 읽지 못해도 지역판은 보인다(다른 지역판은 될 수 있다).
                let UnityPreview { picture, regions } = result;
                self.regions = regions;
                if self
                    .region
                    .as_ref()
                    .is_some_and(|r| !self.regions.contains(r))
                {
                    self.region = None;
                }
                match picture {
                    Ok(Some(picture)) => {
                        let ci = egui::ColorImage::from_rgba_unmultiplied(
                            [picture.width as usize, picture.height as usize],
                            &picture.rgba,
                        );
                        let tex =
                            ctx.load_texture("unity_preview", ci, egui::TextureOptions::NEAREST);
                        self.preview = Some((tex, picture.width, picture.height));
                        self.status = format!("{path} ({}x{})", picture.width, picture.height);
                    }
                    Ok(None) => self.status = format!("그림이 없다: {path}"),
                    Err(e) => self.status = format!("그림을 풀지 못했다: {}", e.message),
                }
            }
        }
    }

    /// 받은 목록을 보이고 앞서 고른 것을 놓는다.
    fn show_list(&mut self, path: String, items: Vec<UnityListItem>) {
        self.items = items;
        self.path = path;
        self.drop_selection();
    }

    /// 고른 항목과 그 미리보기·지역판·소리·값 줄을 놓는다.
    fn drop_selection(&mut self) {
        self.selected = None;
        self.selected_sound = false;
        self.selected_fields.clear();
        self.preview = None;
        self.regions.clear();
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

    /// `path` 로 들어가 목록을 뒤 스레드에서 다시 읽는다. 떠나는 화면의 고른 항목·미리보기·지역판은
    /// 바로 놓아, 새 목록을 기다리는 동안 앞 미리보기의 지역판 단추가 이동을 덮어쓰지 못하게 한다.
    pub fn navigate(&mut self, path: String) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.drop_selection();
        self.start_view(move |ops| ViewDone::List {
            result: ops.unity_list(&root, &path).map_err(|e| e.message),
            path,
        });
    }

    /// 항목을 고르고, 그림이 있으면 미리보기를 뒤 스레드에서 만든다.
    fn select(&mut self, path: String) {
        self.selected = Some(path.clone());
        self.preview = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let region = self.region.clone();
        self.start_view(move |ops| ViewDone::Picture {
            result: ops.unity_picture(&root, &path, region.as_deref()),
            path,
        });
    }

    /// 지금 목록에서 `path` 항목을 고른다(그림이 있으면 미리보기, 소리면 Ogg 저장, 프리팹이면 설명 줄).
    fn pick(&mut self, path: String) {
        let item = self
            .items
            .iter()
            .find(|i| child_path(&self.path, &i.name) == path);
        self.selected_sound = item.is_some_and(|i| i.kind == "sound");
        self.selected_fields = item.map(|i| i.fields.clone()).unwrap_or_default();
        if item.is_some_and(|i| has_picture(i) || i.kind == "image") {
            self.select(path);
        } else {
            // 미리보기가 없는 항목도 마지막 고르기다: 기다리던 목록·찾기·미리보기 결과를 버린다.
            self.view = None;
            self.selected = Some(path);
            self.preview = None;
            self.regions.clear();
        }
    }

    /// 메인 트리에서 고른 Unity 마디를 연다(#172): 그 부모 목록으로 가서 고른다. 소리 조각 이름에는
    /// `/` 가 들 수 있어 짧은 부모부터 차례로 맞춰 본다. 찾는 일은 뒤 스레드에서 하고, 결과는
    /// [`Self::take_revealed`] 로 받는다. 연 폴더가 없으면 false.
    pub fn reveal(&mut self, path: &str) -> bool {
        let Some(root) = self.root.clone() else {
            return false;
        };
        let target = path.to_owned();
        self.drop_selection();
        self.start_view(move |ops| {
            if target.is_empty() {
                // 맨 위 줄: 맨 위 목록을 보이고 앞서 고른 그림·소리는 놓는다.
                let found = ops
                    .unity_list(&root, "")
                    .ok()
                    .map(|items| (String::new(), items));
                return ViewDone::Reveal { target, found };
            }
            let mut parents: Vec<&str> = target
                .match_indices('/')
                .map(|(i, _)| &target[..i])
                .collect();
            parents.reverse();
            parents.push("");
            let found = parents.into_iter().find_map(|parent| {
                ops.unity_list(&root, parent)
                    .ok()
                    .filter(|items| items.iter().any(|i| child_path(parent, &i.name) == target))
                    .map(|items| (parent.to_owned(), items))
            });
            ViewDone::Reveal { target, found }
        });
        true
    }

    /// 메인 트리에서 고른 마디를 찾은 결과(마디, 찾았는지). 한 번만 돌려준다.
    pub fn take_revealed(&mut self) -> Option<(String, bool)> {
        self.revealed.take()
    }

    /// 새로 연 폴더(메인 트리에 붙일 번들 폴더). 한 번만 돌려준다.
    pub fn take_opened(&mut self) -> Option<PathBuf> {
        self.opened.take()
    }

    fn save_ogg(&mut self) {
        let (Some(root), Some(path)) = (self.root.clone(), self.selected.clone()) else {
            return;
        };
        let Some(out) = Self::ask_save_path(&path, "Ogg Vorbis", "ogg") else {
            return;
        };
        let ops = self.ops.clone();
        self.start_save(out, move || {
            ops.unity_ogg(&root, &path).map_err(|e| e.message)
        });
    }

    fn save_png(&mut self) {
        let (Some(root), Some(path)) = (self.root.clone(), self.selected.clone()) else {
            return;
        };
        let Some(out) = Self::ask_save_path(&path, "PNG", "png") else {
            return;
        };
        let region = self.region.clone();
        let ops = self.ops.clone();
        self.start_save(out, move || {
            ops.unity_png(&root, &path, region.as_deref())
                .map_err(|e| e.message)
        });
    }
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
        if state.is_loading() || state.is_viewing() {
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
    if state.root.is_none() {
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
        state.pick(path);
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
        tx.send(Err::<(PathBuf, String), String>("없는 폴더".into()))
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

    /// 폴더 열기·목록·미리보기 같은 뒤 스레드 일이 끝날 때까지 결과를 받는다.
    fn settle(state: &mut UnityPanelState, ctx: &egui::Context) {
        for _ in 0..1000 {
            state.poll(ctx);
            if !state.is_loading() && !state.is_viewing() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("뒤 스레드 일이 끝나지 않았다");
    }

    #[test]
    fn panel_and_main_tree_share_one_classic_source() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let ops = AppOps::default();
        let mut state = UnityPanelState::default();
        state.share_ops(&ops);
        state.open(dir.path().to_path_buf());
        settle(&mut state, &ctx);
        // 데몬 없이(프로세스 안) 열면 메인 트리와 같은 엔진에 원본이 하나 생긴다.
        let first = ops.engine().unity_source(dir.path()).unwrap();
        let again = ops.engine().unity_source(dir.path()).unwrap();
        assert!(std::sync::Arc::ptr_eq(&first, &again));
        // 폴더를 연 뒤에는 연산 창구를 바꾸지 않는다.
        state.share_ops(&AppOps::default());
        assert!(std::sync::Arc::ptr_eq(state.ops.engine(), ops.engine()));
    }

    #[test]
    fn opened_folder_goes_to_the_main_tree_and_reveal_picks_items() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let mut state = UnityPanelState::default();
        assert!(!state.reveal("Character"), "연 폴더가 없으면 찾지 않는다");
        state.open(dir.path().to_path_buf());
        settle(&mut state, &ctx);
        let opened = state.take_opened().expect("연 폴더");
        assert_eq!(
            std::fs::canonicalize(opened).unwrap(),
            std::fs::canonicalize(dir.path()).unwrap()
        );
        assert!(state.take_opened().is_none(), "한 번만 돌려준다");
        assert!(state.items.iter().any(|i| i.name == "Character"));
        assert!(state.info.contains("이미지"), "{}", state.info);

        let reveal = |state: &mut UnityPanelState, path: &str| {
            assert!(state.reveal(path));
            settle(state, &ctx);
            let (target, found) = state.take_revealed().expect("찾은 결과");
            assert_eq!(target, path);
            found
        };
        // 이름에 `/` 가 든 소리 조각도 부모 목록을 찾아 고른다.
        assert!(reveal(&mut state, "Sound/Bgm00.img/Field/Wind"));
        assert_eq!(state.path, "Sound/Bgm00.img");
        assert!(state.selected_sound);
        // 값 마디는 상세 영역에 값을 보인다.
        assert!(reveal(&mut state, "Character/00002000.img/info"));
        assert_eq!(state.selected_fields, ["Value: 7"]);
        // 캔버스는 미리보기를 만든다.
        assert!(reveal(&mut state, "Character/00002000.img/stand/0"));
        assert_eq!(state.path, "Character/00002000.img/stand");
        assert!(state.status.contains("1x2"), "{}", state.status);
        assert!(state.preview.is_some());
        assert!(!reveal(&mut state, "Character/Nope.img"));
        // 맨 위 줄은 맨 위 목록으로 가고, 앞서 고른 캔버스는 미리보기·저장 대상에서 빠진다.
        assert!(reveal(&mut state, ""));
        assert_eq!(state.path, "");
        assert!(state.items.iter().any(|i| i.name == "Character"));
        assert!(state.selected.is_none() && state.preview.is_none());
    }

    #[test]
    fn a_newer_request_wins_over_an_older_one() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let mut state = UnityPanelState::default();
        state.open(dir.path().to_path_buf());
        settle(&mut state, &ctx);
        // 앞 요청이 늦게 끝나도 마지막으로 간 곳만 보인다.
        state.navigate("Character".into());
        state.navigate("Sound".into());
        settle(&mut state, &ctx);
        assert_eq!(state.path, "Sound");
    }

    /// 다른 폴더를 열면 새 목록을 받기 전에 앞 폴더의 고른 항목·미리보기를 놓는다(저장이 앞 경로를
    /// 새 폴더에서 읽지 않게).
    #[test]
    fn opening_another_folder_drops_the_old_selection_at_once() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let mut state = UnityPanelState::default();
        state.open(dir.path().to_path_buf());
        settle(&mut state, &ctx);
        assert!(state.reveal("Character/00002000.img/stand/0"));
        settle(&mut state, &ctx);
        assert!(state.selected.is_some() && state.preview.is_some());
        state.region = Some("KR".into());

        state.open(dir.path().to_path_buf());
        for _ in 0..1000 {
            state.poll(&ctx);
            if !state.is_loading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // 폴더 열기 결과를 받은 그 프레임: 새 목록은 아직 뒤 스레드에 있다.
        assert!(state.selected.is_none() && state.preview.is_none());
        assert!(state.items.is_empty() && state.region.is_none());
        settle(&mut state, &ctx);
        assert!(state.items.iter().any(|i| i.name == "Character"));
    }

    /// 폴더를 옮기는 동안에는 앞 미리보기의 지역판·저장 단추가 남지 않아 이동이 끝까지 간다.
    #[test]
    fn moving_drops_the_old_preview_so_its_controls_cannot_cancel_the_move() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let mut state = UnityPanelState::default();
        state.open(dir.path().to_path_buf());
        settle(&mut state, &ctx);
        assert!(state.reveal("Character/00002000.img/stand/0"));
        settle(&mut state, &ctx);
        assert!(state.selected.is_some() && state.preview.is_some());

        state.navigate("Sound".into());
        // 목록을 받기 전: 지역판 고르기(고른 항목을 다시 읽는다)와 PNG 저장이 그려질 것이 없다.
        assert!(state.selected.is_none() && state.preview.is_none());
        assert!(state.regions.is_empty());
        settle(&mut state, &ctx);
        assert_eq!(state.path, "Sound");
    }

    /// 메인 트리에서 찾는 중에 패널에서 소리 항목을 고르면, 늦게 끝난 찾기가 그 고르기를 덮지 않는다.
    #[test]
    fn a_later_sound_pick_wins_over_an_earlier_reveal() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        wz_unity::sample::write_classic_dir(dir.path()).unwrap();
        let mut state = UnityPanelState::default();
        state.open(dir.path().to_path_buf());
        settle(&mut state, &ctx);
        state.navigate("Sound/Bgm00.img".into());
        settle(&mut state, &ctx);
        let sound = "Sound/Bgm00.img/GoPicnic".to_owned();
        assert!(state
            .items
            .iter()
            .any(|i| child_path(&state.path, &i.name) == sound && i.kind == "sound"));

        assert!(state.reveal("Character/00002000.img/stand/0"));
        // 찾기 결과를 받기 전에 소리를 고른다(결과는 poll 에서만 반영된다).
        state.pick(sound.clone());
        settle(&mut state, &ctx);
        assert_eq!(state.selected.as_deref(), Some(sound.as_str()));
        assert!(state.selected_sound);
        assert_eq!(state.path, "Sound/Bgm00.img");
        assert_eq!(state.take_revealed(), None);
    }
}
