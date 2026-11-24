//! Apple String Catalog (.xcstrings) parser, data structures, and indexing engine.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::language::Language;

/// Apple String Catalog schema (.xcstrings format).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XcStrings {
    /// Source base language (typically "ko").
    #[serde(rename = "sourceLanguage")]
    pub source_language: String,

    /// Format version (typically "1.0").
    pub version: String,

    /// Dictionary of localized string keys and metadata.
    #[serde(default)]
    pub strings: HashMap<String, StringEntry>,
}

impl Default for XcStrings {
    fn default() -> Self {
        Self {
            source_language: "ko".to_string(),
            version: "1.0".to_string(),
            strings: HashMap::new(),
        }
    }
}

/// A localized string entry inside an `.xcstrings` catalog.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StringEntry {
    /// Developer comment explaining usage and context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,

    /// Apple extraction state ("manual", "extracted_with_value", etc.).
    #[serde(
        rename = "extractionState",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub extraction_state: Option<String>,

    /// Language-keyed localizations for this entry.
    #[serde(default)]
    pub localizations: HashMap<String, Localization>,
}

/// Localization for a single language inside a `StringEntry`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Localization {
    /// Simple string unit containing translation value and state.
    #[serde(
        rename = "stringUnit",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub string_unit: Option<StringUnit>,

    /// Variations such as pluralization forms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variations: Option<Variations>,

    /// Optional variable substitutions metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub substitutions: Option<serde_json::Value>,
}

/// A single translation unit in the String Catalog.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StringUnit {
    /// Localization state ("translated", "new", "needs_review").
    pub state: String,

    /// The localized text value.
    pub value: String,
}

/// Plural and device variations supported in Apple String Catalog.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Variations {
    /// Pluralization variations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plural: Option<PluralVariations>,
}

/// Plural rule buckets (CLDR standard categories).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PluralVariations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero: Option<StringUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub one: Option<StringUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two: Option<StringUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub few: Option<StringUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub many: Option<StringUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<StringUnit>,
}

/// Errors occurring during Apple String Catalog parsing or validation.
#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("failed to parse .xcstrings JSON: {0}")]
    JsonParse(#[from] serde_json::Error),

    #[error("invalid catalog version: {0}")]
    InvalidVersion(String),
}

/// Fast in-memory indexed translation catalog.
#[derive(Debug, Clone)]
pub struct StringCatalog {
    source_language: Language,
    /// Raw entries preserved for round-trip or metadata inspection.
    raw: XcStrings,
    /// Fast flattened lookup table: key -> (language_code -> translated_value)
    translations: HashMap<String, HashMap<String, String>>,
}

impl Default for StringCatalog {
    fn default() -> Self {
        Self {
            source_language: Language::Ko,
            raw: XcStrings::default(),
            translations: HashMap::new(),
        }
    }
}

impl StringCatalog {
    /// Creates an empty catalog with the given source language.
    #[must_use]
    pub fn new(source_language: Language) -> Self {
        Self {
            source_language,
            raw: XcStrings {
                source_language: source_language.code().to_string(),
                version: "1.0".to_string(),
                strings: HashMap::new(),
            },
            translations: HashMap::new(),
        }
    }

    /// Loads and indexes an Apple String Catalog from raw JSON string.
    pub fn from_json_str(json_str: &str) -> Result<Self, CatalogError> {
        let xc: XcStrings = serde_json::from_str(json_str)?;
        Ok(Self::from_xcstrings(xc))
    }

    /// Indexes an `XcStrings` data model into the fast lookup table.
    #[must_use]
    pub fn from_xcstrings(xc: XcStrings) -> Self {
        let source_language = Language::from_code(&xc.source_language).unwrap_or(Language::Ko);
        let mut translations = HashMap::with_capacity(xc.strings.len());

        for (key, entry) in &xc.strings {
            let mut lang_map = HashMap::with_capacity(entry.localizations.len());
            for (lang_code, loc) in &entry.localizations {
                if let Some(ref unit) = loc.string_unit {
                    // Only index translated or populated values
                    if !unit.value.is_empty() {
                        lang_map.insert(lang_code.clone(), unit.value.clone());
                    }
                } else if let Some(ref variations) = loc.variations {
                    if let Some(ref plural) = variations.plural {
                        if let Some(ref other) = plural.other {
                            if !other.value.is_empty() {
                                lang_map.insert(lang_code.clone(), other.value.clone());
                            }
                        }
                    }
                }
            }
            translations.insert(key.clone(), lang_map);
        }

        Self {
            source_language,
            raw: xc,
            translations,
        }
    }

    /// Returns the source base language of the catalog.
    #[must_use]
    pub const fn source_language(&self) -> Language {
        self.source_language
    }

    /// Returns the total count of distinct translation keys.
    #[must_use]
    pub fn key_count(&self) -> usize {
        self.translations.len()
    }

    /// Retrieves a translation for `key` under `lang`.
    ///
    /// Applies strict multi-tier fallback:
    /// 1. Target language exact match
    /// 2. Source language (ko) fallback
    /// 3. English (en) fallback
    /// 4. Returns `None` if completely missing
    #[must_use]
    pub fn get(&self, key: &str, lang: Language) -> Option<&str> {
        self.get_by_code(key, lang.code())
    }

    /// Retrieves a translation for `key` under an arbitrary language code string `lang_code`.
    ///
    /// Applies multi-tier fallback:
    /// 1. Target language code exact match
    /// 2. Source language fallback (default "ko")
    /// 3. English fallback ("en")
    /// 4. Returns `None` if completely missing
    #[must_use]
    pub fn get_by_code(&self, key: &str, lang_code: &str) -> Option<&str> {
        let lang_map = self.translations.get(key)?;

        // 1. Target language exact match
        if let Some(val) = lang_map.get(lang_code) {
            return Some(val.as_str());
        }

        // 2. Source language fallback
        let src_code = self.source_language.code();
        if lang_code != src_code {
            if let Some(val) = lang_map.get(src_code) {
                return Some(val.as_str());
            }
        }

        // 3. English fallback
        if lang_code != "en" && src_code != "en" {
            if let Some(val) = lang_map.get("en") {
                return Some(val.as_str());
            }
        }

        None
    }

    /// Loads and merges a simple key-value dictionary JSON string for a given language code.
    ///
    /// Format:
    /// ```json
    /// {
    ///   "menu.file": "Archivo",
    ///   "menu.help": "Ayuda"
    /// }
    /// ```
    ///
    /// Allows easy drop-in of custom language packs without understanding Apple String Catalog metadata.
    /// Returns the number of translation keys inserted or updated.
    pub fn load_simple_json(
        &mut self,
        lang_code: &str,
        json_str: &str,
    ) -> Result<usize, serde_json::Error> {
        let dict: HashMap<String, String> = serde_json::from_str(json_str)?;
        let count = dict.len();

        for (k, v) in dict {
            // Update fast lookup table
            self.translations
                .entry(k.clone())
                .or_default()
                .insert(lang_code.to_string(), v.clone());

            // Mirror into raw XcStrings structure for fidelity
            let entry = self.raw.strings.entry(k).or_default();
            entry.localizations.insert(
                lang_code.to_string(),
                Localization {
                    string_unit: Some(StringUnit {
                        state: "translated".to_string(),
                        value: v,
                    }),
                    variations: None,
                    substitutions: None,
                },
            );
        }

        Ok(count)
    }

    /// Returns a sorted list of all language codes available across all keys in the catalog.
    #[must_use]
    pub fn available_language_codes(&self) -> Vec<String> {
        let mut codes = std::collections::HashSet::new();
        codes.insert(self.source_language.code().to_string());
        for lang_map in self.translations.values() {
            for c in lang_map.keys() {
                codes.insert(c.clone());
            }
        }
        let mut res: Vec<String> = codes.into_iter().collect();
        res.sort();
        res
    }

    /// Retrieves developer comment associated with `key`.
    #[must_use]
    pub fn get_comment(&self, key: &str) -> Option<&str> {
        self.raw.strings.get(key).and_then(|e| e.comment.as_deref())
    }

    /// Merges another catalog into this one. Entries from `other` overwrite existing keys.
    pub fn merge(&mut self, other: StringCatalog) {
        for (key, other_langs) in other.translations {
            let entry = self.translations.entry(key.clone()).or_default();
            for (lang, val) in other_langs {
                entry.insert(lang, val);
            }
        }
        for (key, entry) in other.raw.strings {
            self.raw.strings.insert(key, entry);
        }
    }

    /// Serializes back into Apple `.xcstrings` JSON format.
    pub fn to_json_string_pretty(&self) -> Result<String, CatalogError> {
        serde_json::to_string_pretty(&self.raw).map_err(CatalogError::JsonParse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_XCSTRINGS: &str = r#"{
  "sourceLanguage": "ko",
  "version": "1.0",
  "strings": {
    "menu.file": {
      "comment": "Main top file menu",
      "localizations": {
        "ko": { "stringUnit": { "state": "translated", "value": "파일" } },
        "en": { "stringUnit": { "state": "translated", "value": "File" } },
        "zh-Hans": { "stringUnit": { "state": "translated", "value": "文件" } }
      }
    },
    "only.korean": {
      "localizations": {
        "ko": { "stringUnit": { "state": "translated", "value": "오직 한국어" } }
      }
    }
  }
}"#;

    #[test]
    fn test_parse_sample_xcstrings() {
        let catalog = StringCatalog::from_json_str(SAMPLE_XCSTRINGS).expect("parse json");
        assert_eq!(catalog.source_language(), Language::Ko);
        assert_eq!(catalog.key_count(), 2);

        // Exact match
        assert_eq!(catalog.get("menu.file", Language::Ko), Some("파일"));
        assert_eq!(catalog.get("menu.file", Language::En), Some("File"));
        assert_eq!(catalog.get("menu.file", Language::ZhHans), Some("文件"));

        // Fallback to source language (ko) when zh-Hant is missing
        assert_eq!(catalog.get("menu.file", Language::ZhHant), Some("파일"));

        // Missing key fallback
        assert_eq!(catalog.get("nonexistent.key", Language::Ko), None);
        assert_eq!(
            catalog.get("only.korean", Language::Ja),
            Some("오직 한국어")
        );
    }
}
