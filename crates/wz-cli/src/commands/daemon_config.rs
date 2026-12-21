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
//! `log_level`(로그는 [`super::daemon_log`]).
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
#[must_use]
pub fn merge(file_path: Option<PathBuf>, file: &DaemonFile, flags: &Overrides) -> Effective {
    let nonzero = |secs: Option<u64>| secs.filter(|s| *s > 0);
    Effective {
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
    }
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
    let effective = merge(path, &file, &Overrides::default());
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
    Ok(())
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
        };
        let merged = merge(None, &file, &Overrides::default());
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
        let merged = merge(None, &file, &flags);
        assert_eq!(merged.log_file, Some(PathBuf::from("/from/flag.log")));
        assert_eq!(merged.log_level, LogLevel::Debug);
        assert_eq!(merged.artifact_dir, PathBuf::from("/from/flag"));
        assert_eq!(merged.idle_exit_secs, None);
        assert_eq!(merged.idle_release_secs, Some(30));

        // 아무것도 없으면 기본값: 유휴 해제 300초, 종료 없음.
        let merged = merge(None, &DaemonFile::default(), &Overrides::default());
        assert_eq!(merged.idle_release_secs, Some(300));
        assert_eq!(merged.idle_exit_secs, None);
        assert_eq!(merged.max_open_archives, 64);
        assert_eq!(merged.log_file, None);
        assert_eq!(merged.log_level, LogLevel::Info);
    }
}
