//! Comprehensive unit and integration test suite for `wz-i18n`.

use std::sync::Mutex;
use std::thread;

use wz_i18n::{
    current_language, set_language, t, I18nManager, Language, StringCatalog,
    DEFAULT_LOCALIZABLE_XCSTRINGS,
};

static TEST_LOCK: Mutex<()> = Mutex::new(());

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
    let _guard = TEST_LOCK.lock().unwrap();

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
    let _guard = TEST_LOCK.lock().unwrap();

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
    let _guard = TEST_LOCK.lock().unwrap();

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
