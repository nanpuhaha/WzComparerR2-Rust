//! 데몬 소켓 위치.
//!
//! | OS | 위치 |
//! | --- | --- |
//! | Linux | `$XDG_RUNTIME_DIR/wzcr/wzd.sock`, 없으면 `/tmp/wzcr-<uid>/wzd.sock` |
//! | macOS | `$TMPDIR/wzcr/wzd.sock`(사용자별 임시 폴더), 없으면 `/tmp/wzcr-<uid>/wzd.sock` |
//! | Windows | `\\.\pipe\wzcr-<도메인>-<사용자 이름>` |
//!
//! Unix 에서는 소켓이 든 폴더가 현재 사용자 소유이고 다른 사용자가 들어올 수 없어야(0700) 한다.
//! 데몬은 폴더를 만들고, 클라이언트는 연결 전에 같은 조건을 확인한다. 그래서 다른 사용자가 미리 만든
//! 폴더에 가짜 데몬을 두더라도 붙지 않는다.
//!
//! 환경 변수 `WZ_DAEMON_SOCKET` 이 있으면 그 위치를 쓴다(테스트·여러 데몬을 따로 띄울 때).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use interprocess::local_socket::{GenericFilePath, Name, ToFsName};

/// 위치를 바꾸는 환경 변수.
pub const SOCKET_ENV: &str = "WZ_DAEMON_SOCKET";

/// 데몬 소켓 위치.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    path: PathBuf,
}

impl Endpoint {
    /// 현재 사용자의 기본 위치(`WZ_DAEMON_SOCKET` 이 있으면 그 값).
    ///
    /// # Errors
    /// 사용자를 알아내지 못하면 오류다.
    pub fn for_current_user() -> io::Result<Self> {
        if let Some(custom) = std::env::var_os(SOCKET_ENV).filter(|v| !v.is_empty()) {
            return Ok(Self::at(custom));
        }
        default_path().map(|path| Self { path })
    }

    /// 주어진 위치. Unix 는 소켓 파일 경로, Windows 는 파이프 이름이나 `\\.\pipe\` 경로다.
    #[must_use]
    pub fn at(location: impl Into<OsString>) -> Self {
        Self {
            path: normalize(location.into()),
        }
    }

    /// 소켓 파일 경로(Windows 는 파이프 경로).
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 데몬이 수신하기 전에 부른다. Unix 에서는 소켓 폴더를 0700 으로 만들고 확인한다.
    ///
    /// # Errors
    /// 폴더를 만들 수 없거나 다른 사용자가 접근할 수 있으면 오류다.
    pub fn prepare_for_listen(&self) -> io::Result<()> {
        #[cfg(unix)]
        if let Some(dir) = self.path.parent() {
            use std::os::unix::fs::DirBuilderExt;
            match std::fs::DirBuilder::new().mode(0o700).create(dir) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
        }
        self.check_private()
    }

    /// 클라이언트가 연결 전에 부른다. Unix 에서 소켓 폴더가 현재 사용자 전용인지 본다.
    ///
    /// # Errors
    /// 폴더가 없거나, 심볼릭 링크이거나, 다른 사용자 소유이거나, 그룹·기타에 권한이 있으면 오류다.
    pub fn check_private(&self) -> io::Result<()> {
        #[cfg(unix)]
        if let Some(dir) = self.path.parent() {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let meta = std::fs::symlink_metadata(dir)?;
            if !meta.is_dir() {
                return Err(not_private(dir, "폴더가 아니다"));
            }
            if meta.uid() != rustix::process::getuid().as_raw() {
                return Err(not_private(dir, "다른 사용자 소유다"));
            }
            if meta.permissions().mode() & 0o077 != 0 {
                return Err(not_private(
                    dir,
                    "다른 사용자가 접근할 수 있다(0700 이어야 한다)",
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn name(&self) -> io::Result<Name<'_>> {
        self.path.as_os_str().to_fs_name::<GenericFilePath>()
    }
}

impl std::fmt::Display for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.path.display())
    }
}

#[cfg(unix)]
fn not_private(dir: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("데몬 소켓 폴더 {}: {why}", dir.display()),
    )
}

#[cfg(windows)]
fn normalize(location: OsString) -> PathBuf {
    let text = location.to_string_lossy();
    if text.starts_with(r"\\") {
        PathBuf::from(location)
    } else {
        PathBuf::from(format!(r"\\.\pipe\{}", sanitize(&text)))
    }
}

#[cfg(not(windows))]
fn normalize(location: OsString) -> PathBuf {
    PathBuf::from(location)
}

/// 파이프 이름은 기계 전체에서 하나다. 로컬 계정과 도메인 계정이 같은 사용자 이름을 쓸 수 있으므로
/// 도메인(로컬 계정은 컴퓨터 이름)까지 넣어 계정마다 다른 이름을 만든다.
#[cfg(windows)]
fn default_path() -> io::Result<PathBuf> {
    let user = std::env::var("USERNAME")
        .ok()
        .filter(|u| !u.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "USERNAME 이 없다"))?;
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    Ok(PathBuf::from(pipe_name(&domain, &user)))
}

#[cfg(any(windows, test))]
fn pipe_name(domain: &str, user: &str) -> String {
    if domain.is_empty() {
        format!(r"\\.\pipe\wzcr-{}", sanitize(user))
    } else {
        format!(r"\\.\pipe\wzcr-{}-{}", sanitize(domain), sanitize(user))
    }
}

/// 파이프 이름에 못 쓰는 문자를 `_` 로 바꾼다.
#[cfg(any(windows, test))]
fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(unix)]
fn default_path() -> io::Result<PathBuf> {
    let uid = rustix::process::getuid().as_raw();
    let base_var = if cfg!(target_os = "macos") {
        "TMPDIR"
    } else {
        "XDG_RUNTIME_DIR"
    };
    let dir = std::env::var_os(base_var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map_or_else(
            || PathBuf::from(format!("/tmp/wzcr-{uid}")),
            |p| p.join("wzcr"),
        );
    Ok(dir.join("wzd.sock"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_names_differ_by_domain() {
        assert_eq!(pipe_name("PC1", "kim"), r"\\.\pipe\wzcr-PC1-kim");
        assert_eq!(pipe_name("CORP", "kim"), r"\\.\pipe\wzcr-CORP-kim");
        assert_eq!(pipe_name("", "kim"), r"\\.\pipe\wzcr-kim");
    }

    #[test]
    fn sanitizes_pipe_names() {
        assert_eq!(sanitize(r"DOMAIN\홍 길동"), "DOMAIN_홍_길동");
        assert_eq!(sanitize("a.b-c_d"), "a.b-c_d");
    }

    #[cfg(unix)]
    #[test]
    fn listen_creates_a_private_dir_and_clients_reject_open_dirs() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("wz-ipc-endpoint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).ok();
        let ep = Endpoint::at(base.join("sock").join("wzd.sock"));
        assert!(ep.prepare_for_listen().is_ok());
        let mode = std::fs::metadata(base.join("sock")).map(|m| m.permissions().mode() & 0o777);
        assert_eq!(mode.ok(), Some(0o700));
        assert!(ep.check_private().is_ok());

        std::fs::set_permissions(base.join("sock"), std::fs::Permissions::from_mode(0o755)).ok();
        let err = ep.check_private().err().map(|e| e.kind());
        assert_eq!(err, Some(io::ErrorKind::PermissionDenied));
        // 데몬도 열린 폴더에서는 수신하지 않는다.
        assert!(ep.prepare_for_listen().is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
