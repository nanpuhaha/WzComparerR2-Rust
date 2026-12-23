//! `wz gui`: 같은 폴더의 `wz-gui` 실행 파일을 띄운다 (#62, ADR-0007).
//!
//! GUI 는 `eframe`·`wgpu` 같은 무거운 의존성을 가진 별도 바이너리다. `wz` 는 그것들을 링크하지
//! 않고 실행 파일만 찾아 띄운다. GUI 는 데몬에 붙거나 띄우고(#183), 띄울 때 쓸 `wz` 로 이 실행
//! 파일의 경로를 `WZ_CLI_PATH` 로 받는다(#192).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// 실행 파일 경로를 직접 줄 때 쓰는 환경 변수.
pub const GUI_ENV: &str = "WZ_GUI";

/// 실행 파일 이름(`wz-gui`, Windows 는 `wz-gui.exe`).
fn gui_file_name() -> String {
    format!("wz-gui{}", std::env::consts::EXE_SUFFIX)
}

/// `WZ_GUI` 가 있으면 그 경로, 없으면 `wz` 와 같은 폴더의 `wz-gui`. 돌려주는 경로는 절대 경로다:
/// `local-gui` 같은 상대 이름을 그대로 실행하면 `PATH` 에서 다른 프로그램을 찾기 때문이다.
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
        return std::fs::canonicalize(&candidate)
            .or_else(|_| std::path::absolute(&candidate))
            .map_err(|err| format!("{}: {err}", candidate.display()));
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
pub fn cmd_gui(
    args: Vec<OsString>,
    wait: bool,
    daemon_off: bool,
) -> Result<i32, Box<dyn std::error::Error>> {
    let wz_exe = std::env::current_exe()?;
    let wz_exe = std::fs::canonicalize(&wz_exe).unwrap_or(wz_exe);
    let exe = locate(std::env::var_os(GUI_ENV), &wz_exe)?;
    let mut command = std::process::Command::new(&exe);
    command.args(&args);
    command.envs(child_env(&wz_exe, daemon_off));
    if wait {
        let status = command
            .status()
            .map_err(|err| format!("{} 실행 실패: {err}", exe.display()))?;
        return Ok(status.code().unwrap_or(1));
    }
    // 표준 입출력을 모두 끊는다. 하나라도 물려주면 `wz gui` 의 출력을 받는 쪽(스크립트·에이전트)이
    // GUI 가 닫힐 때까지 끝을 기다린다. Windows 는 stdio 와 별개로 상속 가능한 핸들이 모두 넘어가므로
    // 우리 표준 핸들의 상속도 끈다(#89).
    super::detach::keep_std_handles_from_children();
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let child = command
        .spawn()
        .map_err(|err| format!("{} 실행 실패: {err}", exe.display()))?;
    eprintln!("wz: GUI 를 띄웠다 (pid {}, {})", child.id(), exe.display());
    Ok(0)
}

/// GUI 자식에게만 주는 환경(#192). 이 `wz` 의 절대 경로(GUI 가 데몬을 띄울 때 쓴다)와, 명령줄에서
/// 데몬을 끈 경우(`wz --daemon off gui`)에만 `WZ_DAEMON=off`. 옵션을 생략하면 GUI 는 지금처럼
/// 환경 변수를 따른다.
#[must_use]
pub fn child_env(wz_exe: &Path, daemon_off: bool) -> Vec<(OsString, OsString)> {
    let mut env = vec![(
        OsString::from(wz_client::CLI_PATH_ENV),
        wz_exe.as_os_str().to_owned(),
    )];
    if daemon_off {
        env.push((OsString::from("WZ_DAEMON"), OsString::from("off")));
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_env_carries_the_cli_path_and_only_an_explicit_off() {
        let wz = Path::new("/opt/wz/bin/wz");
        let on = child_env(wz, false);
        assert_eq!(
            on,
            vec![(
                OsString::from("WZ_CLI_PATH"),
                OsString::from("/opt/wz/bin/wz")
            )]
        );
        let off = child_env(wz, true);
        assert!(off.contains(&(OsString::from("WZ_DAEMON"), OsString::from("off"))));
    }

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
        let gui = std::fs::canonicalize(&gui).unwrap();
        assert_eq!(locate(None, &wz).unwrap(), gui);
        // 빈 값은 없는 것과 같다.
        assert_eq!(locate(Some(OsString::new()), &wz).unwrap(), gui);

        let other = dir.path().join("elsewhere-gui");
        let err = locate(Some(other.clone().into_os_string()), &wz).unwrap_err();
        assert!(err.contains(GUI_ENV), "{err}");
        std::fs::write(&other, b"").unwrap();
        assert_eq!(
            locate(Some(other.clone().into_os_string()), &wz).unwrap(),
            std::fs::canonicalize(&other).unwrap()
        );
    }

    /// 상대 경로 `WZ_GUI` 는 절대 경로로 바꿔 실행한다(`PATH` 검색을 타지 않는다).
    #[test]
    fn relative_override_becomes_absolute() {
        let cwd = std::env::current_dir().unwrap();
        let dir = tempfile::tempdir_in(&cwd).unwrap();
        let name = "wz-gui-relative-test-file";
        std::fs::write(dir.path().join(name), b"").unwrap();
        let relative = dir.path().strip_prefix(&cwd).unwrap().join(name);
        assert!(relative.is_relative());
        let found = locate(Some(relative.into_os_string()), Path::new("wz")).unwrap();
        assert!(found.is_absolute(), "{}", found.display());
        assert_eq!(found, std::fs::canonicalize(dir.path().join(name)).unwrap());
    }
}
