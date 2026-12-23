//! `daemon.toml` — 데몬 설정 파일(#60).
//!
//! 위치는 `WZ_DAEMON_CONFIG` 가 있으면 그 경로(없으면 오류), 아니면 사용자 설정 디렉터리:
//!
//! | OS | 경로 |
//! | --- | --- |
//! | Linux | `$XDG_CONFIG_HOME/wzcr/daemon.toml` (없으면 `~/.config/wzcr/daemon.toml`) |
//! | macOS | `~/Library/Application Support/wzcr/daemon.toml` |
//! | Windows | `%APPDATA%\wzcr\daemon.toml` |
//!
//! 키: `artifact_dir`, `idle_exit_secs`, `idle_release_secs`, `max_open_archives`, `log_file`,
//! `log_level`(로그는 [`super::daemon_log`]), `[mcp_http]`(데몬 안의 MCP Streamable HTTP, #185).
//!
//! ```toml
//! [mcp_http]
//! enabled = true
//! listen = "127.0.0.1:52187"              # 루프백만. 기본값
//! data_roots = ["C:/Nexon/Maple/Data"]    # 이 밖의 경로는 도구가 거부한다. 꼭 준다
//! data_root = "C:/Nexon/Maple/Data"       # `root` 를 생략한 도구의 기본값(없으면 data_roots 첫째)
//! allowed_hosts = ["my-pc.tailnet.ts.net"] # tailscale serve 가 넘기는 Host
//! token_file = "..."                      # 없으면 읽은 daemon.toml 옆의 mcp-token, 없으면 새로 만든다
//! ```
//!
//! 기본 위치에 파일이 없으면 기본값을 쓴다. 명령줄 인자가 파일보다 앞선다. 모르는 키는 오류다
//! (오타가 조용히 무시되지 않게).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tracing_subscriber::filter::LevelFilter;

/// 설정 파일 위치를 바꾸는 환경 변수.
pub const CONFIG_ENV: &str = "WZ_DAEMON_CONFIG";

/// `daemon.toml` 의 키.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DaemonFile {
    /// 호출이 산출물 위치를 주지 않을 때 쓸 디렉터리.
    pub artifact_dir: Option<PathBuf>,
    /// 이 초 동안 연결·호출이 없으면 끝낸다. 0 이면 끝내지 않는다.
    pub idle_exit_secs: Option<u64>,
    /// 이 초 동안 연결·호출이 없으면 열린 WZ 파일을 닫는다. 0 이면 닫지 않는다.
    pub idle_release_secs: Option<u64>,
    /// 열어 둘 아카이브 수 상한.
    pub max_open_archives: Option<usize>,
    /// 로그 파일. 없으면 stderr.
    pub log_file: Option<PathBuf>,
    /// 로그 수준.
    pub log_level: Option<LogLevel>,
    /// MCP Streamable HTTP(#185). 없거나 `enabled = false` 면 열지 않는다.
    pub mcp_http: Option<McpHttpFile>,
}

/// `daemon.toml` 의 `[mcp_http]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct McpHttpFile {
    /// 켜기(기본 꺼짐).
    pub enabled: Option<bool>,
    /// 묶을 주소. 루프백만 받는다.
    pub listen: Option<String>,
    /// 도구가 읽을 수 있는 폴더들.
    #[serde(default)]
    pub data_roots: Vec<PathBuf>,
    /// `root` 를 생략한 도구의 기본 데이터 루트.
    pub data_root: Option<PathBuf>,
    /// 루프백 밖에서 받을 `Host` 이름.
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
    /// 토큰 파일.
    pub token_file: Option<PathBuf>,
}

/// MCP HTTP 기본 주소.
pub const DEFAULT_MCP_LISTEN: &str = "127.0.0.1:52187";

/// 검사를 마친 MCP HTTP 설정.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct McpHttp {
    /// 묶을 주소(루프백).
    pub listen: std::net::SocketAddr,
    /// 도구가 읽을 수 있는 폴더들.
    pub data_roots: Vec<PathBuf>,
    /// 기본 데이터 루트.
    pub data_root: PathBuf,
    /// 루프백 밖에서 받을 `Host` 이름.
    pub allowed_hosts: Vec<String>,
    /// 토큰 파일.
    pub token_file: PathBuf,
}

impl McpHttpFile {
    /// 켜져 있으면 값을 검사해 돌려준다.
    ///
    /// # Errors
    ///
    /// 주소가 루프백이 아니거나 틀렸을 때, `data_roots` 가 비었거나 없는 폴더일 때, 기본
    /// 데이터 루트가 그 밖일 때, 토큰 파일 위치를 정할 수 없을 때.
    pub fn resolve(&self, config_file: Option<&Path>) -> Result<Option<McpHttp>, String> {
        if self.enabled != Some(true) {
            return Ok(None);
        }
        let listen_text = self.listen.as_deref().unwrap_or(DEFAULT_MCP_LISTEN);
        let listen: std::net::SocketAddr = listen_text
            .parse()
            .map_err(|err| format!("[mcp_http] listen `{listen_text}`: {err}"))?;
        if !listen.ip().is_loopback() {
            return Err(format!(
                "[mcp_http] listen 은 루프백(127.0.0.1, ::1)만 쓴다: {listen}. 밖에서 쓰려면 tailscale serve 로 넘긴다"
            ));
        }
        if self.data_roots.is_empty() {
            return Err("[mcp_http] data_roots 에 도구가 읽을 폴더를 하나 이상 적는다".into());
        }
        for root in &self.data_roots {
            if !root.is_dir() {
                return Err(format!(
                    "[mcp_http] data_roots 의 {} 가 폴더가 아니다",
                    root.display()
                ));
            }
        }
        let data_root = self
            .data_root
            .clone()
            .unwrap_or_else(|| self.data_roots[0].clone());
        let inside = std::fs::canonicalize(&data_root).is_ok_and(|root| {
            self.data_roots.iter().any(|allowed| {
                std::fs::canonicalize(allowed).is_ok_and(|allowed| root.starts_with(allowed))
            })
        });
        if !inside {
            return Err(format!(
                "[mcp_http] data_root {} 가 data_roots 밖이다",
                data_root.display()
            ));
        }
        // 기본 위치는 실제로 읽은 설정 파일 옆(WZ_DAEMON_CONFIG 로 고른 파일 포함).
        let token_file = match &self.token_file {
            Some(path) => path.clone(),
            None => config_file
                .map(Path::to_path_buf)
                .or_else(default_path)
                .and_then(|p| p.parent().map(|d| d.join("mcp-token")))
                .ok_or("[mcp_http] 설정 폴더를 몰라 token_file 을 적어야 한다")?,
        };
        Ok(Some(McpHttp {
            listen,
            data_roots: self.data_roots.clone(),
            data_root,
            allowed_hosts: self.allowed_hosts.clone(),
            token_file,
        }))
    }
}

/// 토큰 파일을 읽는다. 없으면 `make` 로 만든 토큰을 사용자만 읽을 수 있게 새로 쓴다.
///
/// # Errors
///
/// 읽거나 쓰지 못하면, 또는 파일이 비었으면.
pub fn load_or_create_token(path: &Path, make: impl FnOnce() -> String) -> Result<String, String> {
    use std::io::Write as _;
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let token = text.trim().to_owned();
            if token.is_empty() {
                return Err(format!("토큰 파일 {} 이 비었다", path.display()));
            }
            return Ok(token);
        }
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("토큰 파일 {}: {err}", path.display()));
        }
        Err(_) => {}
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    }
    let token = make();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|err| format!("토큰 파일 {}: {err}", path.display()))?;
    writeln!(file, "{token}").map_err(|err| format!("토큰 파일 {}: {err}", path.display()))?;
    Ok(token)
}

/// 로그 수준. `info` 는 시작·종료·호출마다 한 줄, `debug` 는 그보다 자세히.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// 로그를 쓰지 않는다.
    Off,
    /// 오류만.
    Error,
    /// 경고 이상.
    Warn,
    /// 시작·종료·호출 (기본).
    #[default]
    Info,
    /// 자세히.
    Debug,
    /// 가장 자세히.
    Trace,
}

impl LogLevel {
    /// `tracing` 필터로.
    #[must_use]
    pub fn filter(self) -> LevelFilter {
        match self {
            Self::Off => LevelFilter::OFF,
            Self::Error => LevelFilter::ERROR,
            Self::Warn => LevelFilter::WARN,
            Self::Info => LevelFilter::INFO,
            Self::Debug => LevelFilter::DEBUG,
            Self::Trace => LevelFilter::TRACE,
        }
    }
}

/// 명령줄 인자와 파일을 합친 실제 설정.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Effective {
    /// 읽은 설정 파일(없으면 `None`).
    pub file: Option<PathBuf>,
    /// 산출물 디렉터리.
    pub artifact_dir: PathBuf,
    /// 유휴 종료(초). `None` 은 끝내지 않음.
    pub idle_exit_secs: Option<u64>,
    /// 유휴 해제(초). `None` 은 닫지 않음.
    pub idle_release_secs: Option<u64>,
    /// 열어 둘 아카이브 수 상한.
    pub max_open_archives: usize,
    /// 로그 파일. `None` 은 stderr.
    pub log_file: Option<PathBuf>,
    /// 로그 수준.
    pub log_level: LogLevel,
    /// MCP HTTP(켜져 있을 때만).
    pub mcp_http: Option<McpHttp>,
}

/// 명령줄에서 받은 값(주지 않은 것은 `None`).
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    /// `--artifact-dir`.
    pub artifact_dir: Option<PathBuf>,
    /// `--idle-exit`.
    pub idle_exit: Option<u64>,
    /// `--idle-release`.
    pub idle_release: Option<u64>,
    /// `--log-file`.
    pub log_file: Option<PathBuf>,
    /// `--log-level`.
    pub log_level: Option<LogLevel>,
}

/// 기본 설정 파일 위치. 홈을 모르면 `None`.
#[must_use]
pub fn default_path() -> Option<PathBuf> {
    let env = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let dir = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|home| home.join("Library").join("Application Support"))
    } else {
        env("XDG_CONFIG_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| env("HOME").map(|home| home.join(".config")))
    }?;
    Some(dir.join("wzcr").join("daemon.toml"))
}

/// 설정 파일을 찾아 읽는다. 돌려주는 경로는 실제로 읽은 파일이다.
///
/// # Errors
///
/// `WZ_DAEMON_CONFIG` 가 가리키는 파일이 없거나, 파일을 읽지 못하거나, TOML·키가 틀리면 오류.
pub fn load() -> Result<(Option<PathBuf>, DaemonFile), String> {
    if let Some(path) = std::env::var_os(CONFIG_ENV).filter(|v| !v.is_empty()) {
        let path = PathBuf::from(path);
        return read(&path).map(|file| (Some(path), file));
    }
    match default_path() {
        Some(path) if path.is_file() => read(&path).map(|file| (Some(path), file)),
        _ => Ok((None, DaemonFile::default())),
    }
}

fn read(path: &Path) -> Result<DaemonFile, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("데몬 설정 {}: {err}", path.display()))?;
    parse(&text).map_err(|err| format!("데몬 설정 {}: {err}", path.display()))
}

/// TOML 문자열을 읽는다.
///
/// # Errors
///
/// TOML 이 틀리거나 모르는 키가 있으면 오류 메시지.
pub fn parse(text: &str) -> Result<DaemonFile, String> {
    toml::from_str(text).map_err(|err| err.to_string())
}

/// 파일 값과 명령줄 값을 합친다. 0 초는 "하지 않음"이다.
///
/// # Errors
///
/// `[mcp_http]` 를 켰는데 값이 틀리면([`McpHttpFile::resolve`]).
pub fn merge(
    file_path: Option<PathBuf>,
    file: &DaemonFile,
    flags: &Overrides,
) -> Result<Effective, String> {
    let nonzero = |secs: Option<u64>| secs.filter(|s| *s > 0);
    let mcp_http = match &file.mcp_http {
        Some(http) => http.resolve(file_path.as_deref())?,
        None => None,
    };
    Ok(Effective {
        file: file_path,
        artifact_dir: flags
            .artifact_dir
            .clone()
            .or_else(|| file.artifact_dir.clone())
            .unwrap_or_else(|| std::env::temp_dir().join("wzcr-artifacts")),
        idle_exit_secs: nonzero(flags.idle_exit.or(file.idle_exit_secs)),
        idle_release_secs: match flags.idle_release.or(file.idle_release_secs) {
            Some(secs) => nonzero(Some(secs)),
            None => Some(wz_daemon::DEFAULT_IDLE_RELEASE.as_secs()),
        },
        max_open_archives: file
            .max_open_archives
            .filter(|n| *n > 0)
            .unwrap_or_else(|| wz_app::EngineConfig::default().max_open_archives),
        log_file: flags.log_file.clone().or_else(|| file.log_file.clone()),
        log_level: flags.log_level.or(file.log_level).unwrap_or_default(),
        mcp_http,
    })
}

impl Effective {
    /// 데몬 설정으로.
    pub fn apply(&self, config: &mut wz_daemon::DaemonConfig) {
        config.artifact_dir.clone_from(&self.artifact_dir);
        config.idle_exit = self.idle_exit_secs.map(Duration::from_secs);
        config.idle_release = self.idle_release_secs.map(Duration::from_secs);
        config.engine.max_open_archives = self.max_open_archives;
    }
}

/// `wz daemon config [--json]`.
///
/// # Errors
///
/// 설정 파일을 읽지 못하거나 틀리면 오류.
pub fn cmd_daemon_config(json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (path, file) = load()?;
    let effective = merge(path, &file, &Overrides::default())?;
    if json {
        let report = serde_json::json!({
            "default_path": default_path(),
            "effective": effective,
        });
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    match (&effective.file, default_path()) {
        (Some(path), _) => println!("설정 파일: {}", path.display()),
        (None, Some(path)) => println!("설정 파일: 없음 (만들면 읽는다: {})", path.display()),
        (None, None) => println!("설정 파일: 없음"),
    }
    let secs = |v: Option<u64>| v.map_or_else(|| "끔".to_owned(), |s| format!("{s}초"));
    println!("  artifact_dir      = {}", effective.artifact_dir.display());
    println!("  idle_exit_secs    = {}", secs(effective.idle_exit_secs));
    println!(
        "  idle_release_secs = {}",
        secs(effective.idle_release_secs)
    );
    println!("  max_open_archives = {}", effective.max_open_archives);
    println!(
        "  log_file          = {}",
        effective.log_file.as_ref().map_or_else(
            || "stderr (wz daemon start 는 사용자 전용 폴더의 wzd.log)".to_owned(),
            |p| p.display().to_string()
        )
    );
    println!(
        "  log_level         = {}",
        serde_json::to_value(effective.log_level)?
            .as_str()
            .unwrap_or("info")
    );
    match &effective.mcp_http {
        None => println!("  mcp_http          = 꺼짐"),
        Some(http) => {
            println!("  mcp_http          = http://{}/mcp", http.listen);
            println!("    data_roots      = {}", join_paths(&http.data_roots));
            println!("    data_root       = {}", http.data_root.display());
            println!("    allowed_hosts   = {}", http.allowed_hosts.join(", "));
            println!("    token_file      = {}", http.token_file.display());
        }
    }
    Ok(())
}

fn join_paths(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_keys_and_rejects_typos() {
        let file = parse(
            "artifact_dir = \"/tmp/a\"\nidle_exit_secs = 600\nidle_release_secs = 0\nmax_open_archives = 8\nlog_file = \"/tmp/wzd.log\"\nlog_level = \"debug\"\n",
        )
        .unwrap();
        assert_eq!(
            file,
            DaemonFile {
                artifact_dir: Some(PathBuf::from("/tmp/a")),
                idle_exit_secs: Some(600),
                idle_release_secs: Some(0),
                max_open_archives: Some(8),
                log_file: Some(PathBuf::from("/tmp/wzd.log")),
                log_level: Some(LogLevel::Debug),
                mcp_http: None,
            }
        );
        let err = parse("log_level = \"loud\"\n").unwrap_err();
        assert!(err.contains("loud") && err.contains("debug"), "{err}");
        let err = parse("idle_exit = 5\n").unwrap_err();
        assert!(err.contains("idle_exit"), "{err}");
        assert!(parse("idle_exit_secs = \"x\"\n").is_err());
        assert_eq!(parse("").unwrap(), DaemonFile::default());
    }

    #[test]
    fn flags_win_and_zero_means_off() {
        let file = DaemonFile {
            artifact_dir: Some(PathBuf::from("/from/file")),
            idle_exit_secs: Some(600),
            idle_release_secs: Some(0),
            max_open_archives: Some(8),
            log_file: Some(PathBuf::from("/from/file.log")),
            log_level: Some(LogLevel::Warn),
            mcp_http: None,
        };
        let merged = merge(None, &file, &Overrides::default()).unwrap();
        assert_eq!(merged.log_file, Some(PathBuf::from("/from/file.log")));
        assert_eq!(merged.log_level, LogLevel::Warn);
        assert_eq!(merged.artifact_dir, PathBuf::from("/from/file"));
        assert_eq!(merged.idle_exit_secs, Some(600));
        assert_eq!(merged.idle_release_secs, None);
        assert_eq!(merged.max_open_archives, 8);

        let flags = Overrides {
            artifact_dir: Some(PathBuf::from("/from/flag")),
            idle_exit: Some(0),
            idle_release: Some(30),
            log_file: Some(PathBuf::from("/from/flag.log")),
            log_level: Some(LogLevel::Debug),
        };
        let merged = merge(None, &file, &flags).unwrap();
        assert_eq!(merged.log_file, Some(PathBuf::from("/from/flag.log")));
        assert_eq!(merged.log_level, LogLevel::Debug);
        assert_eq!(merged.artifact_dir, PathBuf::from("/from/flag"));
        assert_eq!(merged.idle_exit_secs, None);
        assert_eq!(merged.idle_release_secs, Some(30));

        // 아무것도 없으면 기본값: 유휴 해제 300초, 종료 없음.
        let merged = merge(None, &DaemonFile::default(), &Overrides::default()).unwrap();
        assert_eq!(merged.idle_release_secs, Some(300));
        assert_eq!(merged.idle_exit_secs, None);
        assert_eq!(merged.max_open_archives, 64);
        assert_eq!(merged.log_file, None);
        assert_eq!(merged.log_level, LogLevel::Info);
        assert_eq!(merged.mcp_http, None);
    }

    #[test]
    fn mcp_http_is_off_unless_enabled_and_checked_when_on() {
        let dir = std::env::temp_dir().join(format!("wzcr-mcp-http-cfg-{}", std::process::id()));
        let data = dir.join("Data");
        std::fs::create_dir_all(&data).unwrap();
        let toml = |extra: &str| {
            format!(
                "[mcp_http]\nenabled = true\ndata_roots = [{data:?}]\ntoken_file = {tok:?}\n{extra}",
                data = data.display().to_string(),
                tok = dir.join("tok").display().to_string(),
            )
        };
        // 꺼짐이 기본.
        let off = parse("[mcp_http]\ndata_roots = []\n").unwrap();
        assert_eq!(
            merge(None, &off, &Overrides::default()).unwrap().mcp_http,
            None
        );
        // 켜면 기본 주소·기본 루트.
        let on = merge(None, &parse(&toml("")).unwrap(), &Overrides::default())
            .unwrap()
            .mcp_http
            .unwrap();
        assert_eq!(on.listen.to_string(), DEFAULT_MCP_LISTEN);
        assert_eq!(on.data_root, data);
        // 루프백 밖은 거부.
        for listen in ["0.0.0.0:1234", "100.64.0.1:1234", "[::]:1234"] {
            let file = parse(&toml(&format!("listen = {listen:?}"))).unwrap();
            let err = merge(None, &file, &Overrides::default()).unwrap_err();
            assert!(err.contains("루프백"), "{listen}: {err}");
        }
        // data_roots 가 비거나 기본 루트가 그 밖이면 거부.
        let empty = parse("[mcp_http]\nenabled = true\n").unwrap();
        assert!(merge(None, &empty, &Overrides::default()).is_err());
        let outside = parse(&toml(&format!(
            "data_root = {:?}",
            std::env::temp_dir().display().to_string()
        )))
        .unwrap();
        assert!(merge(None, &outside, &Overrides::default())
            .unwrap_err()
            .contains("밖"));
        // 모르는 키는 오류.
        assert!(parse("[mcp_http]\nenable = true\n").is_err());
        // token_file 을 생략하면 실제로 읽은 설정 파일 옆이다.
        let no_token = parse(&format!(
            "[mcp_http]\nenabled = true\ndata_roots = [{:?}]\n",
            data.display().to_string()
        ))
        .unwrap();
        let chosen = dir.join("custom").join("daemon.toml");
        let http = merge(Some(chosen), &no_token, &Overrides::default())
            .unwrap()
            .mcp_http
            .unwrap();
        assert_eq!(http.token_file, dir.join("custom").join("mcp-token"));

        // 토큰 파일은 없으면 만들고, 있으면 그대로 읽는다.
        let tok = dir.join("tok");
        let _ = std::fs::remove_file(&tok);
        let first = load_or_create_token(&tok, || "a".repeat(64)).unwrap();
        let again = load_or_create_token(&tok, || "b".repeat(64)).unwrap();
        assert_eq!(first, again);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&tok).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
