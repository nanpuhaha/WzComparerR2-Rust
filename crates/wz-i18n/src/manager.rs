//! Runtime I18n Manager providing dynamic language switching, variable substitutions,
//! and thread-safe global access.

use std::sync::{OnceLock, RwLock};

use crate::catalog::StringCatalog;
use crate::language::Language;

/// Embedded default Apple String Catalog (.xcstrings) bundled directly into the binary.
pub const DEFAULT_LOCALIZABLE_XCSTRINGS: &str = include_str!("../locales/Localizable.xcstrings");

/// Thread-safe internationalization manager.
pub struct I18nManager {
    current_language: RwLock<Language>,
    catalog: RwLock<StringCatalog>,
}

impl I18nManager {
    /// Creates a new `I18nManager` instance with the given catalog and starting language.
    #[must_use]
    pub fn new(catalog: StringCatalog, initial_language: Language) -> Self {
        Self {
            current_language: RwLock::new(initial_language),
            catalog: RwLock::new(catalog),
        }
    }

    /// Sets the active language for runtime translation.
    pub fn set_language(&self, lang: Language) {
        if let Ok(mut current) = self.current_language.write() {
            *current = lang;
        }
    }

    /// Returns the currently active language.
    #[must_use]
    pub fn language(&self) -> Language {
        self.current_language
            .read()
            .map(|l| *l)
            .unwrap_or(Language::Ko)
    }

    /// Replaces or updates the active translation catalog.
    pub fn set_catalog(&self, catalog: StringCatalog) {
        if let Ok(mut cat) = self.catalog.write() {
            *cat = catalog;
        }
    }

    /// Merges an additional catalog into the existing one.
    pub fn merge_catalog(&self, other: StringCatalog) {
        if let Ok(mut cat) = self.catalog.write() {
            cat.merge(other);
        }
    }

    /// Translates a key using the active language with automatic fallback.
    /// If no translation exists in the catalog, returns the key itself.
    #[must_use]
    pub fn translate(&self, key: &str) -> String {
        let lang = self.language();
        if let Ok(cat) = self.catalog.read() {
            if let Some(val) = cat.get(key, lang) {
                return val.to_string();
            }
        }
        key.to_string()
    }

    /// Translates a key and substitutes named placeholders (e.g. `{name}`, `{count}`).
    #[must_use]
    pub fn translate_with_named_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut template = self.translate(key);
        for &(param, val) in args {
            let needle = format!("{{{param}}}");
            template = template.replace(&needle, val);
        }
        template
    }

    /// Translates a key and substitutes positional placeholders (e.g. `{0}`, `{1}`).
    #[must_use]
    pub fn translate_with_positional_args(&self, key: &str, args: &[&str]) -> String {
        let mut template = self.translate(key);
        for (idx, val) in args.iter().enumerate() {
            let needle = format!("{{{idx}}}");
            template = template.replace(&needle, val);
        }
        template
    }
}

static GLOBAL_MANAGER: OnceLock<I18nManager> = OnceLock::new();

/// Returns a reference to the global `I18nManager` singleton.
///
/// Automatically initializes from the embedded `Localizable.xcstrings` on first access.
#[must_use]
pub fn global() -> &'static I18nManager {
    GLOBAL_MANAGER.get_or_init(|| {
        let catalog =
            StringCatalog::from_json_str(DEFAULT_LOCALIZABLE_XCSTRINGS).unwrap_or_else(|e| {
                eprintln!("[wz-i18n] Warning: Failed to parse embedded Localizable.xcstrings: {e}");
                StringCatalog::default()
            });
        I18nManager::new(catalog, Language::Ko)
    })
}

/// Sets the global active translation language.
pub fn set_language(lang: Language) {
    global().set_language(lang);
}

/// Returns the global active language.
#[must_use]
pub fn current_language() -> Language {
    global().language()
}

/// Translates a key using the global manager.
#[must_use]
pub fn translate(key: &str) -> String {
    global().translate(key)
}

/// Translates a key with named arguments using the global manager.
#[must_use]
pub fn translate_with_named_args(key: &str, args: &[(&str, &str)]) -> String {
    global().translate_with_named_args(key, args)
}

/// Translates a key with positional arguments using the global manager.
#[must_use]
pub fn translate_with_positional_args(key: &str, args: &[&str]) -> String {
    global().translate_with_positional_args(key, args)
}
