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
        .add_filter("WZ / MS / IMG files", &["wz", "ms", "mn", "img"])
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

/// 원본 `MainForm.openWz`: KMST1125 형식(옆에 `.ini` 가 있는) `Base.wz` 를 열면 두 단계 위
/// (`Data/Base/Base.wz` 이면 `Data`)의 `Packs` 폴더에 있는 `.ms` 파일과 `.mn` 파일도 함께 연다(원본처럼 `.ms` 먼저). 다른 파일이면 빈 목록.
#[must_use]
pub fn packs_for(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let is_base = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("Base.wz"));
    if !is_base || !path.with_extension("ini").is_file() {
        return Vec::new();
    }
    let Some(packs) = path
        .parent()
        .and_then(std::path::Path::parent)
        .map(|data| data.join("Packs"))
    else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&packs) else {
        return Vec::new();
    };
    let files: Vec<std::path::PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|p| p.is_file())
        .collect();
    let mut out = Vec::new();
    for ext in ["ms", "mn"] {
        let mut group: Vec<std::path::PathBuf> = files
            .iter()
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            })
            .cloned()
            .collect();
        group.sort();
        out.extend(group);
    }
    out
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
            // KMST1125 형식 `Base.wz` 를 열면 `Packs` 의 `.ms`·`.mn` 도 이어서 연다. 느린 디스크에서
            // 화면이 멈추지 않도록 폴더도 여기(워커)서 읽는다.
            Ok(t) => LoadMsg::Loaded {
                tree: t,
                packs: packs_for(&path),
            },
            Err(e) => LoadMsg::Failed(e),
        };
        let _ = tx.send(msg);
    });
}

#[cfg(test)]
mod packs_tests {
    use super::packs_for;

    #[test]
    fn base_wz_with_ini_brings_its_packs() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Data");
        let packs = data.join("Packs");
        std::fs::create_dir_all(data.join("Base")).unwrap();
        std::fs::create_dir_all(&packs).unwrap();
        let base = data.join("Base").join("Base.wz");
        std::fs::write(&base, b"").unwrap();
        for name in ["b.ms", "a.MS", "c.mn", "note.txt"] {
            std::fs::write(packs.join(name), b"").unwrap();
        }
        // .ini 가 없으면 KMST1125 형식이 아니다.
        assert!(packs_for(&base).is_empty());
        std::fs::write(data.join("Base").join("Base.ini"), b"").unwrap();
        let got: Vec<String> = packs_for(&base)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(got, ["a.MS", "b.ms", "c.mn"]);
        // 다른 파일은 Packs 를 끌어오지 않는다.
        let other = data.join("Base").join("Item.wz");
        std::fs::write(&other, b"").unwrap();
        std::fs::write(data.join("Base").join("Item.ini"), b"").unwrap();
        assert!(packs_for(&other).is_empty());
    }
}
