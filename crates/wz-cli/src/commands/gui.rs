//! `wz gui`: 같은 폴더의 `wz-gui` 실행 파일을 띄운다 (#62, ADR-0007).
//!
//! GUI 는 `eframe`·`wgpu` 같은 무거운 의존성을 가진 별도 바이너리다. `wz` 는 그것들을 링크하지
//! 않고 실행 파일만 찾아 띄운다. GUI 는 데몬 없이 `wz-app` 연산을 프로세스 안에서 쓴다.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// 실행 파일 경로를 직접 줄 때 쓰는 환경 변수.
pub const GUI_ENV: &str = "WZ_GUI";

/// 실행 파일 이름(`wz-gui`, Windows 는 `wz-gui.exe`).
fn gui_file_name() -> String {
    format!("wz-gui{}", std::env::consts::EXE_SUFFIX)
}

/// `WZ_GUI` 가 있으면 그 경로, 없으면 `wz` 와 같은 폴더의 `wz-gui`.
///
/// # Errors
///
/// 찾은 경로에 파일이 없으면 무엇을 찾았는지와 만드는 방법을 담은 오류.
pub fn locate(env: Option<OsString>, wz_exe: &Path) -> Result<PathBuf, String> {
    let (candidate, from_env) = match env.filter(|v| !v.is_empty()) {
        Some(path) => (PathBuf::from(path), true),
        None => {
            let dir = wz_exe.parent().unwrap_or_else(|| Path::new("."));
            (dir.join(gui_file_name()), false)
        }
    };
    if candidate.is_file() {
        return Ok(candidate);
    }
    Err(if from_env {
        format!(
            "{GUI_ENV} 가 가리키는 GUI 실행 파일이 없다: {}",
            candidate.display()
        )
    } else {
        format!(
            "GUI 실행 파일이 없다: {}. `wz` 와 같은 폴더에 `{}` 를 두거나 {GUI_ENV} 로 경로를 준다 \
             (소스에서는 `cargo build --release --manifest-path crates/wz-gui/Cargo.toml`)",
            candidate.display(),
            gui_file_name()
        )
    })
}

/// `wz gui [--wait] [-- <GUI 인자>…]`. `--wait` 이 없으면 띄우고 바로 끝난다.
///
/// # Errors
///
/// 실행 파일을 찾지 못하거나 띄우지 못하면 오류.
pub fn cmd_gui(args: Vec<OsString>, wait: bool) -> Result<i32, Box<dyn std::error::Error>> {
    let wz_exe = std::env::current_exe()?;
    let wz_exe = std::fs::canonicalize(&wz_exe).unwrap_or(wz_exe);
    let exe = locate(std::env::var_os(GUI_ENV), &wz_exe)?;
    let mut command = std::process::Command::new(&exe);
    command.args(&args);
    if wait {
        let status = command
            .status()
            .map_err(|err| format!("{} 실행 실패: {err}", exe.display()))?;
        return Ok(status.code().unwrap_or(1));
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null());
    let child = command
        .spawn()
        .map_err(|err| format!("{} 실행 실패: {err}", exe.display()))?;
    eprintln!("wz: GUI 를 띄웠다 (pid {}, {})", child.id(), exe.display());
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_gui_next_to_wz_or_from_the_env() {
        let dir = tempfile::tempdir().unwrap();
        let wz = dir
            .path()
            .join(format!("wz{}", std::env::consts::EXE_SUFFIX));
        let err = locate(None, &wz).unwrap_err();
        assert!(
            err.contains(&gui_file_name()) && err.contains(GUI_ENV),
            "{err}"
        );

        let gui = dir.path().join(gui_file_name());
        std::fs::write(&gui, b"").unwrap();
        assert_eq!(locate(None, &wz).unwrap(), gui);
        // 빈 값은 없는 것과 같다.
        assert_eq!(locate(Some(OsString::new()), &wz).unwrap(), gui);

        let other = dir.path().join("elsewhere-gui");
        let err = locate(Some(other.clone().into_os_string()), &wz).unwrap_err();
        assert!(err.contains(GUI_ENV), "{err}");
        std::fs::write(&other, b"").unwrap();
        assert_eq!(
            locate(Some(other.clone().into_os_string()), &wz).unwrap(),
            other
        );
    }
}
