//! wz-gui — FrmUpdater 워크플로 패널.
//!
//! 원본 `WzComparerR2/FrmUpdater.cs` + `Updater.cs` 의 업데이트 계획/검증
//! 워크플로를 `wz_db::updater` 로 이식한다.

use std::path::{Path, PathBuf};

use rfd::FileDialog;
use wz_db::updater::{build_plan, PlanStep, UpdatePlan, UpdaterError};

pub struct UpdaterPanelState {
    pub zip_path: PathBuf,
    pub install_root: PathBuf,
    pub dotnet_version: String,
    pub plan_summary: Vec<String>,
    pub status: String,
}

impl Default for UpdaterPanelState {
    fn default() -> Self {
        Self {
            zip_path: PathBuf::new(),
            install_root: PathBuf::from("."),
            dotnet_version: "net8.0".to_string(),
            plan_summary: Vec::new(),
            status: String::new(),
        }
    }
}

/// ZIP 아카이브와 설치 경로에서 업데이트 계획을 생성해 단계별 요약 줄을 반환한다.
pub fn preview_plan_lines(
    zip_path: &Path,
    install_root: &Path,
    dotnet_version: &str,
) -> Result<(UpdatePlan, Vec<String>), UpdaterError> {
    let plan = build_plan(zip_path, install_root, dotnet_version)?;
    let mut lines = Vec::new();
    for step in &plan.steps {
        let line = match step {
            PlanStep::Validate { entries } => format!("[VALIDATE] {entries} entries"),
            PlanStep::Extract { staging, files } => format!("[EXTRACT] {files} files -> {staging}"),
            PlanStep::Backup { path, sha256 } => format!("[BACKUP] {path} ({sha256})"),
            PlanStep::Delete { path, reason } => format!("[DELETE] {path} ({reason})"),
            PlanStep::Install {
                source,
                dest,
                replaces,
                ..
            } => {
                let tag = if *replaces { "REPLACE" } else { "NEW" };
                format!("[INSTALL/{tag}] {source} -> {dest}")
            }
            PlanStep::Cleanup { staging, backup } => format!("[CLEANUP] {staging}, {backup}"),
        };
        lines.push(line);
    }
    Ok((plan, lines))
}

pub fn show(ui: &mut egui::Ui, ustate: &mut UpdaterPanelState) {
    ui.horizontal(|ui| {
        ui.label("업데이트 ZIP:");
        let mut zip_str = ustate.zip_path.to_string_lossy().to_string();
        if ui.text_edit_singleline(&mut zip_str).changed() {
            ustate.zip_path = PathBuf::from(zip_str);
        }
        if ui.button("ZIP 선택").clicked() {
            if let Some(p) = FileDialog::new().add_filter("ZIP", &["zip"]).pick_file() {
                ustate.zip_path = p;
            }
        }
    });

    ui.horizontal(|ui| {
        ui.label("설치 폴더:");
        let mut dir_str = ustate.install_root.to_string_lossy().to_string();
        if ui.text_edit_singleline(&mut dir_str).changed() {
            ustate.install_root = PathBuf::from(dir_str);
        }
        if ui.button("폴더 선택").clicked() {
            if let Some(p) = FileDialog::new().pick_folder() {
                ustate.install_root = p;
            }
        }
    });

    ui.horizontal(|ui| {
        ui.label(".NET 타깃:");
        egui::ComboBox::from_id_salt("updater_dotnet")
            .selected_text(&ustate.dotnet_version)
            .show_ui(ui, |ui| {
                for v in ["net8.0", "net6.0", "net48", "net462"] {
                    ui.selectable_value(&mut ustate.dotnet_version, v.to_string(), v);
                }
            });

        if ui.button("업데이트 계획 생성").clicked() {
            match preview_plan_lines(
                &ustate.zip_path,
                &ustate.install_root,
                &ustate.dotnet_version,
            ) {
                Ok((plan, lines)) => {
                    ustate.status = format!(
                        "계획 생성 완료: {}단계 (대상 하위폴더: {})",
                        plan.steps.len(),
                        plan.target_sub_folder
                    );
                    ustate.plan_summary = lines;
                }
                Err(e) => {
                    ustate.status = format!("계획 실패: {e}");
                    ustate.plan_summary.clear();
                }
            }
        }
    });

    if !ustate.status.is_empty() {
        ui.label(&ustate.status);
    }

    if !ustate.plan_summary.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("updater_plan_steps")
            .max_height(120.0)
            .show(ui, |ui| {
                for line in &ustate.plan_summary {
                    ui.label(line);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_zip_returns_io_error() {
        let res = preview_plan_lines(
            Path::new("nonexistent_update_package.zip"),
            Path::new("."),
            "net8.0",
        );
        assert!(res.is_err());
    }
}
