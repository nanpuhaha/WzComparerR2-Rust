// wz-gui — 비동기 I/O 및 백그라운드 파싱.
//
// `docs/gui-architecture.md` §5: UI 스레드는 블로킹 I/O 를 하지 않는다.
// 워커 스레드가 결과를 채널로 보내고, UI 스레드는 `poll_load_result` 로
// 매 프레임 폴링한다.

use std::sync::Arc;
use std::thread;

use rfd::FileDialog;

use crate::state::{AppState, LoadMsg};
use wz_core::dirtree::DirTree;
use wz_core::WzArchive;

// ── 파일 열기 ─────────────────────────────────────────────────────────

pub fn open_file_dialog(state: &mut AppState) {
    if state.loading {
        return;
    }
    // 여러 파일을 한꺼번에 고를 수 있다(원본 `OpenFileDialog.Multiselect`).
    let picked = FileDialog::new()
        // `.img` 는 단독 이미지 파일(원본 `MainForm.openImg`, `WzArchive::open` 이 알아본다).
        .add_filter("WZ / MS / IMG files", &["wz", "ms", "img"])
        .add_filter("All files", &["*"])
        .pick_files();
    let Some(paths) = picked else {
        return;
    };
    state.open_queue.extend(paths);
    open_next(state);
}

/// 경로 하나를 연다(설정의 마지막 파일 등). 이미 열려 있으면 그 파일을 보인다.
pub fn open_file_dialog_with_path(state: &mut AppState, path: std::path::PathBuf) {
    if state.loading {
        return;
    }
    state.open_queue.push_back(path);
    open_next(state);
}

/// 대기열의 다음 파일을 연다. 이미 열린 파일은 다시 읽지 않고 보이게만 한다.
pub fn open_next(state: &mut AppState) {
    while !state.loading {
        let Some(path) = state.open_queue.pop_front() else {
            return;
        };
        if state.activate_path(&path) {
            state.status = format!("이미 열려 있다: {}", path.display());
            continue;
        }
        start_open(state, path);
    }
}

/// 보이던 파일을 옆으로 두고 `path` 를 워커에서 읽는다.
fn start_open(state: &mut AppState, path: std::path::PathBuf) {
    state.loading = true;
    state.status = format!("로딩 중: {}", path.display());
    state.park_for_new_file();
    state.archive_path = Some(path.clone());
    state.map_back_image = None;
    state.map_layer_images.clear();
    state.current_map = None;
    state.avatar_image = None;

    let shared = state.shared_archive.clone();
    let (tx, rx) = crossbeam_channel::unbounded();
    state.load_rx = Some(rx);

    thread::spawn(move || {
        let result = (|| -> Result<DirTree, String> {
            let archive = WzArchive::open(&path).map_err(|e| format!("open: {e}"))?;
            let tree = archive.read_tree().map_err(|e| format!("read_tree: {e}"))?;
            *shared.lock().unwrap() = Some(Arc::new(archive));
            Ok(tree)
        })();
        let msg = match result {
            Ok(t) => LoadMsg::Loaded { tree: t },
            Err(e) => LoadMsg::Failed(e),
        };
        let _ = tx.send(msg);
    });
}
