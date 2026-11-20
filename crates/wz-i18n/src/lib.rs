//! # wz-i18n
//!
//! Pure-Rust internationalization (i18n) and localization engine conforming to
//! Apple's String Catalog (`.xcstrings`) specification.
//!
//! Provides:
//! - Multi-language support: Korean (`ko`), English (`en`), Simplified Chinese (`zh-Hans`),
//!   Traditional Chinese (`zh-Hant`), and Japanese (`ja`).
//! - Complete decoupling from GUI and OS-specific APIs (100% headless, server, CLI, and WASM ready).
//! - Zero external runtime file dependency via compile-time embedded `Localizable.xcstrings`.
//! - Thread-safe runtime dynamic language switching.
//! - Multi-tier fallback (Target -> Source (`ko`) -> English (`en`) -> Key).
//! - Convenient `t!` macro supporting both named (`{var}`) and positional (`{0}`) substitutions.

pub mod catalog;
pub mod language;
pub mod macros;
pub mod manager;

pub use catalog::{CatalogError, Localization, StringCatalog, StringEntry, StringUnit, XcStrings};
pub use language::{Language, LanguageParseError};
pub use manager::{
    current_language, global, set_language, translate, translate_with_named_args,
    translate_with_positional_args, I18nManager, DEFAULT_LOCALIZABLE_XCSTRINGS,
};
