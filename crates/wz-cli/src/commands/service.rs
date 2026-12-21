//! `wz daemon install|uninstall [--print]`: 사용자 수준 서비스 등록 (#61, ADR-0007).
//!
//! 관리자 권한 없이 현재 사용자에게만 등록한다. 템플릿은 코드 안 문자열이고, `--print` 는 파일 내용과
//! 실행할 명령만 보여 주고 아무것도 바꾸지 않는다.
//!
//! | OS | 등록 |
//! | --- | --- |
//! | Linux | `$XDG_CONFIG_HOME/systemd/user/wzcr.service`(없으면 `~/.config/…`) + `systemctl --user enable --now` |
//! | macOS | `~/Library/LaunchAgents/io.github.nanpuhaha.wzcr.plist` + `launchctl bootstrap gui/<uid>` |
//! | Windows | `HKCU\…\CurrentVersion\Run` 값 → 로그온 때 `wz daemon start`(창 없이 `daemon run` 을 띄운다) |
//!
//! Windows 는 작업 스케줄러 대신 HKCU `Run` 키를 쓴다. `schtasks /SC ONLOGON` 은 모든 사용자 로그온
//! 트리거라 관리자 권한이 있어야 만들 수 있다.

use std::path::{Path, PathBuf};

/// launchd 레이블.
pub const LAUNCHD_LABEL: &str = "io.github.nanpuhaha.wzcr";
/// 로그온 때 실행할 프로그램을 적는 사용자 레지스트리 키.
pub const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
/// `Run` 키 안의 값 이름.
pub const RUN_VALUE: &str = "WzComparerR2Daemon";
/// systemd 유닛 이름.
pub const SYSTEMD_UNIT: &str = "wzcr.service";

/// 대상 OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// systemd 사용자 유닛.
    Linux,
    /// launchd 사용자 에이전트.
    MacOs,
    /// 사용자 `Run` 레지스트리 키.
    Windows,
}

impl Platform {
    /// 이 프로그램이 도는 OS.
    pub fn current() -> Option<Self> {
        if cfg!(target_os = "linux") {
            Some(Self::Linux)
        } else if cfg!(target_os = "macos") {
            Some(Self::MacOs)
        } else if cfg!(windows) {
            Some(Self::Windows)
        } else {
            None
        }
    }
}

/// 등록에 필요한 값. 테스트는 고정값으로 만든다.
#[derive(Debug, Clone)]
pub struct Context {
    /// `wz` 실행 파일 절대 경로.
    pub exe: PathBuf,
    /// 홈 디렉터리(Windows 는 쓰지 않는다).
    pub home: PathBuf,
    /// 사용자 uid(macOS `launchctl` 대상).
    pub uid: String,
    /// `XDG_CONFIG_HOME`(Linux). 절대 경로일 때만 쓰고, 아니면 `~/.config`.
    pub config_home: Option<PathBuf>,
}

/// 쓸 파일 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// 경로.
    pub path: PathBuf,
    /// 내용.
    pub contents: String,
}

/// 등록·해제 계획: 쓸(지울) 파일과 차례로 실행할 명령.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// 설치는 쓸 파일, 해제는 지울 파일.
    pub files: Vec<File>,
    /// 명령(프로그램, 인자).
    pub commands: Vec<Vec<String>>,
    /// `--print` 에서 명령을 cmd 식(`"…"`)으로 적는다. 아니면 POSIX 셸 식(`'…'`).
    pub cmd_quoting: bool,
}

impl Plan {
    /// `--print` 출력.
    pub fn render(&self, action: &str) -> String {
        let mut out = String::new();
        for file in &self.files {
            if action == "install" {
                out.push_str(&format!(
                    "# 파일: {}\n{}",
                    file.path.display(),
                    file.contents
                ));
                if !file.contents.ends_with('\n') {
                    out.push('\n');
                }
                out.push('\n');
            } else {
                out.push_str(&format!("# 지울 파일: {}\n", file.path.display()));
            }
        }
        out.push_str("# 명령\n");
        for command in &self.commands {
            if self.cmd_quoting {
                out.push_str(&cmd_line(command));
            } else {
                out.push_str(&shell_line(command));
            }
            out.push('\n');
        }
        out
    }
}

/// cmd 에 그대로 붙여 넣을 수 있게 공백·따옴표가 든 인자를 `"…"` 로 감싸고 안의 `"` 는 `\"` 로 쓴다.
fn cmd_line(command: &[String]) -> String {
    command
        .iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains(|c: char| c.is_whitespace() || c == '"') {
                format!("\"{}\"", arg.replace('"', "\\\""))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// POSIX 셸에 그대로 붙여 넣을 수 있게, 안전한 글자만으로 된 인자가 아니면 `'…'` 로 감싼다.
fn shell_line(command: &[String]) -> String {
    fn safe(c: char) -> bool {
        c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c)
    }
    command
        .iter()
        .map(|arg| {
            if arg.is_empty() || !arg.chars().all(safe) {
                format!("'{}'", arg.replace('\'', r"'\''"))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn s(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_owned()).collect()
}

/// 설치 계획.
pub fn install_plan(platform: Platform, cx: &Context) -> Plan {
    match platform {
        Platform::Linux => Plan {
            cmd_quoting: false,
            files: vec![File {
                path: systemd_path(cx),
                contents: systemd_unit(&cx.exe),
            }],
            commands: vec![
                s(&["systemctl", "--user", "daemon-reload"]),
                s(&["systemctl", "--user", "enable", "--now", SYSTEMD_UNIT]),
            ],
        },
        Platform::MacOs => {
            let plist = launchd_path(&cx.home);
            Plan {
                cmd_quoting: false,
                files: vec![File {
                    path: plist.clone(),
                    contents: launchd_plist(&cx.exe, &cx.home),
                }],
                commands: vec![vec![
                    "launchctl".into(),
                    "bootstrap".into(),
                    format!("gui/{}", cx.uid),
                    plist.display().to_string(),
                ]],
            }
        }
        Platform::Windows => Plan {
            files: Vec::new(),
            cmd_quoting: true,
            commands: vec![
                vec![
                    "reg".into(),
                    "add".into(),
                    RUN_KEY.into(),
                    "/v".into(),
                    RUN_VALUE.into(),
                    "/t".into(),
                    "REG_SZ".into(),
                    "/d".into(),
                    format!("\"{}\" daemon start", cx.exe.display()),
                    "/f".into(),
                ],
                // systemd `--now`, launchd `RunAtLoad` 처럼 지금도 띄운다(이미 떠 있으면 그대로 둔다).
                vec![
                    cx.exe.display().to_string(),
                    "daemon".into(),
                    "start".into(),
                ],
            ],
        },
    }
}

/// 해제 계획.
pub fn uninstall_plan(platform: Platform, cx: &Context) -> Plan {
    match platform {
        Platform::Linux => Plan {
            cmd_quoting: false,
            files: vec![File {
                path: systemd_path(cx),
                contents: String::new(),
            }],
            commands: vec![
                s(&["systemctl", "--user", "disable", "--now", SYSTEMD_UNIT]),
                s(&["systemctl", "--user", "daemon-reload"]),
            ],
        },
        Platform::MacOs => Plan {
            cmd_quoting: false,
            files: vec![File {
                path: launchd_path(&cx.home),
                contents: String::new(),
            }],
            commands: vec![vec![
                "launchctl".into(),
                "bootout".into(),
                format!("gui/{}/{LAUNCHD_LABEL}", cx.uid),
            ]],
        },
        Platform::Windows => Plan {
            files: Vec::new(),
            cmd_quoting: true,
            commands: vec![s(&["reg", "delete", RUN_KEY, "/v", RUN_VALUE, "/f"])],
        },
    }
}

// systemd·launchd 경로는 Unix 에서만 쓴다. `/` 로 이어 붙여 어느 OS 에서 만들어도(골든 테스트)
// 같은 문자열이 되게 한다.
fn unix_join(home: &Path, rest: &str) -> PathBuf {
    PathBuf::from(format!(
        "{}/{rest}",
        home.display().to_string().trim_end_matches('/')
    ))
}

/// systemd 사용자 유닛 경로. systemd 는 `$XDG_CONFIG_HOME/systemd/user` 를 찾고, 없을 때만
/// `~/.config/systemd/user` 를 찾는다. XDG 규약대로 상대 경로는 무시한다.
fn systemd_path(cx: &Context) -> PathBuf {
    let rest = format!("systemd/user/{SYSTEMD_UNIT}");
    match &cx.config_home {
        Some(dir) if dir.display().to_string().starts_with('/') => unix_join(dir, &rest),
        _ => unix_join(&cx.home, &format!(".config/{rest}")),
    }
}

fn launchd_path(home: &Path) -> PathBuf {
    unix_join(home, &format!("Library/LaunchAgents/{LAUNCHD_LABEL}.plist"))
}

/// systemd 는 `%` 를 지정자로 읽고, 따옴표 안의 `\` 와 `"` 를 이스케이프로 읽는다.
fn systemd_quote(value: &str) -> String {
    let escaped = value
        .replace('\\', r"\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}

fn systemd_unit(exe: &Path) -> String {
    format!(
        "[Unit]
Description=WzComparerR2 daemon (wz daemon run)
Documentation=https://github.com/nanpuhaha/WzComparerR2-Rust

[Service]
Type=simple
ExecStart={} daemon run
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
",
        systemd_quote(&exe.display().to_string())
    )
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn launchd_plist(exe: &Path, home: &Path) -> String {
    let log = unix_join(home, "Library/Logs/wzcr/wzd.log");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>daemon</string>
    <string>run</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ProcessType</key>
  <string>Background</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
        label = LAUNCHD_LABEL,
        exe = xml_escape(&exe.display().to_string()),
        log = xml_escape(&log.display().to_string()),
    )
}

fn current_context() -> Result<Context, Box<dyn std::error::Error>> {
    let exe = std::env::current_exe()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    let uid = if cfg!(target_os = "macos") {
        let out = std::process::Command::new("id").arg("-u").output()?;
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    } else {
        String::new()
    };
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    Ok(Context {
        exe,
        home,
        uid,
        config_home,
    })
}

/// `wz daemon install [--print]`.
pub fn cmd_install(print: bool) -> Result<(), Box<dyn std::error::Error>> {
    let platform = Platform::current().ok_or("이 OS 의 서비스 등록은 지원하지 않는다")?;
    let cx = current_context()?;
    let plan = install_plan(platform, &cx);
    if print {
        print!("{}", plan.render("install"));
        return Ok(());
    }
    if platform == Platform::MacOs {
        // 이미 올라가 있으면 bootstrap 이 실패한다. 먼저 내린다(없으면 실패해도 괜찮다).
        let _ = std::process::Command::new("launchctl")
            .args(["bootout", &format!("gui/{}/{LAUNCHD_LABEL}", cx.uid)])
            .output();
        std::fs::create_dir_all(cx.home.join("Library").join("Logs").join("wzcr"))?;
    }
    for file in &plan.files {
        if let Some(dir) = file.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&file.path, &file.contents)?;
        println!("썼다: {}", file.path.display());
    }
    run_all(&plan.commands, false)?;
    println!("등록했다. 로그온할 때마다 데몬이 뜬다 (`wz daemon status` 로 확인)");
    Ok(())
}

/// `wz daemon uninstall [--print]`.
pub fn cmd_uninstall(print: bool) -> Result<(), Box<dyn std::error::Error>> {
    let platform = Platform::current().ok_or("이 OS 의 서비스 등록은 지원하지 않는다")?;
    let cx = current_context()?;
    let plan = uninstall_plan(platform, &cx);
    if print {
        print!("{}", plan.render("uninstall"));
        return Ok(());
    }
    // 등록이 없을 수도 있으니 명령 실패는 경고만 한다.
    run_all(&plan.commands, true)?;
    for file in &plan.files {
        match std::fs::remove_file(&file.path) {
            Ok(()) => println!("지웠다: {}", file.path.display()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("{}: {err}", file.path.display()).into()),
        }
    }
    println!("등록을 풀었다. 떠 있는 데몬은 `wz daemon stop` 으로 멈춘다");
    Ok(())
}

fn run_all(commands: &[Vec<String>], tolerate: bool) -> Result<(), Box<dyn std::error::Error>> {
    for command in commands {
        let Some((program, args)) = command.split_first() else {
            continue;
        };
        let status = std::process::Command::new(program).args(args).status();
        match status {
            Ok(status) if status.success() => {}
            Ok(status) if tolerate => {
                eprintln!("wz: 경고: `{}` 가 {status} 로 끝났다", shell_line(command));
            }
            Ok(status) => {
                return Err(format!("`{}` 가 {status} 로 끝났다", shell_line(command)).into())
            }
            Err(err) if tolerate => {
                eprintln!("wz: 경고: `{}` 실행 실패: {err}", shell_line(command))
            }
            Err(err) => return Err(format!("`{}` 실행 실패: {err}", shell_line(command)).into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx() -> Context {
        Context {
            exe: PathBuf::from("/opt/wz tools/bin/wz"),
            home: PathBuf::from("/home/kim"),
            uid: "501".into(),
            config_home: None,
        }
    }

    fn golden(name: &str, actual: &str) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../golden/service")
            .join(name);
        if std::env::var_os("WZ_UPDATE_GOLDEN").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, actual).unwrap();
            return;
        }
        let expected = std::fs::read_to_string(&path)
            .unwrap_or_else(|_| panic!("{} 이 없다. WZ_UPDATE_GOLDEN=1 로 만든다", path.display()))
            .replace("\r\n", "\n");
        assert_eq!(actual, expected, "{name} 이 골든과 다르다");
    }

    #[test]
    fn templates_match_golden() {
        for (platform, name) in [
            (Platform::Linux, "linux"),
            (Platform::MacOs, "macos"),
            (Platform::Windows, "windows"),
        ] {
            golden(
                &format!("{name}-install.txt"),
                &install_plan(platform, &cx()).render("install"),
            );
            golden(
                &format!("{name}-uninstall.txt"),
                &uninstall_plan(platform, &cx()).render("uninstall"),
            );
        }
    }

    #[test]
    fn systemd_unit_follows_xdg_config_home() {
        let mut cx = cx();
        cx.config_home = Some(PathBuf::from("/srv/conf/"));
        assert_eq!(
            systemd_path(&cx),
            PathBuf::from("/srv/conf/systemd/user/wzcr.service")
        );
        // XDG 규약: 상대 경로는 무시한다.
        cx.config_home = Some(PathBuf::from("conf"));
        assert_eq!(
            systemd_path(&cx),
            PathBuf::from("/home/kim/.config/systemd/user/wzcr.service")
        );
    }

    #[test]
    fn printed_shell_commands_quote_every_metacharacter() {
        let line = shell_line(&s(&[
            "launchctl",
            "/Users/test(1)/a.plist",
            "x&y",
            "a;b",
            "it's",
            "*",
            "gui/501",
        ]));
        assert_eq!(
            line,
            r"launchctl '/Users/test(1)/a.plist' 'x&y' 'a;b' 'it'\''s' '*' gui/501"
        );
    }

    #[test]
    fn values_are_escaped_for_each_format() {
        let odd = Path::new(r#"/a b/100%/"q"\w&<z>"#);
        assert_eq!(
            systemd_quote(&odd.display().to_string()),
            r#""/a b/100%%/\"q\"\\w&<z>""#
        );
        let plist = launchd_plist(odd, Path::new("/h"));
        assert!(plist.contains("<string>/a b/100%/&quot;q&quot;\\w&amp;&lt;z&gt;</string>"));
    }
}
