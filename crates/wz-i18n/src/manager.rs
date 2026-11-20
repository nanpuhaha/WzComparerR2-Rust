//! Runtime I18n Manager providing dynamic language switching, variable substitutions,
//! and thread-safe global access.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use crate::catalog::StringCatalog;
use crate::language::{Language, LocaleInfo};

/// Embedded default Apple String Catalog (.xcstrings) bundled directly into the binary.
pub const DEFAULT_LOCALIZABLE_XCSTRINGS: &str = include_str!("../locales/Localizable.xcstrings");

/// Thread-safe internationalization manager.
pub struct I18nManager {
    current_locale: RwLock<String>,
    catalog: RwLock<StringCatalog>,
    registered_locales: RwLock<HashMap<String, LocaleInfo>>,
}

impl I18nManager {
    /// Creates a new `I18nManager` instance with the given catalog and starting language.
    #[must_use]
    pub fn new(catalog: StringCatalog, initial_language: Language) -> Self {
        let mut locales = HashMap::new();
        for lang in Language::ALL {
            locales.insert(lang.code().to_string(), lang.to_locale_info());
        }

        Self {
            current_locale: RwLock::new(initial_language.code().to_string()),
            catalog: RwLock::new(catalog),
            registered_locales: RwLock::new(locales),
        }
    }

    /// Sets the active language code for runtime translation.
    pub fn set_locale(&self, code: &str) {
        if let Ok(mut current) = self.current_locale.write() {
            *current = code.to_string();
        }
    }

    /// Returns the currently active language code.
    #[must_use]
    pub fn locale(&self) -> String {
        self.current_locale
            .read()
            .map(|l| l.clone())
            .unwrap_or_else(|_| "ko".to_string())
    }

    /// Sets the active language using the static `Language` enum.
    pub fn set_language(&self, lang: Language) {
        self.set_locale(lang.code());
    }

    /// Returns the currently active language enum if standard, or `None` if a dynamic locale.
    #[must_use]
    pub fn language(&self) -> Language {
        Language::from_code(&self.locale()).unwrap_or(Language::Ko)
    }

    /// Registers a new locale metadata (e.g. for dynamic language extensions).
    pub fn register_locale(&self, info: LocaleInfo) {
        if let Ok(mut map) = self.registered_locales.write() {
            map.insert(info.code.clone(), info);
        }
    }

    /// Returns a list of all currently registered locale metadata objects.
    #[must_use]
    pub fn available_locales(&self) -> Vec<LocaleInfo> {
        let mut list: Vec<LocaleInfo> = self
            .registered_locales
            .read()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default();
        list.sort_by(|a, b| a.code.cmp(&b.code));
        list
    }

    /// Loads and merges a simple key-value dictionary JSON for a language code.
    ///
    /// If the locale is not yet registered, automatically registers a default metadata entry.
    pub fn load_locale_json(
        &self,
        lang_code: &str,
        json_str: &str,
        display_name: Option<&str>,
        flag: Option<&str>,
    ) -> Result<usize, serde_json::Error> {
        // Ensure locale is registered
        let name = display_name.unwrap_or(lang_code);
        let flag_icon = flag.unwrap_or("🌐");
        self.register_locale(LocaleInfo::new(lang_code, name, flag_icon));

        if let Ok(mut cat) = self.catalog.write() {
            cat.load_simple_json(lang_code, json_str)
        } else {
            Ok(0)
        }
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
        let code = self.locale();
        if let Ok(cat) = self.catalog.read() {
            if let Some(val) = cat.get_by_code(key, &code) {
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

/// Sets the global active translation language code (supports any custom locale).
pub fn set_locale(code: &str) {
    global().set_locale(code);
}

/// Returns the global active language code.
#[must_use]
pub fn current_locale() -> String {
    global().locale()
}

/// Registers a new locale globally.
pub fn register_locale(info: LocaleInfo) {
    global().register_locale(info);
}

/// Returns all currently registered locales.
#[must_use]
pub fn available_locales() -> Vec<LocaleInfo> {
    global().available_locales()
}

/// Loads and merges a simple key-value dictionary JSON globally.
pub fn load_locale_json(
    lang_code: &str,
    json_str: &str,
    display_name: Option<&str>,
    flag: Option<&str>,
) -> Result<usize, serde_json::Error> {
    global().load_locale_json(lang_code, json_str, display_name, flag)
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
