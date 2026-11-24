//! Comprehensive unit and integration test suite for `wz-i18n`.

use std::sync::Mutex;
use std::thread;

use wz_i18n::{
    current_language, set_language, t, I18nManager, Language, StringCatalog,
    DEFAULT_LOCALIZABLE_XCSTRINGS,
};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_test() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn test_embedded_catalog_integrity() {
    let catalog =
        StringCatalog::from_json_str(DEFAULT_LOCALIZABLE_XCSTRINGS).expect("parse embedded json");
    assert_eq!(catalog.source_language(), Language::Ko);
    assert!(catalog.key_count() >= 50);

    // Verify critical keys have translations in all 5 languages
    let test_keys = [
        "tab.explorer",
        "tab.diff",
        "tab.charasim",
        "common.ok",
        "common.cancel",
        "action.open_wz",
        "action.dump",
        "diff.added",
        "status.ready",
    ];

    for key in test_keys {
        for lang in Language::ALL {
            let val = catalog.get(key, lang);
            assert!(
                val.is_some(),
                "Key '{key}' must have translation for lang {lang:?}"
            );
            assert!(
                !val.unwrap().is_empty(),
                "Key '{key}' translation for lang {lang:?} must not be empty"
            );
        }
    }
}

#[test]
fn test_language_switch_and_translations() {
    let _guard = lock_test();

    // Test Korean (Default)
    set_language(Language::Ko);
    assert_eq!(current_language(), Language::Ko);
    assert_eq!(t!("common.ok"), "확인");
    assert_eq!(t!("tab.explorer"), "📂 WZ 탐색기");

    // Test English
    set_language(Language::En);
    assert_eq!(current_language(), Language::En);
    assert_eq!(t!("common.ok"), "OK");
    assert_eq!(t!("tab.explorer"), "📂 WZ Explorer");

    // Test Simplified Chinese
    set_language(Language::ZhHans);
    assert_eq!(current_language(), Language::ZhHans);
    assert_eq!(t!("common.ok"), "确定");
    assert_eq!(t!("tab.explorer"), "📂 WZ 浏览器");

    // Test Traditional Chinese
    set_language(Language::ZhHant);
    assert_eq!(current_language(), Language::ZhHant);
    assert_eq!(t!("common.ok"), "確定");
    assert_eq!(t!("tab.explorer"), "📂 WZ 瀏覽器");

    // Test Japanese
    set_language(Language::Ja);
    assert_eq!(current_language(), Language::Ja);
    assert_eq!(t!("common.ok"), "OK");
    assert_eq!(t!("tab.explorer"), "📂 WZ エクスプローラー");

    // Restore Korean
    set_language(Language::Ko);
}

#[test]
fn test_fallback_behavior() {
    let custom_json = r#"{
  "sourceLanguage": "ko",
  "version": "1.0",
  "strings": {
    "only_ko": {
      "localizations": {
        "ko": { "stringUnit": { "state": "translated", "value": "오직 한국어" } }
      }
    },
    "ko_and_en": {
      "localizations": {
        "ko": { "stringUnit": { "state": "translated", "value": "한국어 값" } },
        "en": { "stringUnit": { "state": "translated", "value": "English Value" } }
      }
    }
  }
}"#;

    let catalog = StringCatalog::from_json_str(custom_json).expect("parse custom");
    let manager = I18nManager::new(catalog, Language::Ja);

    // Ja has no entry for "only_ko", falls back to source language Ko
    assert_eq!(manager.translate("only_ko"), "오직 한국어");

    // Ja has no entry for "ko_and_en", falls back to source language Ko
    assert_eq!(manager.translate("ko_and_en"), "한국어 값");

    // Completely unknown key returns the key itself
    assert_eq!(
        manager.translate("completely.unknown.key"),
        "completely.unknown.key"
    );
}

#[test]
fn test_variable_interpolation() {
    let _guard = lock_test();

    set_language(Language::Ko);
    let msg_ko = t!("dump.progress", current = 10, total = 100, file = "Item.wz");
    assert_eq!(msg_ko, "덤프 중 10/100 - Item.wz");

    set_language(Language::En);
    let msg_en = t!("dump.progress", current = 10, total = 100, file = "Item.wz");
    assert_eq!(msg_en, "Dumping 10/100 - Item.wz");

    set_language(Language::ZhHans);
    let msg_zh = t!("dump.progress", current = 10, total = 100, file = "Item.wz");
    assert_eq!(msg_zh, "正在导出 10/100 - Item.wz");

    // Positional interpolation test
    let custom_json = r#"{
  "sourceLanguage": "ko",
  "version": "1.0",
  "strings": {
    "pos_test": {
      "localizations": {
        "ko": { "stringUnit": { "state": "translated", "value": "{0} 더하기 {1}" } },
        "en": { "stringUnit": { "state": "translated", "value": "{0} plus {1}" } }
      }
    }
  }
}"#;
    let catalog = StringCatalog::from_json_str(custom_json).expect("parse");
    let manager = I18nManager::new(catalog, Language::En);
    let res = manager.translate_with_positional_args("pos_test", &["One", "Two"]);
    assert_eq!(res, "One plus Two");

    set_language(Language::Ko);
}

#[test]
fn test_multithreaded_concurrency() {
    let _guard = lock_test();

    let mut handles = vec![];
    for i in 0..16 {
        let handle = thread::spawn(move || {
            let lang = Language::ALL[i % Language::ALL.len()];
            set_language(lang);
            let _ = t!("tab.explorer");
            let _ = t!("dump.progress", current = i, total = 100, file = "Mob.wz");
            let cur = current_language();
            assert!(Language::ALL.contains(&cur));
        });
        handles.push(handle);
    }

    for h in handles {
        h.join().expect("thread panicked");
    }

    set_language(Language::Ko);
}

#[test]
fn test_catalog_merge() {
    let mut base = StringCatalog::new(Language::Ko);
    let extra_json = r#"{
  "sourceLanguage": "ko",
  "version": "1.0",
  "strings": {
    "custom.plugin_key": {
      "localizations": {
        "ko": { "stringUnit": { "state": "translated", "value": "플러그인 기능" } },
        "en": { "stringUnit": { "state": "translated", "value": "Plugin Feature" } }
      }
    }
  }
}"#;
    let extra = StringCatalog::from_json_str(extra_json).expect("parse extra");
    base.merge(extra);

    assert_eq!(
        base.get("custom.plugin_key", Language::Ko),
        Some("플러그인 기능")
    );
    assert_eq!(
        base.get("custom.plugin_key", Language::En),
        Some("Plugin Feature")
    );
}

#[test]
fn test_dynamic_language_plug_and_play() {
    let _guard = lock_test();

    // 1. Initially verify Spanish ("es") does not exist and falls back to source/English
    wz_i18n::set_locale("es");
    assert_eq!(wz_i18n::current_locale(), "es");
    // "common.ok" should fallback to Korean ("확인")
    assert_eq!(t!("common.ok"), "확인");

    // 2. Drop in a simple Spanish dictionary JSON (no xcstrings boilerplate)
    let spanish_json = r#"{
      "common.ok": "Aceptar",
      "common.cancel": "Cancelar",
      "tab.explorer": "📂 Explorador WZ",
      "custom.spanish_only": "Solo en español"
    }"#;

    let count = wz_i18n::load_locale_json("es", spanish_json, Some("Español"), Some("🇪🇸"))
        .expect("load spanish json");
    assert_eq!(count, 4);

    // 3. Verify immediate real-time translation with t! macro
    assert_eq!(t!("common.ok"), "Aceptar");
    assert_eq!(t!("common.cancel"), "Cancelar");
    assert_eq!(t!("tab.explorer"), "📂 Explorador WZ");
    assert_eq!(t!("custom.spanish_only"), "Solo en español");

    // 4. Verify un-translated keys still safely fallback to Korean
    assert_eq!(t!("action.dump"), "덤프...");

    // 5. Verify dynamic locale appears in available_locales()
    let locales = wz_i18n::available_locales();
    assert!(
        locales
            .iter()
            .any(|l| l.code == "es" && l.name == "Español" && l.flag == "🇪🇸"),
        "Dynamic locale 'es' must be registered and visible in available_locales()"
    );

    // Reset to Korean
    wz_i18n::set_language(Language::Ko);
}

#[test]
fn test_corrupted_locale_json_resilience() {
    let _guard = lock_test();

    // Malformed JSON should return an Err without corrupting existing catalog
    let broken_json = r#"{ "broken_key": "unclosed string... "#;
    let res = wz_i18n::load_locale_json("broken", broken_json, None, None);
    assert!(res.is_err(), "Must return Err for malformed JSON syntax");

    // Existing translations must remain 100% intact
    wz_i18n::set_language(Language::Ko);
    assert_eq!(t!("common.ok"), "확인");
}

#[test]
fn test_multithreaded_high_concurrency_stress() {
    let _guard = lock_test();

    let mut handles = Vec::new();
    for thread_idx in 0..8 {
        handles.push(thread::spawn(move || {
            let languages = [
                Language::Ko,
                Language::En,
                Language::ZhHans,
                Language::ZhHant,
                Language::Ja,
            ];

            for iter in 0..1000 {
                let lang = languages[(thread_idx + iter) % languages.len()];
                wz_i18n::set_language(lang);

                // Concurrently read and format strings
                let ok_str = t!("common.ok");
                assert!(
                    ok_str == "확인" || ok_str == "OK" || ok_str == "确定" || ok_str == "確定",
                    "Unexpected translation value under race conditions: {ok_str}"
                );

                let formatted = t!("dump.progress", current = 42, total = 100, file = "Item.wz");
                assert!(formatted.contains("42"));
            }
        }));
    }

    for h in handles {
        h.join().expect("thread join must not panic or deadlock");
    }

    wz_i18n::set_language(Language::Ko);
}
