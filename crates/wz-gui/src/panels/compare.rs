// wz-gui — EasyCompare HTML 단일 파일 비교 패널.
// 원본 `MainForm.btnEasyCompare_Click` (#17 워크플로 동등 (B)) 의 GUI 이식이다.
//
// 워크플로 대조 (원본 → Rust):
//   openedWz.Count < 2 거부        → 파일 A/B 둘 다 선택해야 활성화 (h2b01)
//   FolderBrowserDialog (출력폴더) → `rfd::FileDialog::pick_folder`
//   cmbComparePng                  → `ComboBox` (SizeOnly/SizeAndDataLength/Pixel)
//   chkResolvePngLink 등 5종 체크 → `EasyOptions` 매핑 (CLI와 동일)
//   EasyCompareWzFiles(new, old)   → `wz_diff::load_easy_file` +
//                                    `easy_compare_files` + index.html 쓰기
//   순서교환 Yes/No 루프           → `순서 교환` 버튼
//   StateInfo/StateDetail          → `status` 문자열 (페이지별 건수)
//
// `OutputPng` 를 켜면 CLI·`archive.easy_compare` 와 같은 `wz_app::ops::EasyAssetWriter` 가
// 바뀐 캔버스·사운드를 `{page}_files/` 에 PNG·MP3 로 쓴다(#107). `ResolvePngLink`
// 해석은 원본과 달리 아직 승격하지 않았다 (옵션만 노출).

use std::path::PathBuf;

use rfd::FileDialog;
use wz_diff::easy_compare::{
    easy_compare_files, load_easy_file, EasyOptions, EasyReport, SystemClock,
};
use wz_diff::PngComparison;

/// 페이지 하나의 산출물 요약 (원본 StateInfo/StateDetail 상당).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparePageSummary {
    pub kind: String,
    pub path: PathBuf,
    pub changed: usize,
    pub added: usize,
    pub removed: usize,
}

pub type CompareDone = Result<(Vec<ComparePageSummary>, PathBuf), String>;

pub fn run_compare_blocking(
    new_path: &std::path::Path,
    old_path: &std::path::Path,
    out: &std::path::Path,
    opts: &EasyOptions,
) -> CompareDone {
    let (old_file, old_version) = load_easy_file(old_path).map_err(|e| format!("open old: {e}"))?;
    let (new_file, new_version) = load_easy_file(new_path).map_err(|e| format!("open new: {e}"))?;

    if new_file.kind == "Base" || old_file.kind == "Base" {
        return Err("Base WZ 의 하위 파일 분할 비교는 아직 미이식입니다. \
             단일 타입 WZ(Character_000.wz 등)를 지정하세요."
            .to_string());
    }

    let not_cancelled = || false;
    let writer = if opts.output_png {
        Some(
            wz_app::ops::EasyAssetWriter::open(new_path, old_path, None, &not_cancelled)
                .map_err(|e| e.message)?,
        )
    } else {
        None
    };
    let mut report = EasyReport::default();
    easy_compare_files(
        &new_file,
        &old_file,
        out,
        &mut report,
        opts,
        &SystemClock,
        writer.as_ref().map(|w| w as &dyn wz_diff::AssetSink),
    )
    .map_err(|e| e.to_string())?;
    let index = report.index_document(new_version, old_version);
    std::fs::write(out.join("index.html"), index.as_bytes()).map_err(|e| e.to_string())?;

    let pages = report
        .pages
        .iter()
        .map(|p| ComparePageSummary {
            kind: p.kind.clone(),
            path: p.path.clone(),
            changed: p.changed,
            added: p.added,
            removed: p.removed,
        })
        .collect();
    Ok((pages, out.to_path_buf()))
}

#[derive(Default)]
pub struct ComparePanelState {
    pub new_path: Option<PathBuf>,
    pub old_path: Option<PathBuf>,
    pub out_dir: Option<PathBuf>,
    pub png_comparison: Option<PngComparison>,
    pub resolve_png_link: bool,
    pub output_png: bool,
    pub output_added_img: bool,
    pub output_removed_img: bool,
    pub hash_png_file_name: bool,
    pub running: bool,
    pub status: String,
    pub result: Option<(Vec<ComparePageSummary>, PathBuf)>,
    pub rx: Option<crossbeam_channel::Receiver<CompareDone>>,
}

impl ComparePanelState {
    pub fn swap_paths(&mut self) {
        std::mem::swap(&mut self.new_path, &mut self.old_path);
    }

    pub fn options(&self) -> EasyOptions {
        EasyOptions {
            output_png: self.output_png,
            output_added_img: self.output_added_img,
            output_removed_img: self.output_removed_img,
            hash_png_file_name: self.hash_png_file_name,
            png_comparison: self.png_comparison.unwrap_or_default(),
            resolve_png_link: self.resolve_png_link,
            ..EasyOptions::default()
        }
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut ComparePanelState, _ctx: &egui::Context) {
    ui.heading("비교 (Easy Compare)");

    // ── 파일 선택 (openedWz 2개) ──
    if let Some(p) = &state.new_path {
        ui.label(format!("New (비교 대상): {}", p.display()));
    } else {
        ui.label("New (비교 대상): (미선택)");
    }
    if ui.button("New 파일 열기").clicked() {
        if let Some(path) = FileDialog::new()
            .add_filter("WZ files", &["wz"])
            .pick_file()
        {
            state.new_path = Some(path);
        }
    }

    if let Some(p) = &state.old_path {
        ui.label(format!("Old (기준): {}", p.display()));
    } else {
        ui.label("Old (기준): (미선택)");
    }
    if ui.button("Old 파일 열기").clicked() {
        if let Some(path) = FileDialog::new()
            .add_filter("WZ files", &["wz"])
            .pick_file()
        {
            state.old_path = Some(path);
        }
    }

    if ui.button("순서 교환").clicked() {
        state.swap_paths();
    }

    // ── 출력 폴더 (FolderBrowserDialog) ──
    if let Some(d) = &state.out_dir {
        ui.label(format!("출력 폴더: {}", d.display()));
    } else {
        ui.label("출력 폴더: (미선택)");
    }
    if ui.button("폴더 선택").clicked() {
        if let Some(dir) = FileDialog::new().pick_folder() {
            state.out_dir = Some(dir);
        }
    }

    ui.separator();

    // ── 옵션 (cmbComparePng + chk*) ──
    let mut png = state.png_comparison.unwrap_or_default();
    egui::ComboBox::from_label("PNG 비교")
        .selected_text(match png {
            PngComparison::SizeOnly => "SizeOnly",
            PngComparison::Pixel => "Pixel",
            PngComparison::SizeAndDataLength => "SizeAndDataLength",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut png, PngComparison::SizeOnly, "SizeOnly");
            ui.selectable_value(
                &mut png,
                PngComparison::SizeAndDataLength,
                "SizeAndDataLength",
            );
            ui.selectable_value(&mut png, PngComparison::Pixel, "Pixel");
        });
    state.png_comparison = Some(png);

    ui.checkbox(&mut state.resolve_png_link, "ResolvePngLink");
    ui.checkbox(&mut state.output_png, "OutputPng");
    ui.checkbox(&mut state.output_added_img, "OutputAddedImg");
    ui.checkbox(&mut state.output_removed_img, "OutputRemovedImg");
    ui.checkbox(&mut state.hash_png_file_name, "HashPngFileName");

    ui.separator();

    // ── 비교 시작 (EasyCompareWzFiles) ──
    let ready = state.new_path.is_some() && state.old_path.is_some() && state.out_dir.is_some();
    let btn = ui.add_enabled(ready && !state.running, egui::Button::new("비교 시작"));
    if btn.clicked() {
        let new_path = state.new_path.clone().unwrap();
        let old_path = state.old_path.clone().unwrap();
        let out = state.out_dir.clone().unwrap();
        let opts = state.options();
        state.running = true;
        state.status = format!(
            "비교 중: {} ({} ← {})",
            out.display(),
            new_path.display(),
            old_path.display()
        );
        state.result = None;
        let (tx, rx) = crossbeam_channel::unbounded();
        state.rx = Some(rx);
        std::thread::spawn(move || {
            let res = run_compare_blocking(&new_path, &old_path, &out, &opts);
            let _ = tx.send(res);
        });
    }

    if !state.status.is_empty() {
        ui.label(&state.status);
    }

    // ── 워커 결과 폴링 (UI 스레드는 블로킹 I/O 하지 않는다) ──
    if let Some(rx) = &state.rx {
        if let Ok(done) = rx.try_recv() {
            state.running = false;
            state.rx = None;
            match done {
                Ok((pages, root)) => {
                    state.status = format!("비교 완료: {} 페이지", pages.len());
                    state.result = Some((pages, root));
                }
                Err(e) => {
                    state.status = format!("비교 실패: {e}");
                }
            }
        }
    }

    if let Some((pages, root)) = &state.result {
        ui.label(format!("산출: {} (index.html)", root.display()));
        for p in pages {
            ui.label(format!(
                "{}: 변경 {} / 추가 {} / 제거 {} → {}",
                p.kind,
                p.changed,
                p.added,
                p.removed,
                p.path.display()
            ));
        }
        if ui.button("폴더 열기").clicked() {
            let _ = open_folder(root);
        }
    }
}

#[cfg(target_os = "windows")]
fn open_folder(dir: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new("explorer")
        .arg(dir)
        .spawn()
        .map(|_| ())
}

#[cfg(not(target_os = "windows"))]
fn open_folder(dir: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(dir)
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_compare_reports_zero_diffs() {
        let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
            return;
        };
        let wz = root.join("Map/Map/Map0/Map0_000.wz");
        if !wz.exists() {
            return;
        }
        let out = std::env::temp_dir().join(format!(
            "wz_easy_gui_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let (pages, root) = run_compare_blocking(&wz, &wz, &out, &EasyOptions::default()).unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].changed, 0);
        assert_eq!(pages[0].added, 0);
        assert_eq!(pages[0].removed, 0);
        assert!(root.join("index.html").exists());
        assert!(root.join("Map.html").exists());
        let html = std::fs::read_to_string(root.join("Map.html")).unwrap();
        assert!(html.contains("<a name=\"m_0\">변경:0</a>"));
        let _ = std::fs::remove_dir_all(&out);
    }
}
