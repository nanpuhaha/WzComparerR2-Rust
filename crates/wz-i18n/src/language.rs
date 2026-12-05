//! Language definitions and code mapping for WzComparerR2 localization.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Metadata describing an interface locale (can be standard or dynamically registered).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LocaleInfo {
    /// Standard language/region code (e.g. "ko", "en", "es", "de").
    pub code: String,
    /// Native display name (e.g. "한국어", "English", "Español", "Deutsch").
    pub name: String,
    /// Flag emoji (e.g. "🇰🇷", "🇪🇸", "🇩🇪", or "🌐" as default).
    pub flag: String,
}

impl LocaleInfo {
    /// Creates a new locale description.
    #[must_use]
    pub fn new(code: impl Into<String>, name: impl Into<String>, flag: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            name: name.into(),
            flag: flag.into(),
        }
    }

    /// Formatted UI label: "{flag} {name}".
    #[must_use]
    pub fn label(&self) -> String {
        format!("{} {}", self.flag, self.name)
    }
}

/// Supported interface languages for WzComparerR2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Language {
    /// Korean (Default, Source Language)
    #[default]
    #[serde(rename = "ko")]
    Ko,
    /// English
    #[serde(rename = "en")]
    En,
    /// Simplified Chinese (简体中文)
    #[serde(rename = "zh-Hans")]
    ZhHans,
    /// Traditional Chinese (繁體中文)
    #[serde(rename = "zh-Hant")]
    ZhHant,
    /// Japanese (日本語)
    #[serde(rename = "ja")]
    Ja,
}

impl Language {
    /// Array containing all supported languages.
    pub const ALL: [Language; 5] = [
        Language::Ko,
        Language::En,
        Language::ZhHans,
        Language::ZhHant,
        Language::Ja,
    ];

    /// Returns the standard ISO/Apple String Catalog language identifier.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Ko => "ko",
            Self::En => "en",
            Self::ZhHans => "zh-Hans",
            Self::ZhHant => "zh-Hant",
            Self::Ja => "ja",
        }
    }

    /// Returns the localized display name of this language in its native script.
    #[must_use]
    pub const fn native_name(&self) -> &'static str {
        match self {
            Self::Ko => "한국어",
            Self::En => "English",
            Self::ZhHans => "简体中文",
            Self::ZhHant => "繁體中文",
            Self::Ja => "日本語",
        }
    }

    /// Returns the representative national/regional flag emoji.
    #[must_use]
    pub const fn flag_emoji(&self) -> &'static str {
        match self {
            Self::Ko => "🇰🇷",
            Self::En => "🇺🇸",
            Self::ZhHans => "🇨🇳",
            Self::ZhHant => "🇹🇼",
            Self::Ja => "🇯🇵",
        }
    }

    /// Converts this language into a standard `LocaleInfo` structure.
    #[must_use]
    pub fn to_locale_info(&self) -> LocaleInfo {
        LocaleInfo {
            code: self.code().to_string(),
            name: self.native_name().to_string(),
            flag: self.flag_emoji().to_string(),
        }
    }

    /// Returns a full label formatted as "{flag} {native_name}".
    #[must_use]
    pub fn label(&self) -> String {
        format!("{} {}", self.flag_emoji(), self.native_name())
    }

    /// Matches a language identifier string case-insensitively.
    ///
    /// Accepts codes like "ko", "en", "zh-Hans", "zh_hans", "zh-CN", "zh-TW", "ja", etc.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        let normalized = code.trim().replace('_', "-").to_lowercase();
        match normalized.as_str() {
            "ko" | "ko-kr" | "kor" | "korean" => Some(Self::Ko),
            "en" | "en-us" | "en-gb" | "eng" | "english" => Some(Self::En),
            "zh-hans" | "zh-cn" | "zh-sg" | "zh-chs" | "chs" | "sc" => Some(Self::ZhHans),
            "zh-hant" | "zh-tw" | "zh-hk" | "zh-cht" | "cht" | "tc" => Some(Self::ZhHant),
            "ja" | "ja-jp" | "jpn" | "japanese" => Some(Self::Ja),
            _ => None,
        }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code())
    }
}

impl FromStr for Language {
    type Err = LanguageParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_code(s).ok_or_else(|| LanguageParseError(s.to_string()))
    }
}

/// Error returned when parsing an unrecognized language code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unsupported language code: {0}")]
pub struct LanguageParseError(pub String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_codes_and_roundtrip() {
        for lang in Language::ALL {
            assert_eq!(Language::from_code(lang.code()), Some(lang));
            let json = serde_json::to_string(&lang).expect("serialize");
            let deserialized: Language = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(lang, deserialized);
        }
    }

    #[test]
    fn test_flexible_language_parsing() {
        assert_eq!(Language::from_code("ko_KR"), Some(Language::Ko));
        assert_eq!(Language::from_code("ZH-CN"), Some(Language::ZhHans));
        assert_eq!(Language::from_code("zh_TW"), Some(Language::ZhHant));
        assert_eq!(Language::from_code("ja-jp"), Some(Language::Ja));
        assert_eq!(Language::from_code("unknown"), None);
    }
}
