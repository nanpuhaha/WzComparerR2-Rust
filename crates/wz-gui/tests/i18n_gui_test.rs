//! Headless integration tests for GUI i18n localization and runtime language switching.

use std::collections::HashMap;
use std::sync::Mutex;
use wz_i18n::{current_language, set_language, t, Language};

static TEST_LOCK: Mutex<()> = Mutex::new(());

/// A simple in-memory mock storage implementing `eframe::Storage`.
#[derive(Default)]
struct MockStorage {
    map: HashMap<String, String>,
}

impl eframe::Storage for MockStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.map.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.map.insert(key.to_string(), value);
    }

    fn flush(&mut self) {}
}

#[test]
fn test_gui_language_switching_runtime() {
    let _guard = TEST_LOCK.lock().unwrap();

    // 1. Initial Korean state
    set_language(Language::Ko);
    assert_eq!(current_language(), Language::Ko);
    assert_eq!(t!("tab.explorer"), "📂 WZ 탐색기");
    assert_eq!(t!("tab.diff"), "⚖️ Diff 비교기");
    assert_eq!(t!("action.open_wz"), "WZ 파일 열기...");

    // 2. Switch to English
    set_language(Language::En);
    assert_eq!(current_language(), Language::En);
    assert_eq!(t!("tab.explorer"), "📂 WZ Explorer");
    assert_eq!(t!("tab.diff"), "⚖️ Diff Comparator");
    assert_eq!(t!("action.open_wz"), "Open WZ File...");

    // 3. Switch to Simplified Chinese
    set_language(Language::ZhHans);
    assert_eq!(current_language(), Language::ZhHans);
    assert_eq!(t!("tab.explorer"), "📂 WZ 浏览器");
    assert_eq!(t!("tab.diff"), "⚖️ Diff 对比器");
    assert_eq!(t!("action.open_wz"), "打开 WZ 文件...");

    // 4. Switch to Traditional Chinese
    set_language(Language::ZhHant);
    assert_eq!(current_language(), Language::ZhHant);
    assert_eq!(t!("tab.explorer"), "📂 WZ 瀏覽器");
    assert_eq!(t!("tab.diff"), "⚖️ Diff 比較器");
    assert_eq!(t!("action.open_wz"), "開啟 WZ 檔案...");

    // 5. Switch to Japanese
    set_language(Language::Ja);
    assert_eq!(current_language(), Language::Ja);
    assert_eq!(t!("tab.explorer"), "📂 WZ エクスプローラー");
    assert_eq!(t!("tab.diff"), "⚖️ Diff 比較");
    assert_eq!(t!("action.open_wz"), "WZファイルを開く...");

    // Reset back to Korean
    set_language(Language::Ko);
}

#[test]
fn test_gui_language_persistence_with_mock_storage() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut storage = MockStorage::default();

    // Set to Japanese and save via mock storage
    set_language(Language::Ja);
    assert_eq!(current_language(), Language::Ja);

    // Save language to storage
    eframe::set_value(&mut storage, "app_language", &current_language());

    // Switch to English in runtime
    set_language(Language::En);
    assert_eq!(current_language(), Language::En);

    // Restore from storage
    let restored: Option<Language> = eframe::get_value(&storage, "app_language");
    assert_eq!(restored, Some(Language::Ja));

    if let Some(lang) = restored {
        set_language(lang);
    }
    assert_eq!(current_language(), Language::Ja);
    assert_eq!(t!("tab.explorer"), "📂 WZ エクスプローラー");

    // Reset back to Korean
    set_language(Language::Ko);
}
