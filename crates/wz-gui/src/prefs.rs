//! 이 GUI 만의 설정(`gui.json`). 원본과 나눠 쓰는 `Setting.config` 에는 원본에 없는 값을 넣지 않는다.
//!
//! | 운영체제 | 위치 |
//! |---|---|
//! | Linux | `$XDG_CONFIG_HOME/wzcr/gui.json` (없으면 `~/.config/wzcr/gui.json`) |
//! | macOS | `~/Library/Application Support/wzcr/gui.json` |
//! | Windows | `%APPDATA%\wzcr\gui.json` |
//!
//! 데몬의 `daemon.toml` 과 같은 폴더다. `WZ_GUI_CONFIG` 가 있으면 그 파일을 쓴다.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::shell::Arrangement;

/// 설정 파일 경로를 정하는 환경 변수.
pub const CONFIG_ENV: &str = "WZ_GUI_CONFIG";

/// 저장하는 값.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PrefsFile {
    /// 화면 방식의 이름([`Arrangement::id`]). 모르는 이름(새 버전이 쓴 것)이면 처음 값을 쓴다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<String>,
    /// 도감이 읽는 게임 데이터 폴더.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_root: Option<PathBuf>,
    /// 패치를 견줄 이전 버전의 데이터 폴더.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_root: Option<PathBuf>,
    /// 이 버전이 모르는 값. 다시 쓸 때 지우지 않는다.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

/// 설정과 그 파일.
#[derive(Debug, Default)]
pub struct Prefs {
    path: Option<PathBuf>,
    file: PrefsFile,
    /// 파일을 읽지 못했다. 고칠 수 있게 덮어쓰지 않는다.
    unreadable: bool,
}

impl Prefs {
    /// 설정 파일을 읽는다. 없으면 처음 값이다. 읽지 못하면 그 문장도 돌려준다.
    pub fn load(path: Option<PathBuf>) -> (Self, Option<String>) {
        let mut prefs = Self {
            path,
            ..Self::default()
        };
        let Some(path) = &prefs.path else {
            return (prefs, None);
        };
        match read(path) {
            Ok(file) => {
                prefs.file = file.unwrap_or_default();
                (prefs, None)
            }
            Err(err) => {
                let message = format!("화면 설정을 읽지 못했어요 ({}): {err}", path.display());
                prefs.unreadable = true;
                (prefs, Some(message))
            }
        }
    }

    /// 고른 화면 방식.
    pub fn arrangement(&self) -> Arrangement {
        self.file
            .arrangement
            .as_deref()
            .and_then(Arrangement::from_id)
            .unwrap_or_default()
    }

    /// 화면 방식을 바꾸고 저장한다. 저장하지 못해도 이번에는 바뀐 방식을 쓴다.
    ///
    /// # Errors
    ///
    /// 파일을 쓰지 못하면 그 문장.
    pub fn set_arrangement(&mut self, arrangement: Arrangement) -> Result<(), String> {
        self.change(|file| file.arrangement = Some(arrangement.id().to_owned()))
    }

    /// 값을 바꾸고 저장한다. 그 사이 다른 창이 저장한 값을 지우지 않게, 파일을 다시 읽어 바꾼 값만 얹는다.
    fn change(&mut self, set: impl Fn(&mut PrefsFile)) -> Result<(), String> {
        if let Some(path) = &self.path {
            // 그 사이 읽지 못하게 된 파일도 덮어쓰지 않는다. 고쳐지면 다시 저장한다.
            match read(path) {
                Ok(file) => {
                    self.unreadable = false;
                    if let Some(file) = file {
                        self.file = file;
                    }
                }
                Err(_) => self.unreadable = true,
            }
        }
        set(&mut self.file);
        self.save()
    }

    /// 고른 게임 데이터 폴더.
    pub fn data_root(&self) -> Option<PathBuf> {
        self.file.data_root.clone()
    }

    /// 게임 데이터 폴더를 바꾸고 저장한다.
    ///
    /// # Errors
    ///
    /// 파일을 쓰지 못하면 그 문장. 그래도 이번에는 바뀐 폴더를 쓴다.
    pub fn set_data_root(&mut self, root: &Path) -> Result<(), String> {
        self.change(|file| file.data_root = Some(root.to_path_buf()))
    }

    /// 패치를 견줄 이전 버전의 데이터 폴더.
    pub fn old_root(&self) -> Option<PathBuf> {
        self.file.old_root.clone()
    }

    /// 이전 버전의 데이터 폴더를 바꾸고 저장한다.
    ///
    /// # Errors
    ///
    /// 파일을 쓰지 못하면 그 문장. 그래도 이번에는 바뀐 폴더를 쓴다.
    pub fn set_old_root(&mut self, root: &Path) -> Result<(), String> {
        self.change(|file| file.old_root = Some(root.to_path_buf()))
    }

    fn save(&self) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Err("설정을 둘 폴더를 찾지 못했어요. 다음에 켜면 처음 값으로 돌아가요.".into());
        };
        if self.unreadable {
            return Err(format!(
                "읽지 못한 설정 파일이라 덮어쓰지 않았어요: {}",
                path.display()
            ));
        }
        write(path, &self.file)
            .map_err(|err| format!("화면 설정을 저장하지 못했어요 ({}): {err}", path.display()))
    }
}

/// 설정 파일을 읽는다. 없으면 `None`.
fn read(path: &Path) -> Result<Option<PrefsFile>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|err| err.to_string()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

/// 옆에 다 쓴 뒤 이름을 바꿔, 쓰다 멈춰도 파일이 반쯤 남지 않게 한다.
fn write(path: &Path, file: &PrefsFile) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let bytes = serde_json::to_vec_pretty(file)?;
    let part = path.with_extension(format!("json.{}", std::process::id()));
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

/// 설정 파일 위치. 홈을 모르면 `None`.
pub fn default_path() -> Option<PathBuf> {
    let env = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = env(CONFIG_ENV) {
        return Some(path);
    }
    let dir = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|home| home.join("Library").join("Application Support"))
    } else {
        env("XDG_CONFIG_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| env("HOME").map(|home| home.join(".config")))
    }?;
    Some(dir.join("wzcr").join("gui.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_arrangement_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wzcr").join("gui.json");
        let (mut prefs, error) = Prefs::load(Some(path.clone()));
        assert_eq!(error, None);
        assert_eq!(prefs.arrangement(), Arrangement::Classic);
        prefs.set_arrangement(Arrangement::Beside).unwrap();

        let (again, error) = Prefs::load(Some(path.clone()));
        assert_eq!(error, None);
        assert_eq!(again.arrangement(), Arrangement::Beside);
        // 옆에 쓰던 파일이 남지 않는다.
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }

    /// 새 버전이 쓴 파일: 모르는 방식은 처음 값으로 열고, 모르는 값은 지우지 않는다.
    #[test]
    fn values_from_a_newer_version_survive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui.json");
        std::fs::write(&path, r#"{"arrangement":"cube","later":{"a":1}}"#).unwrap();
        let (mut prefs, error) = Prefs::load(Some(path.clone()));
        assert_eq!(error, None);
        assert_eq!(prefs.arrangement(), Arrangement::Classic);
        prefs.set_arrangement(Arrangement::Beside).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({ "arrangement": "beside", "later": { "a": 1 } })
        );
    }

    #[test]
    fn a_broken_file_is_reported_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui.json");
        std::fs::write(&path, "{ 손으로 고치던 중").unwrap();
        let (mut prefs, error) = Prefs::load(Some(path.clone()));
        assert!(error.unwrap().contains("gui.json"));
        assert!(prefs.set_arrangement(Arrangement::Beside).is_err());
        // 이번 실행에는 고른 방식을 쓴다.
        assert_eq!(prefs.arrangement(), Arrangement::Beside);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            "{ 손으로 고치던 중".as_bytes()
        );
    }

    /// 창 두 개가 저마다 바꿔도 서로의 값을 지우지 않는다.
    #[test]
    fn two_windows_keep_each_others_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui.json");
        let (mut first, _) = Prefs::load(Some(path.clone()));
        std::fs::write(&path, r#"{"later":1}"#).unwrap();
        first.set_arrangement(Arrangement::Beside).unwrap();
        let (again, _) = Prefs::load(Some(path));
        assert_eq!(again.arrangement(), Arrangement::Beside);
        assert_eq!(again.file.other["later"], 1);
    }

    /// 켜 둔 동안 읽지 못하게 된 파일을 덮어쓰지 않고, 고쳐지면 다시 저장한다.
    #[test]
    fn a_file_broken_while_running_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui.json");
        let (mut prefs, _) = Prefs::load(Some(path.clone()));
        std::fs::write(&path, "{ 고치는 중").unwrap();
        assert!(prefs.set_arrangement(Arrangement::Beside).is_err());
        assert_eq!(prefs.arrangement(), Arrangement::Beside);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ 고치는 중");

        std::fs::write(&path, r#"{"later":1}"#).unwrap();
        prefs.set_arrangement(Arrangement::Beside).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("later"));
    }
}
