// wz-gui — Config / FrmCustomCSS 워크플로 패널.
// 원본 `WzComparerR2/MainForm` 의 설정 열기 경로 + `FrmCustomCSS.cs` 의 GUI 이식이다
// (#18 워크플로 동등 (B)).
//
// 워크플로 대조 (원본 → Rust):
//   ConfigManager.Reload/Save + FrmOptions/FrmCustomCSS 열기
//     → `wz_config::ConfigDocument` 로드/저장 + 섹션 그리드
//   FrmCustomCSS 9개 색 picker + 다크/라이트 토글 + 미리보기
//     → `WcR2.CustomCSS` 속성 9개 + 모드 토글 + 미리보기 라인
//
// 원본 `ConfigManager` 는 `Application.StartupPath/Setting.config` 를 쓰지만,
// 이 패널은 경로를 명시적으로 받는다 (CLI `wz config` 와 같은 규칙).
// `eStyle`/WinForms 창 상태 같은 Windows 전용 값은 값 모델로만 표시한다.

use std::path::PathBuf;

use rfd::FileDialog;
use wz_config::{ConfigDocument, PropValue, ScalarKind, Value};

/// 다크/라이트 프리셋 (`FrmCustomCSS.btnDefault_Click` 의 9개 색).
///
/// 원본은 `Color.FromArgb(Int32.Parse("ff000000", HexNumber))` 로 설정하므로
/// 이름 없는 색이다. `ConfigColor::from_argb` 와 같다.
pub const DARK_PRESET: [u32; 9] = [
    0xFF00_0000, // backgroundColor
    0xFFFF_FFFF, // normalTextColor
    0xFF00_3049, // changedBackgroundColor
    0xFF00_0000, // addedBackgroundColor
    0xFF46_2306, // removedBackgroundColor
    0xFFFF_FFFF, // changedTextColor
    0xFFFF_FFFF, // addedTextColor
    0xFFFF_FFFF, // removedTextColor
    0xFFFF_FFFF, // hyperlinkColor
];

pub const LIGHT_PRESET: [u32; 9] = [
    0xFFFF_FFFF, // backgroundColor
    0xFF00_0000, // normalTextColor
    0xFFFF_F4C4, // changedBackgroundColor
    0xFFEB_F2F8, // addedBackgroundColor
    0xFFFF_FFFF, // removedBackgroundColor
    0xFF00_0000, // changedTextColor
    0xFF00_0000, // addedTextColor
    0xFF00_0000, // removedTextColor
    0xFF00_00FF, // hyperlinkColor
];

/// `WcR2.CustomCSS` 의 9개 속성 이름 (스키마 순서).
pub const CUSTOM_CSS_PROPS: [&str; 9] = [
    "backgroundColor",
    "normalTextColor",
    "changedBackgroundColor",
    "addedBackgroundColor",
    "removedBackgroundColor",
    "changedTextColor",
    "addedTextColor",
    "removedTextColor",
    "hyperlinkColor",
];

/// 패널 상태.
#[derive(Default)]
pub struct ConfigPanelState {
    pub path: Option<PathBuf>,
    pub doc: Option<ConfigDocument>,
    pub status: String,
    pub section: String,
    pub edit_path: String,
    pub edit_value: String,
    /// 다크 모드 토글. 원본 `FrmCustomCSS.DarkMode`.
    pub dark_mode: bool,
}

impl ConfigPanelState {
    pub fn load(&mut self, path: PathBuf) {
        match ConfigDocument::load_or_defaults(&path) {
            Ok((doc, existed)) => {
                self.path = Some(path.clone());
                self.doc = Some(doc);
                self.section = "WcR2".into();
                self.status = if existed {
                    format!("설정 로드: {}", path.display())
                } else {
                    format!("기본값 생성: {}", path.display())
                };
                self.sync_dark_mode();
            }
            Err(e) => {
                self.status = format!("설정 로드 실패: {e}");
            }
        }
    }

    pub fn save(&mut self) {
        let Some(path) = self.path.clone() else {
            self.status = "저장할 경로가 없습니다.".into();
            return;
        };
        let Some(doc) = &self.doc else {
            self.status = "문서가 없습니다.".into();
            return;
        };
        match doc.save(&path) {
            Ok(()) => self.status = format!("저장: {}", path.display()),
            Err(e) => self.status = format!("저장 실패: {e}"),
        }
    }

    /// `WcR2.CustomCSS` 색이 다크 프리셋과 같은지 (`FrmCustomCSS.LoadConfig` 판정).
    pub fn sync_dark_mode(&mut self) {
        let Some(doc) = &self.doc else {
            return;
        };
        let colors = custom_css_colors(doc);
        self.dark_mode = colors == DARK_PRESET;
    }

    /// 원본 `FrmCustomCSS` 프리셋 토글.
    pub fn apply_preset(&mut self, dark: bool) {
        for (i, argb) in (if dark { DARK_PRESET } else { LIGHT_PRESET })
            .iter()
            .enumerate()
        {
            self.set_custom_css_color(i, *argb);
        }
        self.dark_mode = dark;
    }

    fn set_custom_css_color(&mut self, index: usize, argb: u32) {
        let Some(doc) = &mut self.doc else {
            return;
        };
        let Some(name) = CUSTOM_CSS_PROPS.get(index) else {
            return;
        };
        let color = wz_config::ConfigColor::from_argb(argb);
        let path = format!("WcR2.CustomCSS.{name}");
        let _ = doc.set(&path, &color.to_config_string());
    }

    pub fn set_edit(&mut self) {
        let Some(doc) = &mut self.doc else {
            self.status = "문서가 없습니다.".into();
            return;
        };
        match doc.set(&self.edit_path, &self.edit_value) {
            Ok(()) => {
                self.status = format!("{} = {}", self.edit_path, self.edit_value);
                self.sync_dark_mode();
            }
            Err(e) => self.status = format!("설정 실패: {e}"),
        }
    }
}

/// `WcR2.CustomCSS` 의 9개 색을 스키마 순서로 모은다.
pub fn custom_css_colors(doc: &ConfigDocument) -> [u32; 9] {
    let mut out = [0u32; 9];
    let Some(section) = doc.section("WcR2.CustomCSS") else {
        return out;
    };
    for (i, prop) in section.props.iter().enumerate() {
        if let PropValue::Attribute {
            value: Value::Color(Some(color)),
            ..
        } = prop
        {
            out[i] = color.argb;
        }
    }
    out
}

fn kind_name(kind: ScalarKind) -> &'static str {
    match kind {
        ScalarKind::Str => "string",
        ScalarKind::Bool => "bool",
        ScalarKind::Int => "int",
        ScalarKind::Long => "long",
        ScalarKind::Float => "float",
        ScalarKind::Enum(_) => "enum",
        ScalarKind::Color => "color",
        ScalarKind::NullableInt => "int?",
        ScalarKind::IntArray => "int[]",
    }
}

fn is_custom_css_section(section: &str) -> bool {
    section == "WcR2.CustomCSS"
}

pub fn show(ui: &mut egui::Ui, state: &mut ConfigPanelState) {
    ui.heading("Config (Setting.config)");

    // ── 경로/로드/저장 ──
    ui.horizontal(|ui| {
        ui.label("경로:");
        if let Some(p) = &state.path {
            ui.label(p.display().to_string());
        } else {
            ui.label("(미선택)");
        }
        if ui.button("열기").clicked() {
            if let Some(path) = FileDialog::new()
                .add_filter("설정", &["config"])
                .pick_file()
            {
                state.load(path);
            }
        }
        if ui.button("새 파일").clicked() {
            if let Some(path) = FileDialog::new()
                .add_filter("설정", &["config"])
                .save_file()
            {
                state.load(path);
            }
        }
        if ui.button("저장").clicked() {
            state.save();
        }
    });
    if !state.status.is_empty() {
        ui.label(&state.status);
    }

    if state.doc.is_none() {
        ui.label("Setting.config 를 열어 주세요.");
        return;
    }

    ui.separator();

    // ── 섹션 선택 ──
    ui.horizontal(|ui| {
        ui.label("섹션:");
        egui::ComboBox::from_id_salt("config_section")
            .selected_text(&state.section)
            .show_ui(ui, |ui| {
                for s in state.doc.as_ref().unwrap().sections() {
                    ui.selectable_value(
                        &mut state.section,
                        s.schema.name.to_string(),
                        s.schema.name,
                    );
                }
            });
    });

    if is_custom_css_section(&state.section) {
        show_custom_css(ui, state);
        return;
    }

    // ── 일반 섹션 그리드 ──
    egui::ScrollArea::vertical()
        .max_height(280.0)
        .show(ui, |ui| {
            egui::Grid::new("config_grid")
                .striped(true)
                .num_columns(3)
                .show(ui, |ui| {
                    ui.strong("이름");
                    ui.strong("타입");
                    ui.strong("값");
                    ui.end_row();
                    for prop in &state
                        .doc
                        .as_ref()
                        .unwrap()
                        .section(&state.section)
                        .unwrap()
                        .props
                    {
                        match prop {
                            PropValue::Item { schema, value }
                            | PropValue::Attribute { schema, value } => {
                                ui.label(schema.name);
                                ui.label(kind_name(schema.kind));
                                ui.label(value.display());
                                ui.end_row();
                            }
                            PropValue::Nested { schema, fields } => {
                                for field in fields {
                                    ui.label(format!("{}.{}", schema.name, field.schema.name));
                                    ui.label(kind_name(field.schema.kind));
                                    ui.label(field.value.display());
                                    ui.end_row();
                                }
                            }
                            PropValue::RecentDocuments(docs) => {
                                ui.label("recentDocuments");
                                ui.label("list");
                                ui.label(format!("{} 항목", docs.len()));
                                ui.end_row();
                            }
                            PropValue::PatcherSettings(entries) => {
                                ui.label("patcherSettings");
                                ui.label("list");
                                ui.label(format!("{} 항목", entries.len()));
                                ui.end_row();
                            }
                        }
                    }
                });
        });

    // ── 값 편집 ──
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("경로:");
        ui.text_edit_singleline(&mut state.edit_path);
    });
    ui.horizontal(|ui| {
        ui.label("값:");
        ui.text_edit_singleline(&mut state.edit_value);
        if ui.button("설정").clicked() {
            state.set_edit();
        }
    });
}

fn show_custom_css(ui: &mut egui::Ui, state: &mut ConfigPanelState) {
    // 원본 FrmCustomCSS 는 9개 색을 color picker 로 노출하고 다크/라이트를 토글한다.
    ui.horizontal(|ui| {
        ui.label("모드:");
        if ui.button("다크 모드").clicked() {
            state.apply_preset(true);
        }
        if ui.button("라이트 모드").clicked() {
            state.apply_preset(false);
        }
        ui.label(if state.dark_mode {
            "(다크)"
        } else {
            "(라이트)"
        });
    });

    let colors = custom_css_colors(state.doc.as_ref().unwrap());
    let mut changed: Option<(usize, u32)> = None;
    ui.horizontal_wrapped(|ui| {
        for (i, name) in CUSTOM_CSS_PROPS.iter().enumerate() {
            let argb = colors[i];
            let mut srgba = [
                ((argb >> 16) & 0xFF) as u8,
                ((argb >> 8) & 0xFF) as u8,
                (argb & 0xFF) as u8,
                ((argb >> 24) & 0xFF) as u8,
            ];
            ui.vertical(|ui| {
                ui.label(*name);
                if ui
                    .color_edit_button_srgba_unmultiplied(&mut srgba)
                    .changed()
                {
                    let new_argb = u32::from_be_bytes([srgba[3], srgba[0], srgba[1], srgba[2]]);
                    changed = Some((i, new_argb));
                }
            });
        }
    });
    if let Some((i, argb)) = changed {
        state.set_custom_css_color(i, argb);
        state.sync_dark_mode();
    }

    // 미리보기 (원본 richTextBoxEx1 의 5개 라인).
    ui.separator();
    ui.label("미리보기:");
    let bg = colors[0];
    let normal = colors[1];
    let changed_bg = colors[2];
    let added_bg = colors[3];
    let removed_bg = colors[4];
    let changed_fg = colors[5];
    let added_fg = colors[6];
    let removed_fg = colors[7];
    let hyperlink = colors[8];

    let preview_lines = [
        ("하이퍼 링크", hyperlink, bg),
        ("기본 텍스트", normal, bg),
        ("변경 내용 텍스트", changed_fg, changed_bg),
        ("추가 내용 텍스트", added_fg, added_bg),
        ("제거 내용 텍스트", removed_fg, removed_bg),
    ];
    for (text, fg, back) in preview_lines {
        let fg_c = egui::Color32::from_rgba_unmultiplied(
            ((fg >> 16) & 0xFF) as u8,
            ((fg >> 8) & 0xFF) as u8,
            (fg & 0xFF) as u8,
            ((fg >> 24) & 0xFF) as u8,
        );
        let bg_c = egui::Color32::from_rgba_unmultiplied(
            ((back >> 16) & 0xFF) as u8,
            ((back >> 8) & 0xFF) as u8,
            (back & 0xFF) as u8,
            ((back >> 24) & 0xFF) as u8,
        );
        ui.colored_label(fg_c, text).on_hover_ui(|ui| {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)),
                egui::CornerRadius::ZERO,
                bg_c,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_preset_matches_original_defaults() {
        // 원본 btnDefault_Click 의 다크 프리셋 9개 값.
        assert_eq!(DARK_PRESET[0], 0xFF00_0000);
        assert_eq!(DARK_PRESET[1], 0xFFFF_FFFF);
        assert_eq!(DARK_PRESET[2], 0xFF00_3049);
        assert_eq!(DARK_PRESET[3], 0xFF00_0000);
        assert_eq!(DARK_PRESET[4], 0xFF46_2306);
        assert_eq!(DARK_PRESET[5], 0xFFFF_FFFF);
        assert_eq!(DARK_PRESET[6], 0xFFFF_FFFF);
        assert_eq!(DARK_PRESET[7], 0xFFFF_FFFF);
        assert_eq!(DARK_PRESET[8], 0xFFFF_FFFF);
    }

    #[test]
    fn light_preset_matches_schema_defaults() {
        let doc = ConfigDocument::defaults();
        assert_eq!(custom_css_colors(&doc), LIGHT_PRESET);
    }

    #[test]
    fn default_document_has_seven_sections() {
        let doc = ConfigDocument::defaults();
        assert_eq!(doc.sections().len(), 7);
    }

    #[test]
    fn set_round_trips_scalar_values() {
        let mut doc = ConfigDocument::defaults();
        doc.set("WcR2.sortWzOnOpened", "false").unwrap();
        assert_eq!(doc.get("WcR2.sortWzOnOpened").unwrap().display(), "false");
        doc.set("WcR2.CharaSim.skill.defaultLevel", "LevelMaxWithCO")
            .unwrap();
        assert_eq!(
            doc.get("WcR2.CharaSim.skill.defaultLevel")
                .unwrap()
                .display(),
            "LevelMaxWithCO"
        );
    }

    #[test]
    fn invalid_value_is_rejected() {
        let mut doc = ConfigDocument::defaults();
        assert!(doc.set("WcR2.sortWzOnOpened", "yes").is_err());
        assert!(doc.set("WcR2.CharaSim.skill.defaultLevel", "Nope").is_err());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "wz-gui-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Setting.config");
        {
            let mut doc = ConfigDocument::defaults();
            doc.set("WcR2.sortWzOnOpened", "false").unwrap();
            doc.save(&path).unwrap();
        }
        let (doc, existed) = ConfigDocument::load_or_defaults(&path).unwrap();
        assert!(existed);
        assert_eq!(doc.get("WcR2.sortWzOnOpened").unwrap().display(), "false");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_css_preset_round_trip() {
        let mut doc = ConfigDocument::defaults();
        assert_eq!(custom_css_colors(&doc), LIGHT_PRESET);
        doc.set("WcR2.CustomCSS.backgroundColor", "0, 0, 0")
            .unwrap();
        let colors = custom_css_colors(&doc);
        assert_eq!(colors[0], DARK_PRESET[0]);
        assert_eq!(colors[1], LIGHT_PRESET[1]);
    }
}
