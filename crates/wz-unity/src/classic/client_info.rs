//! 원본 `UnityClientInfo`: Unity 클라이언트의 이름·버전.
//!
//! 순서: `<Client>_Data/globalgamemanagers` 의 PlayerSettings, `<Client>_Data/app.info`,
//! `StreamingAssets/aa/settings.json` 의 Addressables `catalog_<version>.hash`.
//! 보여 주기만 하는 정보라 실패해도 오류를 내지 않고 빈칸으로 둔다.

use std::path::{Path, PathBuf};

use crate::serialized::SerializedFile;

const PLAYER_SETTINGS_CLASS_ID: i32 = 129;
const MAX_SCAN_STRING: usize = 512;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientInfo {
    /// PlayerSettings.companyName.
    pub company_name: Option<String>,
    /// PlayerSettings.productName.
    pub product_name: Option<String>,
    /// PlayerSettings.bundleVersion(또는 Addressables 카탈로그 이름의 버전).
    pub version: Option<String>,
    /// 찾은 `<Client>_Data` 폴더.
    pub data_folder: Option<PathBuf>,
}

impl ClientInfo {
    /// 원본 `DisplayName`: "이름 버전".
    pub fn display_name(&self) -> Option<String> {
        match (&self.product_name, &self.version) {
            (Some(p), Some(v)) if !p.is_empty() && !v.is_empty() => Some(format!("{p} {v}")),
            (Some(p), _) if !p.is_empty() => Some(p.clone()),
            (_, Some(v)) if !v.is_empty() => Some(v.clone()),
            _ => None,
        }
    }

    /// 원본 `Resolve`: 번들 폴더에서 위로 올라가며 정보를 모은다.
    pub fn resolve(bundle_directory: &Path) -> Self {
        let mut info = Self::default();
        let data_folder = find_data_folder(bundle_directory);
        if let Some(data) = &data_folder {
            info.apply_player_settings(&data.join("globalgamemanagers"));
            if info.product_name.as_deref().is_none_or(str::is_empty) {
                info.apply_app_info(&data.join("app.info"));
            }
        }
        if info.version.as_deref().is_none_or(str::is_empty) {
            // Addressables 카탈로그 파일 이름에 든 Application.version 은 추측이 아닌 값이다.
            info.version = read_addressables_version(bundle_directory);
        }
        if info.version.as_deref().is_none_or(str::is_empty) {
            if let Some(data) = &data_folder {
                if let Some(strings) = player_settings_strings(&data.join("globalgamemanagers")) {
                    info.version = best_version(&strings);
                }
            }
        }
        info.data_folder = data_folder;
        info
    }

    fn apply_player_settings(&mut self, path: &Path) {
        let Some(strings) = player_settings_strings(path) else {
            return;
        };
        // PlayerSettings 에서 처음 나오는 두 문자열이 companyName, productName 이다.
        match strings.as_slice() {
            [] => {}
            [only] => self.product_name = Some(only.clone()),
            [company, product, ..] => {
                self.company_name = Some(company.clone());
                self.product_name = Some(product.clone());
            }
        }
    }

    /// app.info: 첫 줄 회사, 둘째 줄 제품(UTF-8).
    fn apply_app_info(&mut self, path: &Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let mut lines = text.lines();
        if let Some(company) = lines.next() {
            self.company_name
                .get_or_insert_with(|| company.trim().to_string());
        }
        if let Some(product) = lines.next() {
            self.product_name
                .get_or_insert_with(|| product.trim().to_string());
        }
    }
}

fn has_client_files(dir: &Path) -> bool {
    dir.join("globalgamemanagers").is_file() || dir.join("app.info").is_file()
}

/// 원본 `FindDataFolder`: 번들 폴더에서 다섯 단계까지 위로 올라간다.
fn find_data_folder(bundle_directory: &Path) -> Option<PathBuf> {
    let mut current = Some(bundle_directory.to_path_buf());
    for _ in 0..5 {
        let dir = current?;
        if has_client_files(&dir) {
            return Some(dir);
        }
        current = dir.parent().map(Path::to_path_buf);
    }
    None
}

fn player_settings_strings(path: &Path) -> Option<Vec<String>> {
    let data = std::fs::read(path).ok()?;
    let file = SerializedFile::parse(&data).ok()?;
    let strings = file
        .objects_by_class(PLAYER_SETTINGS_CLASS_ID)
        .find_map(|obj| {
            let start = usize::try_from(file.data_offset.checked_add(obj.byte_start)?).ok()?;
            let end = start.checked_add(obj.byte_size as usize)?;
            (end <= data.len()).then(|| read_aligned_strings(&data[start..end]))
        })
        .filter(|s| !s.is_empty());
    strings
}

/// 원본 `ReadAlignedStrings`: 오브젝트 안 "u32 길이 + 내용 + 4 바이트 맞춤" 인쇄 가능 문자열 모두.
fn read_aligned_strings(object: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = 8;
    while pos + 5 <= object.len() {
        match try_read_string(object, pos) {
            Some((text, next)) if !text.is_empty() => {
                out.push(text);
                pos = next;
            }
            _ => pos += 1,
        }
    }
    out
}

fn try_read_string(data: &[u8], pos: usize) -> Option<(String, usize)> {
    let len_bytes = data.get(pos..pos + 4)?;
    let length = i32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]);
    let length = usize::try_from(length)
        .ok()
        .filter(|&l| l > 0 && l <= MAX_SCAN_STRING)?;
    let body = data.get(pos + 4..pos + 4 + length)?;
    if body
        .iter()
        .any(|&b| b < 0x20 && b != b'\r' && b != b'\n' && b != b'\t')
    {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?.to_string();
    Some((text, (pos + 4 + length + 3) & !3))
}

/// `^[0-9]+(\.[0-9]+)+$`.
fn is_version_text(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() >= 2
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// 원본 `ApplyVersionFromStrings`: bundleVersion 은 여러 판 문자열 가운데 마지막이라
/// 조각이 가장 많은(같으면 뒤의) 것을 고른다.
fn best_version(strings: &[String]) -> Option<String> {
    let segments = |s: &str| s.matches('.').count() + 1;
    let mut best: Option<&String> = None;
    for s in strings.iter().filter(|s| is_version_text(s)) {
        if best.is_none_or(|b| segments(s) >= segments(b)) {
            best = Some(s);
        }
    }
    best.cloned()
}

/// 원본 `ReadAddressablesVersion`: `catalog_<version>.hash`.
fn read_addressables_version(bundle_directory: &Path) -> Option<String> {
    let candidates = [
        bundle_directory.join("..").join("settings.json"),
        bundle_directory.join("settings.json"),
    ];
    let text = candidates
        .iter()
        .find(|p| p.is_file())
        .and_then(|p| std::fs::read_to_string(p).ok())?;
    catalog_version(&text)
}

/// `catalog_([0-9][0-9A-Za-z._-]*)\.hash` 의 첫 일치. 정규식처럼 허용 글자를 길게 잡은 뒤
/// `.hash` 가 뒤따르는 가장 긴 앞부분으로 되돌아간다.
fn catalog_version(text: &str) -> Option<String> {
    let allowed = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
    let mut rest = text;
    while let Some(i) = rest.find("catalog_") {
        let after = &rest[i + "catalog_".len()..];
        if after.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            let run = after.bytes().take_while(allowed).count();
            if let Some(end) = (1..=run).rev().find(|&e| after[e..].starts_with(".hash")) {
                return Some(after[..end].to_string());
            }
        }
        rest = after;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aligned(strings: &[&str]) -> Vec<u8> {
        let mut out = vec![0u8; 8];
        for s in strings {
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
            while !out.len().is_multiple_of(4) {
                out.push(0);
            }
            out.extend_from_slice(&[0, 0, 0, 0]);
        }
        out
    }

    #[test]
    fn strings_and_versions_are_scanned_like_the_original() {
        let strings =
            read_aligned_strings(&aligned(&["Nexon", "MapleStory Worlds", "1.0", "1.2.3"]));
        assert_eq!(strings, ["Nexon", "MapleStory Worlds", "1.0", "1.2.3"]);
        assert_eq!(best_version(&strings).as_deref(), Some("1.2.3"));
        assert_eq!(
            best_version(&["1.2".into(), "3.4".into()]).as_deref(),
            Some("3.4")
        );
        assert!(best_version(&["abc".into(), "1.".into(), "7".into()]).is_none());
    }

    #[test]
    fn catalog_hash_names_carry_the_version() {
        assert_eq!(
            catalog_version(r#"{"m_CatalogLocations":["x/catalog_1.2.3.hash"]}"#).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            catalog_version("catalog_abc.hash catalog_2024.10.01-a.hash").as_deref(),
            Some("2024.10.01-a")
        );
        assert!(catalog_version("catalog_.hash catalog_1.json").is_none());
    }

    #[test]
    fn resolve_reads_app_info_and_settings_and_tolerates_nothing() {
        let root = std::env::temp_dir().join(format!("wz-unity-client-{}", std::process::id()));
        let data = root.join("Maple_Data");
        let aa = data.join("StreamingAssets").join("aa");
        let bundles = aa.join("StandaloneWindows64");
        std::fs::create_dir_all(&bundles).unwrap();
        std::fs::write(data.join("app.info"), "Nexon\nMaple Classic\n").unwrap();
        std::fs::write(aa.join("settings.json"), r#"{"x":"catalog_0.9.1.hash"}"#).unwrap();
        // 번들 폴더에서 세 단계 위가 _Data.
        let info = ClientInfo::resolve(&bundles);
        assert_eq!(info.company_name.as_deref(), Some("Nexon"));
        assert_eq!(info.product_name.as_deref(), Some("Maple Classic"));
        assert_eq!(info.version.as_deref(), Some("0.9.1"));
        assert_eq!(info.display_name().as_deref(), Some("Maple Classic 0.9.1"));
        assert_eq!(info.data_folder.as_deref(), Some(data.as_path()));
        std::fs::remove_dir_all(&root).unwrap();
        let none = ClientInfo::resolve(Path::new("/definitely/not/here"));
        assert_eq!(none, ClientInfo::default());
        assert_eq!(none.display_name(), None);
    }
}
