// wz-gui — Patcher 워크플로 패널.
// 원본 `WzComparerR2/FrmPatcher.cs` 의 GUI 이식이다 (#18 워크플로 동등 (B)).
//
// 워크플로 대조 (원본 → Rust):
//   buttonXOpen1 (OpenFileDialog *.patch;*.exe) → `rfd::FileDialog::pick_file`
//   buttonXOpen2 (FolderBrowserDialog 메이플스토리 폴더) → `pick_folder`
//   buttonXPatch (패치 실행)                      → `wz_core::patch::apply_patch`
//   PatchHeader/records 출력                      → `PatchHeaderInfo` 요약
//   PatcherSession 상태/로그                       → `status` 문자열 + 파트 보고서
//
// 원본 `FrmPatcher` 가 내부적으로 쓰는 `PatcherSession`/`PatcherTaskState` 는
// 순수 로직이 아니라 WinForms `BackgroundWorker` + 파일 I/O 의 결합이라,
// 여기서는 같은 입출력(패치 파일 → 헤더 → 적용 보고서)을 재현한다.
// 다운로드(`DownloadingItem`/`WebClient`)와 SFX EXE 실행은 별도 환경이고
// 이 패널에서는 파일 선택으로 대체한다 (원본도 로컬 파일 경로를 받는다).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rfd::FileDialog;
use wz_core::patch::{
    apply_patch, PatchApplyOptions, PatchApplyReport, PatchHeader, PatchPartType, PatchPayload,
};
use wz_pool::ByteSource;

/// 패치 헤더 + 파트 목록 요약 (원본 `FrmPatcher` 의 정보 표시 상당).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchHeaderInfo {
    pub version: i32,
    pub expected_checksum: u32,
    pub computed_checksum: u32,
    pub is_valid: bool,
    pub compressed_len: u64,
    pub notice_text: Option<String>,
    pub created: usize,
    pub modified: usize,
    pub deleted: usize,
    pub is_kmst1125: bool,
    pub old_hashes: usize,
    pub parts: usize,
}

/// 패널 상태.
#[derive(Default)]
pub struct PatcherPanelState {
    pub patch_path: Option<PathBuf>,
    pub ms_folder: Option<PathBuf>,
    pub out_folder: Option<PathBuf>,
    pub status: String,
    pub header: Option<PatchHeaderInfo>,
    pub report: Option<PatchApplyReport>,
    pub running: bool,
    pub rx: Option<crossbeam_channel::Receiver<PatcherDone>>,
}

/// 워커 스레드가 돌려주는 결과.
#[derive(Debug)]
pub enum PatcherOutcome {
    Info(PatchHeaderInfo),
    Applied(PatchApplyReport),
}

pub type PatcherDone = Result<PatcherOutcome, String>;

/// 패치 파일 헤더 + 파트 목록을 읽는다 (헤더 검증 + 압축 해제).
pub fn read_patch_info(patch_path: &Path) -> Result<PatchHeaderInfo, String> {
    let src: Arc<dyn ByteSource> = wz_pool::open_file_arc(patch_path).map_err(|e| e.to_string())?;
    let header = PatchHeader::parse(&src).map_err(|e| e.to_string())?;
    let payload = header.read_patch(&src).map_err(|e| e.to_string())?;

    let info = summarize(&header, &payload);
    Ok(info)
}

fn summarize(header: &PatchHeader, payload: &PatchPayload) -> PatchHeaderInfo {
    let mut created = 0;
    let mut modified = 0;
    let mut deleted = 0;
    for part in &payload.parts {
        match part.part_type {
            PatchPartType::Create => created += 1,
            PatchPartType::Modify => modified += 1,
            PatchPartType::Delete => deleted += 1,
        }
    }
    PatchHeaderInfo {
        version: header.version,
        expected_checksum: header.expected_checksum,
        computed_checksum: header.computed_checksum,
        is_valid: header.is_valid,
        compressed_len: header.compressed_len,
        notice_text: header.notice_text.clone(),
        created,
        modified,
        deleted,
        is_kmst1125: payload.is_kmst1125,
        old_hashes: payload.old_hashes.len(),
        parts: payload.parts.len(),
    }
}

/// 패치를 적용한다 (원본 `PatcherSession.PatchExecTask` 의 파일 적용 부분).
pub fn apply_patch_blocking(
    patch_path: &Path,
    old_root: &Path,
    out_root: &Path,
) -> Result<PatchApplyReport, String> {
    let src: Arc<dyn ByteSource> = wz_pool::open_file_arc(patch_path).map_err(|e| e.to_string())?;
    let header = PatchHeader::parse(&src).map_err(|e| e.to_string())?;
    let payload = header.read_patch(&src).map_err(|e| e.to_string())?;
    let report = apply_patch(&payload, old_root, out_root, &PatchApplyOptions::default())
        .map_err(|e| e.to_string())?;
    Ok(report)
}

impl PatcherPanelState {
    fn spawn_info(&mut self) {
        let Some(path) = self.patch_path.clone() else {
            self.status = "패치 파일을 선택하세요.".into();
            return;
        };
        self.running = true;
        self.status = format!("패치 정보 읽는 중: {}", path.display());
        self.header = None;
        self.report = None;
        let (tx, rx) = crossbeam_channel::unbounded();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let res = read_patch_info(&path).map(PatcherOutcome::Info);
            let _ = tx.send(res);
        });
    }

    fn spawn_apply(&mut self) {
        let Some(patch_path) = self.patch_path.clone() else {
            self.status = "패치 파일을 선택하세요.".into();
            return;
        };
        let Some(old_root) = self.ms_folder.clone() else {
            self.status = "메이플스토리 폴더를 선택하세요.".into();
            return;
        };
        let Some(out_root) = self.out_folder.clone() else {
            self.status = "출력 폴더를 선택하세요.".into();
            return;
        };
        self.running = true;
        self.status = format!("패치 적용 중: {}", patch_path.display());
        self.report = None;
        let (tx, rx) = crossbeam_channel::unbounded();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let res = apply_patch_blocking(&patch_path, &old_root, &out_root)
                .map(PatcherOutcome::Applied);
            let _ = tx.send(res);
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else {
            return;
        };
        let Ok(done) = rx.try_recv() else {
            return;
        };
        self.running = false;
        self.rx = None;
        match done {
            Ok(PatcherOutcome::Info(info)) => {
                self.status = format!(
                    "패치 정보: version={} valid={} parts={} (생성 {} / 수정 {} / 삭제 {})",
                    info.version,
                    info.is_valid,
                    info.parts,
                    info.created,
                    info.modified,
                    info.deleted
                );
                self.header = Some(info);
            }
            Ok(PatcherOutcome::Applied(report)) => {
                self.status = format!(
                    "적용 완료: 생성 {} / 수정 {} / 삭제 {} / 건너뜀 {} / 오류 {}",
                    report.created,
                    report.modified,
                    report.deleted,
                    report.skipped,
                    report.errors.len()
                );
                self.report = Some(report);
            }
            Err(e) => {
                self.status = format!("실패: {e}");
            }
        }
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut PatcherPanelState) {
    ui.heading("Patcher (패치 생성/적용)");

    // ── 파일 선택 (원본 buttonXOpen1/buttonXOpen2) ──
    ui.horizontal(|ui| {
        ui.label("패치 파일:");
        if let Some(p) = &state.patch_path {
            ui.label(p.display().to_string());
        } else {
            ui.label("(미선택)");
        }
        if ui.button("열기").clicked() {
            if let Some(path) = FileDialog::new()
                .add_filter("패치 파일", &["patch", "exe"])
                .pick_file()
            {
                state.patch_path = Some(path);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("메이플스토리 폴더:");
        if let Some(p) = &state.ms_folder {
            ui.label(p.display().to_string());
        } else {
            ui.label("(미선택)");
        }
        if ui.button("폴더 선택").clicked() {
            if let Some(dir) = FileDialog::new().pick_folder() {
                state.ms_folder = Some(dir);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("출력 폴더:");
        if let Some(p) = &state.out_folder {
            ui.label(p.display().to_string());
        } else {
            ui.label("(미선택)");
        }
        if ui.button("폴더 선택").clicked() {
            if let Some(dir) = FileDialog::new().pick_folder() {
                state.out_folder = Some(dir);
            }
        }
    });

    ui.separator();

    // ── 실행 ──
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!state.running, egui::Button::new("패치 정보"))
            .clicked()
        {
            state.spawn_info();
        }
        let ready =
            state.patch_path.is_some() && state.ms_folder.is_some() && state.out_folder.is_some();
        if ui
            .add_enabled(ready && !state.running, egui::Button::new("패치 적용"))
            .clicked()
        {
            state.spawn_apply();
        }
        if state.running {
            ui.spinner();
        }
    });

    if !state.status.is_empty() {
        ui.label(&state.status);
    }

    state.poll();

    // ── 결과 ──
    if let Some(info) = &state.header {
        ui.separator();
        ui.label(format!(
            "버전: {} / 체크섬: 기대 0x{:08X} 계산 0x{:08X} / 유효: {}",
            info.version, info.expected_checksum, info.computed_checksum, info.is_valid
        ));
        ui.label(format!(
            "압축 길이: {} bytes / KMST1125: {} / 旧 해시: {}",
            info.compressed_len, info.is_kmst1125, info.old_hashes
        ));
        if let Some(notice) = &info.notice_text {
            ui.label(format!("안내: {notice}"));
        }
    }
    if let Some(report) = &state.report {
        ui.separator();
        ui.label(format!(
            "생성 {} / 수정 {} / 삭제 {} / 건너뜀 {}",
            report.created, report.modified, report.deleted, report.skipped
        ));
        for error in report.errors.iter().take(20) {
            ui.label(format!("  {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_patch_file_is_an_error() {
        let err = read_patch_info(Path::new("does-not-exist.patch"));
        assert!(err.is_err());
    }
}
