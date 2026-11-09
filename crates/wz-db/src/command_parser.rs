//! `CommandParser.cs` + 채팅 명령 분해 (`FrmMapRender2.ChatCommand`).
//!
//! 원본 채팅 입력은 두 단계로 처리된다.
//!
//! 1. `ChatBox_TextSubmit` — `string.IsNullOrWhiteSpace` 로 거르고,
//!    `StartsWith("/")` 면 명령, 아니면 일반 채팅.
//! 2. `ChatCommand` — `command.Split((char[])null, RemoveEmptyEntries)` 로
//!    토큰을 만들고 `arguments[0].ToLower()` 로 디스패치한 뒤, 각 명령이
//!    [`CommandParser`] 로 플래그/옵션/포지셔널을 뽑는다.
//!
//! **따옴표/이스케이프는 원본에 없다.** `"a b"` 는 `"a` 와 `b"` 두 토큰이고
//! `a\ b` 는 `a\` 와 `b` 다. 이 모듈은 그 사실을 그대로 옮기고 테스트로
//! 고정한다 ([`split_command_line`]).
//!
//! # 원본 의미론 (그대로 유지)
//!
//! - 옵션은 `OptionArgCount` 개까지 **뒤따르는 토큰**을 먹되, 토큰이 임의의
//!   `ArgSpec` 별칭과 같으면 즉시 멈춘다. 모자라면 **빈 문자열**로 채운다.
//! - 별칭 사전은 **대소문자 구분**(ordinal)이다. `-F` 는 `-f` 가 아니다.
//! - 알 수 없는 토큰이 `-` 로 시작하고 **정수로 파싱되지 않으면** unknown flag,
//!   아니면 positional. 즉 `-5` 는 positional 이다.
//! - 같은 옵션을 두 번 주면 나중 것이 이전 것을 덮어쓴다.
//! - `Command` 는 첫 토큰 그대로(`/summon`), 소문자화는 호출자 몫이다.

use crate::dotnet_text::{int_try_parse, split_whitespace_csharp, to_lower_invariant};

/// `CommandParser.ArgType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgType {
    Flag,
    Option,
}

/// `CommandParser.ArgSpec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArgSpec {
    /// 정규 이름. `HasFlag`/`GetOption` 은 이 이름으로 조회한다 (`-f` 가 아니라 `Flip`).
    pub name: &'static str,
    pub arg_type: ArgType,
    pub option_arg_count: usize,
    pub aliases: &'static [&'static str],
}

/// `CommandParser` — 토큰 목록 → 플래그/옵션/포지셔널.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandParser {
    command: Option<String>,
    flags: Vec<String>,
    unknown_flags: Vec<String>,
    options: Vec<(String, Vec<String>)>,
    positionals: Vec<String>,
}

impl CommandParser {
    pub fn new(specs: &[ArgSpec], arguments: &[String]) -> Self {
        let mut parser = Self::default();
        parser.parse(specs, arguments);
        parser
    }

    /// 명령 분해 + 파싱을 한 번에. `specs` 는 보통 [`summon_specs`] 등.
    pub fn from_line(specs: &[ArgSpec], line: &str) -> Self {
        Self::new(specs, &split_command_line(line))
    }

    fn parse(&mut self, specs: &[ArgSpec], arguments: &[String]) {
        let Some((command, rest)) = arguments.split_first() else {
            return;
        };
        self.command = Some(command.clone());

        let find_spec = |alias: &str| -> Option<&ArgSpec> {
            specs.iter().find(|spec| spec.aliases.contains(&alias))
        };

        let mut i = 0;
        while i < rest.len() {
            let arg = &rest[i];
            if let Some(spec) = find_spec(arg) {
                match spec.arg_type {
                    ArgType::Flag => self.add_flag(spec.name),
                    ArgType::Option => {
                        let mut inner = Vec::new();
                        let mut consumed = 0usize;
                        while i + 1 + consumed < rest.len() && consumed < spec.option_arg_count {
                            let inner_arg = &rest[i + 1 + consumed];
                            if find_spec(inner_arg).is_some() {
                                break;
                            }
                            inner.push(inner_arg.clone());
                            consumed += 1;
                        }
                        // C# 은 `consumed` 부터 `OptionArgCount` 까지 빈 문자열을 채운다.
                        while inner.len() < spec.option_arg_count {
                            inner.push(String::new());
                        }
                        self.set_option(spec.name, inner);
                        i += consumed;
                    }
                }
            } else if arg.starts_with('-') && int_try_parse(arg).is_none() {
                if !self.unknown_flags.contains(arg) {
                    self.unknown_flags.push(arg.clone());
                }
            } else {
                self.positionals.push(arg.clone());
            }
            i += 1;
        }
    }

    fn add_flag(&mut self, name: &str) {
        if !self.flags.iter().any(|flag| flag == name) {
            self.flags.push(name.to_string());
        }
    }

    fn set_option(&mut self, name: &str, values: Vec<String>) {
        if let Some((_, slot)) = self.options.iter_mut().find(|(key, _)| key == name) {
            *slot = values;
        } else {
            self.options.push((name.to_string(), values));
        }
    }

    /// `Command` — 첫 토큰. 토큰이 없으면 `None` (`null`).
    pub fn command(&self) -> Option<&str> {
        self.command.as_deref()
    }

    /// `arguments[0].ToLower()` — 명령 디스패치 키.
    pub fn command_name(&self) -> Option<String> {
        self.command.as_deref().map(to_lower_invariant)
    }

    pub fn has_flag(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }

    /// `GetOption` — 없으면 **빈 목록**(C# 은 `new List<string>()`).
    pub fn option(&self, name: &str) -> Vec<String> {
        self.options
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, values)| values.clone())
            .unwrap_or_default()
    }

    /// `GetPositional` — 범위 밖이면 `None` (`null`).
    pub fn positional(&self, index: usize) -> Option<&str> {
        self.positionals.get(index).map(String::as_str)
    }

    pub fn positionals(&self) -> &[String] {
        &self.positionals
    }

    /// `UnknownFlags` — C# `HashSet` 이라 순서 보장이 없다. 여기서는 처음 본 순서.
    pub fn unknown_flags(&self) -> &[String] {
        &self.unknown_flags
    }

    /// 플래그 정규 이름 (C# `HashSet` 순서 무보장 → 처음 본 순서).
    pub fn flags(&self) -> &[String] {
        &self.flags
    }

    /// 옵션 (정규 이름, 값 목록) — 삽입 순서.
    pub fn options(&self) -> &[(String, Vec<String>)] {
        &self.options
    }
}

/// `CommandParser.SummonSpecs` (`/summon`).
pub const SUMMON_SPECS: &[ArgSpec] = &[
    ArgSpec {
        name: "Flip",
        arg_type: ArgType::Flag,
        option_arg_count: 0,
        aliases: &["-f", "--flip"],
    },
    ArgSpec {
        name: "Regen",
        arg_type: ArgType::Flag,
        option_arg_count: 0,
        aliases: &["-r", "--regen"],
    },
    ArgSpec {
        name: "xRange",
        arg_type: ArgType::Option,
        option_arg_count: 2,
        aliases: &["-x", "--xrange"],
    },
];

/// `CommandParser.SkillSpecs` (`/skill`).
pub const SKILL_SPECS: &[ArgSpec] = &[
    ArgSpec {
        name: "Flip",
        arg_type: ArgType::Flag,
        option_arg_count: 0,
        aliases: &["-f", "--flip"],
    },
    ArgSpec {
        name: "Pos",
        arg_type: ArgType::Option,
        option_arg_count: 2,
        aliases: &["-p", "--pos"],
    },
    ArgSpec {
        name: "Range",
        arg_type: ArgType::Option,
        option_arg_count: 4,
        aliases: &["-r", "--range"],
    },
];

/// `CommandParser.AniSpecs` (`/ani`).
pub const ANI_SPECS: &[ArgSpec] = &[
    ArgSpec {
        name: "Flip",
        arg_type: ArgType::Flag,
        option_arg_count: 0,
        aliases: &["-f", "--flip"],
    },
    ArgSpec {
        name: "Pos",
        arg_type: ArgType::Option,
        option_arg_count: 2,
        aliases: &["-p", "--pos"],
    },
];

/// `command.Split((char[])null, RemoveEmptyEntries)`.
pub fn split_command_line(line: &str) -> Vec<String> {
    split_whitespace_csharp(line)
}

/// `ChatBox_TextSubmit` 의 명령 판정: `!IsNullOrWhiteSpace(text) && text.StartsWith("/")`.
pub fn is_command_line(text: &str) -> bool {
    let trimmed = text.trim_matches(crate::dotnet_text::csharp_is_whitespace);
    !trimmed.is_empty() && text.starts_with('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_and_command_only() {
        let parser = CommandParser::new(SUMMON_SPECS, &[]);
        assert_eq!(parser.command(), None);
        assert_eq!(parser.command_name(), None);
        assert!(parser.positionals().is_empty());

        let parser = CommandParser::new(SUMMON_SPECS, &args(&["/summon"]));
        assert_eq!(parser.command(), Some("/summon"));
        assert_eq!(parser.command_name().as_deref(), Some("/summon"));
        assert!(parser.positionals().is_empty());
    }

    #[test]
    fn flags_and_positionals() {
        let parser = CommandParser::new(
            SUMMON_SPECS,
            &args(&["/summon", "8880830", "100", "-200", "-f", "--regen"]),
        );
        assert_eq!(parser.positional(0), Some("8880830"));
        assert_eq!(parser.positional(1), Some("100"));
        // `-200` 은 정수이므로 unknown flag 가 아니라 positional.
        assert_eq!(parser.positional(2), Some("-200"));
        assert_eq!(parser.positional(3), None);
        assert!(parser.has_flag("Flip"));
        assert!(parser.has_flag("Regen"));
        assert!(!parser.has_flag("xRange"));
        assert!(parser.unknown_flags().is_empty());
    }

    #[test]
    fn negative_looking_unknown_flags() {
        let parser = CommandParser::new(
            SUMMON_SPECS,
            &args(&["/summon", "-x1", "--nope", "-", "+5"]),
        );
        assert_eq!(
            parser.unknown_flags(),
            ["-x1".to_string(), "--nope".to_string(), "-".to_string()]
        );
        // `+5` 는 `-` 로 시작하지 않으므로 positional (정수 파싱 여부 무관).
        assert_eq!(parser.positional(0), Some("+5"));
    }

    #[test]
    fn option_consumes_up_to_count_and_pads() {
        let parser = CommandParser::new(SUMMON_SPECS, &args(&["/summon", "1", "-x", "10", "20"]));
        assert_eq!(parser.option("xRange"), ["10", "20"]);
        assert_eq!(parser.positional(0), Some("1"));

        // 값이 모자라면 빈 문자열로 채운다.
        let parser = CommandParser::new(SUMMON_SPECS, &args(&["/summon", "1", "-x", "10"]));
        assert_eq!(parser.option("xRange"), ["10", ""]);

        let parser = CommandParser::new(SUMMON_SPECS, &args(&["/summon", "1", "-x"]));
        assert_eq!(parser.option("xRange"), ["", ""]);

        // 옵션 값이 별칭이면 거기서 멈춘다 (그 별칭은 다음 토큰으로 처리).
        let parser = CommandParser::new(SUMMON_SPECS, &args(&["/summon", "-x", "-f", "10", "20"]));
        assert_eq!(parser.option("xRange"), ["", ""]);
        assert!(parser.has_flag("Flip"));
        assert_eq!(parser.positional(0), Some("10"));
        assert_eq!(parser.positional(1), Some("20"));
    }

    #[test]
    fn option_arg_count_four_for_skill_range() {
        let parser = CommandParser::new(
            SKILL_SPECS,
            &args(&["/skill", "janus", "-r", "-10", "-20", "300", "400", "extra"]),
        );
        // `-10`/`-20` 은 별칭이 아니므로 옵션 값이 된다.
        assert_eq!(parser.option("Range"), ["-10", "-20", "300", "400"]);
        assert_eq!(parser.positional(0), Some("janus"));
        assert_eq!(parser.positional(1), Some("extra"));
        // 기본값(빈 목록) 도 확인.
        assert!(parser.option("Pos").is_empty());
        assert!(parser.option("nope").is_empty());
    }

    #[test]
    fn aliases_are_case_sensitive() {
        let parser = CommandParser::new(SUMMON_SPECS, &args(&["/summon", "-F", "--Flip"]));
        assert!(!parser.has_flag("Flip"));
        assert_eq!(
            parser.unknown_flags(),
            ["-F".to_string(), "--Flip".to_string()]
        );
    }

    #[test]
    fn duplicate_option_overwrites() {
        let parser = CommandParser::new(
            ANI_SPECS,
            &args(&["/ani", "a", "-p", "1", "2", "-p", "3", "4"]),
        );
        assert_eq!(parser.option("Pos"), ["3", "4"]);
        assert_eq!(parser.options().len(), 1);
    }

    #[test]
    fn split_has_no_quotes_or_escapes() {
        assert_eq!(
            split_command_line(r#"/summon "a b""#),
            ["/summon", "\"a", "b\""]
        );
        assert_eq!(split_command_line("/summon a\\ b"), ["/summon", "a\\", "b"]);
        assert_eq!(
            split_command_line("  /summon\t\t preset\n2  "),
            ["/summon", "preset", "2"]
        );
        assert!(split_command_line("").is_empty());
        assert!(split_command_line(" \t\u{a0} ").is_empty());
        // 한글 경계: 조사/공백 없이 붙으면 한 토큰.
        assert_eq!(split_command_line("/소환프리셋 1"), ["/소환프리셋", "1"]);
    }

    #[test]
    fn command_line_detection() {
        assert!(is_command_line("/summon"));
        // **앞 공백이 있으면 명령이 아니다** — C# `e.Text.StartsWith("/")` 는
        // 원본 문자열을 그대로 본다 (Trim 하지 않는다).
        assert!(!is_command_line("  /summon"));
        assert!(is_command_line("/"));
        assert!(!is_command_line("안녕 /summon"));
        assert!(!is_command_line("   "));
        assert!(!is_command_line(""));
    }

    #[test]
    fn from_line_end_to_end_summon_preset() {
        let parser = CommandParser::from_line(SUMMON_SPECS, "/summon preset 2 -f -x 10 20");
        assert_eq!(parser.command_name().as_deref(), Some("/summon"));
        assert_eq!(parser.positional(0), Some("preset"));
        assert_eq!(parser.positional(1), Some("2"));
        assert!(parser.has_flag("Flip"));
        assert_eq!(parser.option("xRange"), ["10", "20"]);
    }
}
