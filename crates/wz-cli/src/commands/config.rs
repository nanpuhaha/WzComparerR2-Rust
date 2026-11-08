//! `wz config` — WzComparerR2 `Setting.config` 조회/설정.
//!
//! 원본 `ConfigManager` 는 `Application.StartupPath/Setting.config` 를 쓰지만
//! CLI 는 경로를 명시적으로 받는다. 파일이 없으면 기본값 문서를 만들어
//! (show/get/set 모두) 즉시 저장한다.
//!
//! 값 해석 규칙은 `wz-config` 크레이트가 원본 `System.Configuration` 동작을
//! 재현한다 — bool 은 대소문자 무시, enum 은 이름만, Color 는 이름/CSV/hex,
//! `int?` 는 빈 값이면 null.

use std::error::Error;
use std::path::Path;

use wz_config::{ConfigDocument, LoadOptions, PropValue};

pub fn cmd_config_show(file: &Path, json: bool, lenient: bool) -> Result<(), Box<dyn Error>> {
    let (doc, existed) = load_document(file, lenient)?;
    if !existed {
        doc.save(file)?;
        eprintln!("기본값 생성: {}", file.display());
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&doc.to_json())?);
    } else {
        print!("{}", render_human(&doc));
    }
    Ok(())
}

pub fn cmd_config_get(file: &Path, key: &str, lenient: bool) -> Result<(), Box<dyn Error>> {
    let (doc, existed) = load_document(file, lenient)?;
    if !existed {
        doc.save(file)?;
        eprintln!("기본값 생성: {}", file.display());
    }
    println!("{}", doc.get(key)?.display());
    Ok(())
}

pub fn cmd_config_set(
    file: &Path,
    key: &str,
    value: &str,
    lenient: bool,
) -> Result<(), Box<dyn Error>> {
    let (mut doc, existed) = load_document(file, lenient)?;
    if !existed {
        eprintln!("기본값 생성: {}", file.display());
    }
    doc.set(key, value)?;
    doc.save(file)?;
    println!("{} = {}", key, doc.get(key)?.display());
    Ok(())
}

fn load_document(file: &Path, lenient: bool) -> Result<(ConfigDocument, bool), Box<dyn Error>> {
    if file.exists() {
        let text = std::fs::read_to_string(file)?;
        let doc = ConfigDocument::parse_str(&text, LoadOptions { lenient })?;
        Ok((doc, true))
    } else {
        Ok((ConfigDocument::defaults(), false))
    }
}

/// 사람이 읽는 `[섹션]` + `항목 = 값` 형태.
///
/// 중첩 요소는 `skill.showID = true` 처럼 점으로 펼친다.
pub fn render_human(doc: &ConfigDocument) -> String {
    let mut out = String::new();
    for section in doc.sections() {
        out.push('[');
        out.push_str(section.schema.name);
        out.push_str("]\n");
        for prop in &section.props {
            match prop {
                PropValue::Item { schema, value } | PropValue::Attribute { schema, value } => {
                    out.push_str(schema.name);
                    out.push_str(" = ");
                    out.push_str(&value.display());
                    out.push('\n');
                }
                PropValue::Nested { schema, fields } => {
                    for field in fields {
                        out.push_str(schema.name);
                        out.push('.');
                        out.push_str(field.schema.name);
                        out.push_str(" = ");
                        out.push_str(&field.value.display());
                        out.push('\n');
                    }
                }
                PropValue::RecentDocuments(docs) => {
                    out.push_str("recentDocuments = ");
                    out.push_str(&serde_json::to_string(docs).unwrap_or_else(|_| "[]".into()));
                    out.push('\n');
                }
                PropValue::PatcherSettings(entries) => {
                    out.push_str("patcherSettings = ");
                    out.push_str(&serde_json::to_string(entries).unwrap_or_else(|_| "[]".into()));
                    out.push('\n');
                }
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("wz-config-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn human_render_lists_sections_and_nested_fields() {
        let text = render_human(&ConfigDocument::defaults());
        assert!(text.contains("[WcR2]"));
        assert!(text.contains("sortWzOnOpened = true"));
        assert!(text.contains("skill.showID = true"));
        assert!(text.contains("[WcR2.LuaConsole]"));
        assert!(text.contains("recentDocuments = []"));
    }

    #[test]
    fn missing_file_is_created_with_defaults() {
        let path = temp_file("create.config");
        cmd_config_set(&path, "WcR2.sortWzOnOpened", "false", false).unwrap();
        assert!(path.exists());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#"<sortWzOnOpened value="false" />"#));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn get_after_set_reads_the_stored_value() {
        let path = temp_file("setget.config");
        cmd_config_set(
            &path,
            "WcR2.CharaSim.skill.defaultLevel",
            "LevelMaxWithCO",
            false,
        )
        .unwrap();
        let (doc, existed) = load_document(&path, false).unwrap();
        assert!(existed);
        assert_eq!(
            doc.get("WcR2.CharaSim.skill.defaultLevel")
                .unwrap()
                .display(),
            "LevelMaxWithCO"
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn invalid_value_does_not_write_file() {
        let path = temp_file("invalid.config");
        let err = cmd_config_set(&path, "WcR2.CharaSim.skill.defaultLevel", "Nope", false);
        assert!(err.is_err());
        let _ = std::fs::remove_file(path);
    }
}
