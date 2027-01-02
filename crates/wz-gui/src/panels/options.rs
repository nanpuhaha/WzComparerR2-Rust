//! 옵션 창(원본 `FrmOptions`, #109).
//!
//! 원본처럼 실행 파일 옆 `Setting.config` 의 `WcR2` 섹션 일곱 값을 읽고 쓴다: 열 때 정렬,
//! 이미지 번호로 정렬, WZ 문자 인코딩, 확장 파일 자동 감지, IMG 검사 끄기, 업데이트 자동 확인,
//! 넥슨 OpenAPI 키(가리기 가능). 정렬 두 값은 트리에 바로 반영한다(원본 `sortWzNode` 는 파일을 열 때
//! 디렉터리 노드를 정렬한다). 나머지 값은 원본과 같은 파일에 저장해 두고, Rust 리더가 아직 쓰지 않는
//! 값은 창에 그렇게 적는다.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use wz_config::ConfigDocument;

use crate::prefs::Prefs;
use crate::shell::Arrangement;

/// 원본 `cmbWzEncoding` 항목: (코드 페이지, 이름).
pub const WZ_ENCODINGS: [(i32, &str); 7] = [
    (0, "기본"),
    (932, "Shift-JIS (JMS)"),
    (936, "GB2312 (CMS)"),
    (949, "EUC-KR (KMS)"),
    (950, "Big5 (TMS)"),
    (1252, "ISO-8859-1 (GMS)"),
    (-1, "ASCII"),
];

/// 트리 디렉터리 정렬(원본 `Wz_Node.Nodes.Sort` / `SortByImgID`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TreeSort {
    /// `StrCmpLogicalW` 자연 정렬.
    Natural,
    /// 둘 다 `<숫자>.img` 면 숫자로, 아니면 서수 비교.
    ImgId,
}

/// `WcR2` 섹션의 옵션 값.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WcR2Options {
    pub sort_on_open: bool,
    pub sort_by_img_id: bool,
    pub wz_encoding: i32,
    pub auto_detect_ext_files: bool,
    pub img_check_disabled: bool,
    pub auto_detect_update: bool,
    pub open_api_key: String,
}

impl Default for WcR2Options {
    /// `WcR2Config` 기본값.
    fn default() -> Self {
        Self::from_doc(&ConfigDocument::defaults())
    }
}

fn get_bool(doc: &ConfigDocument, key: &str, default: bool) -> bool {
    doc.get(&format!("WcR2.{key}"))
        .ok()
        .map_or(default, |v| v.display() == "true")
}

impl WcR2Options {
    /// 문서에서 읽는다. 없거나 틀린 값은 원본 기본값.
    #[must_use]
    pub fn from_doc(doc: &ConfigDocument) -> Self {
        Self {
            sort_on_open: get_bool(doc, "sortWzOnOpened", true),
            sort_by_img_id: get_bool(doc, "sortWzByImgID", false),
            wz_encoding: doc
                .get("WcR2.wzEncoding")
                .ok()
                .and_then(|v| v.display().parse().ok())
                .unwrap_or(0),
            auto_detect_ext_files: get_bool(doc, "autoDetectExtFiles", true),
            img_check_disabled: get_bool(doc, "imgCheckDisabled", false),
            auto_detect_update: get_bool(doc, "autoDetectUpdate", true),
            open_api_key: doc
                .get("WcR2.nexonOpenAPIKey")
                .ok()
                .map(|v| v.display())
                .unwrap_or_default(),
        }
    }

    /// 문서에 쓴다(`FrmOptions.Save`).
    ///
    /// # Errors
    ///
    /// 설정 경로나 값이 스키마에 맞지 않으면 그 문장.
    pub fn write_to(&self, doc: &mut ConfigDocument) -> Result<(), String> {
        let b = |v: bool| if v { "true" } else { "false" };
        let set = |doc: &mut ConfigDocument, key: &str, value: &str| {
            doc.set(&format!("WcR2.{key}"), value)
                .map_err(|e| e.to_string())
        };
        set(doc, "sortWzOnOpened", b(self.sort_on_open))?;
        set(doc, "sortWzByImgID", b(self.sort_by_img_id))?;
        set(doc, "wzEncoding", &self.wz_encoding.to_string())?;
        set(doc, "autoDetectExtFiles", b(self.auto_detect_ext_files))?;
        set(doc, "imgCheckDisabled", b(self.img_check_disabled))?;
        set(doc, "autoDetectUpdate", b(self.auto_detect_update))?;
        set(doc, "nexonOpenAPIKey", &self.open_api_key)?;
        Ok(())
    }

    /// 트리에 쓸 정렬. 열 때 정렬이 꺼져 있으면 파일 순서 그대로.
    #[must_use]
    pub fn tree_sort(&self) -> Option<TreeSort> {
        self.sort_on_open.then_some(if self.sort_by_img_id {
            TreeSort::ImgId
        } else {
            TreeSort::Natural
        })
    }
}

/// 원본 `Application.StartupPath/Setting.config`.
#[must_use]
pub fn default_config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default()
        .join("Setting.config")
}

fn img_id(name: &str) -> Option<i32> {
    let digits = name.strip_suffix(".img")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// 원본 `SortKey.CompareTo`: 둘 다 번호 이미지면 번호, 아니면 서수(UTF-16) 비교.
fn img_id_cmp(a: &str, b: &str) -> Ordering {
    match (img_id(a), img_id(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => a.encode_utf16().cmp(b.encode_utf16()),
    }
}

/// `names` 를 `sort` 대로 늘어놓은 자리 번호. 원본 비교는 섞인 이름에서 순서가 돌 수 있어
/// (번호 비교와 서수 비교가 다르다) 어떤 비교에서도 멈추지 않는 병합 정렬을 쓴다.
#[must_use]
pub fn sorted_order(names: &[&str], sort: TreeSort) -> Vec<usize> {
    let cmp = |a: usize, b: usize| match sort {
        TreeSort::Natural => wz_core::text::natural_cmp(names[a], names[b]),
        TreeSort::ImgId => img_id_cmp(names[a], names[b]),
    };
    let mut order: Vec<usize> = (0..names.len()).collect();
    let mut buf = order.clone();
    let mut width = 1;
    while width < order.len() {
        for start in (0..order.len()).step_by(width * 2) {
            let mid = (start + width).min(order.len());
            let end = (start + width * 2).min(order.len());
            let (mut i, mut j, mut k) = (start, mid, start);
            while i < mid && j < end {
                if cmp(order[j], order[i]) == Ordering::Less {
                    buf[k] = order[j];
                    j += 1;
                } else {
                    buf[k] = order[i];
                    i += 1;
                }
                k += 1;
            }
            buf[k..k + (mid - i)].copy_from_slice(&order[i..mid]);
            k += mid - i;
            buf[k..k + (end - j)].copy_from_slice(&order[j..end]);
        }
        std::mem::swap(&mut order, &mut buf);
        width *= 2;
    }
    order
}

/// 창 상태.
pub struct OptionsState {
    pub open: bool,
    pub path: PathBuf,
    /// 창에서 고치는 값(저장 전).
    pub draft: WcR2Options,
    /// 지금 쓰는 값(저장했거나 시작할 때 읽은 값).
    pub applied: WcR2Options,
    pub hide_key: bool,
    pub status: String,
    loaded: bool,
}

impl Default for OptionsState {
    fn default() -> Self {
        Self {
            open: false,
            path: default_config_path(),
            draft: WcR2Options::default(),
            applied: WcR2Options::default(),
            hide_key: true,
            status: String::new(),
            loaded: false,
        }
    }
}

impl OptionsState {
    /// 처음 한 번 설정 파일을 읽는다(없으면 기본값). 이번에 읽었으면 `true`.
    pub fn ensure_loaded(&mut self) -> bool {
        if self.loaded {
            return false;
        }
        self.loaded = true;
        self.reload();
        true
    }

    /// `path` 를 다시 읽는다.
    pub fn reload(&mut self) {
        match ConfigDocument::load_or_defaults(&self.path) {
            Ok((doc, _)) => {
                self.applied = WcR2Options::from_doc(&doc);
                self.draft = self.applied.clone();
                self.status.clear();
            }
            Err(err) => {
                self.status = format!("설정을 읽지 못했다: {err}");
            }
        }
    }

    /// 창의 값을 `path` 에 쓴다. 파일의 다른 섹션·값은 그대로 둔다.
    ///
    /// # Errors
    ///
    /// 읽기·쓰기에 실패하면 그 문장.
    pub fn save(&mut self) -> Result<(), String> {
        let (mut doc, _) = ConfigDocument::load_or_defaults(&self.path)
            .map_err(|err| format!("설정을 읽지 못했다: {err}"))?;
        self.draft.write_to(&mut doc)?;
        doc.save(&self.path)
            .map_err(|err| format!("설정을 쓰지 못했다: {err}"))?;
        self.applied = self.draft.clone();
        Ok(())
    }
}

/// 화면 방식 고르기. 고르면 바로 바뀌고 기억한다([`Prefs`], `gui.json`).
fn arrangement(ui: &mut egui::Ui, prefs: &mut Prefs, status: &mut String) {
    ui.strong("화면 방식");
    let mut picked = prefs.arrangement();
    for choice in Arrangement::ALL {
        ui.horizontal(|ui| {
            ui.radio_value(&mut picked, choice, choice.name());
            ui.weak(choice.about());
        });
    }
    if picked != prefs.arrangement() {
        if let Err(why) = prefs.set_arrangement(picked) {
            *status = why;
        }
    }
    ui.small("고르면 바로 바뀌고 기억해요. 열어 둔 파일과 맵은 그대로예요.");
}

/// 옵션 창. 저장하면 `true`(트리 정렬을 바꿔야 한다).
pub fn show(ctx: &egui::Context, state: &mut OptionsState, prefs: &mut Prefs) -> bool {
    if !state.open {
        return false;
    }
    let mut open = true;
    let mut saved = false;
    let mut close = false;
    egui::Window::new("옵션")
        .open(&mut open)
        .resizable(false)
        .show(ctx, |ui| {
            arrangement(ui, prefs, &mut state.status);
            ui.separator();
            ui.label(format!("설정 파일: {}", state.path.display()));
            let d = &mut state.draft;
            ui.checkbox(&mut d.sort_on_open, "WZ 파일을 열 때 정렬");
            ui.add_enabled(
                d.sort_on_open,
                egui::Checkbox::new(&mut d.sort_by_img_id, "이미지 번호(*.img)로 정렬"),
            );
            ui.horizontal(|ui| {
                ui.label("WZ 인코딩");
                let current = WZ_ENCODINGS
                    .iter()
                    .find(|(cp, _)| *cp == d.wz_encoding)
                    .map_or_else(|| d.wz_encoding.to_string(), |(_, n)| (*n).to_string());
                egui::ComboBox::from_id_salt("options_wz_encoding")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (cp, name) in WZ_ENCODINGS {
                            ui.selectable_value(&mut d.wz_encoding, cp, name);
                        }
                    });
            });
            ui.checkbox(&mut d.auto_detect_ext_files, "확장 WZ 파일 자동 감지");
            ui.checkbox(&mut d.img_check_disabled, "IMG 검사 끄기");
            ui.checkbox(&mut d.auto_detect_update, "시작할 때 업데이트 확인");
            ui.small(
                "인코딩·확장 파일·IMG 검사·업데이트 값은 원본과 같은 파일에 저장한다. \
                 이 프로그램의 WZ 읽기에는 아직 쓰지 않는다.",
            );
            ui.horizontal(|ui| {
                ui.label("넥슨 OpenAPI 키");
                ui.add(
                    egui::TextEdit::singleline(&mut d.open_api_key)
                        .password(state.hide_key)
                        .desired_width(220.0),
                );
                ui.checkbox(&mut state.hide_key, "가리기");
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("저장").clicked() {
                    match state.save() {
                        Ok(()) => {
                            saved = true;
                            close = true;
                        }
                        Err(err) => state.status = err,
                    }
                }
                if ui.button("취소").clicked() {
                    state.draft = state.applied.clone();
                    close = true;
                }
            });
            if !state.status.is_empty() {
                ui.label(&state.status);
            }
        });
    if !open {
        state.draft = state.applied.clone();
    }
    state.open = open && !close;
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_wcr2config() {
        let o = WcR2Options::default();
        assert!(o.sort_on_open && !o.sort_by_img_id);
        assert_eq!(o.wz_encoding, 0);
        assert!(o.auto_detect_ext_files && !o.img_check_disabled && o.auto_detect_update);
        assert!(o.open_api_key.is_empty());
        assert_eq!(o.tree_sort(), Some(TreeSort::Natural));
    }

    #[test]
    fn options_round_trip_and_keep_other_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Setting.config");
        let mut doc = ConfigDocument::defaults();
        doc.set("WcR2.CharaSim.skill.showID", "false").unwrap();
        doc.save(&path).unwrap();
        let mut state = OptionsState {
            path: path.clone(),
            ..OptionsState::default()
        };
        state.ensure_loaded();
        state.draft = WcR2Options {
            sort_on_open: true,
            sort_by_img_id: true,
            wz_encoding: 949,
            auto_detect_ext_files: false,
            img_check_disabled: true,
            auto_detect_update: false,
            open_api_key: "키-<&>".into(),
        };
        state.save().unwrap();
        let doc = ConfigDocument::load(&path).unwrap();
        assert_eq!(WcR2Options::from_doc(&doc), state.draft);
        assert_eq!(
            doc.get("WcR2.CharaSim.skill.showID").unwrap().display(),
            "false"
        );
        assert_eq!(state.applied.tree_sort(), Some(TreeSort::ImgId));
    }

    #[test]
    fn missing_file_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = OptionsState {
            path: dir.path().join("none.config"),
            ..OptionsState::default()
        };
        state.ensure_loaded();
        assert_eq!(state.applied, WcR2Options::default());
        assert!(state.status.is_empty());
    }

    #[test]
    fn natural_and_img_id_orders() {
        let names = ["10.img", "2.img", "a.img", "1.img"];
        let natural: Vec<&str> = sorted_order(&names, TreeSort::Natural)
            .into_iter()
            .map(|i| names[i])
            .collect();
        assert_eq!(natural, ["1.img", "2.img", "10.img", "a.img"]);
        let ids = ["0100.img", "20.img", "3.img"];
        let by_id: Vec<&str> = sorted_order(&ids, TreeSort::ImgId)
            .into_iter()
            .map(|i| ids[i])
            .collect();
        assert_eq!(by_id, ["3.img", "20.img", "0100.img"]);
        // 원본 비교가 돌 수 있는 섞인 이름도 멈추지 않고 모두 남는다.
        let mixed = ["10.img", "1a", "2.img", "b", "01.img"];
        let mut order = sorted_order(&mixed, TreeSort::ImgId);
        order.sort_unstable();
        assert_eq!(order, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn img_ids_need_digits_only() {
        assert_eq!(img_id("123.img"), Some(123));
        assert_eq!(img_id(".img"), None);
        assert_eq!(img_id("12a.img"), None);
        assert_eq!(img_id("123.IMG"), None);
        assert_eq!(img_id("99999999999.img"), None);
    }
}
