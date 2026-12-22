//! 스켈레톤 데이터의 Spine 버전 읽기(원본 `SpineLoader.ReadSpineVersionFromJson`·
//! `ReadSpineVersionFromBinary`).

/// 스켈레톤 데이터 형식.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkelFormat {
    /// `*.json` 문자열 노드.
    Json,
    /// `*.skel` 또는 이름만 있는 바이너리(사운드·RawData 노드).
    Binary,
}

impl SkelFormat {
    /// `json` 또는 `binary`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Binary => "binary",
        }
    }
}

/// 원본 `SpineVersion`: 주 버전만 본다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpineVersion {
    /// 2.x (원본 `Spine.V2`).
    V2,
    /// 4.x (원본 `Spine`).
    V4,
    /// 원본도 지원하지 않는 주 버전.
    Other(u32),
}

impl SpineVersion {
    /// 버전 문자열(`4.2.18`)의 주 버전으로 고른다.
    #[must_use]
    pub fn from_version(version: &str) -> Option<Self> {
        Some(match major_version(version)? {
            2 => Self::V2,
            4 => Self::V4,
            other => Self::Other(other),
        })
    }
}

/// `2.1.27` → 2. 숫자와 점으로만 된 문자열이 아니면 `None`(원본 `Version.TryParse`).
#[must_use]
pub fn major_version(version: &str) -> Option<u32> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    // 원본 `System.Version` 은 두 조각 이상, 네 조각 이하를 받는다.
    let rest: Vec<&str> = parts.collect();
    if rest.is_empty() || rest.len() > 3 {
        return None;
    }
    if rest
        .iter()
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    {
        Some(major)
    } else {
        None
    }
}

/// `{ "skeleton": { "spine": "2.1.27" } }` 의 버전.
#[must_use]
pub fn read_version_json(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let version = value.get("skeleton")?.get("spine")?.as_str()?;
    major_version(version)?;
    Some(version.to_owned())
}

/// 바이너리 스켈레톤 머리의 버전.
///
/// * 4.x: 해시 8바이트, 그다음 문자열(버전).
/// * 2.x·3.x: 문자열(해시), 그다음 문자열(버전).
///
/// 문자열은 가변 길이 정수(7비트씩, 작은 쪽부터) `n` 다음 `n - 1` 바이트 UTF-8 이다(0 은 null).
#[must_use]
pub fn read_version_binary(bytes: &[u8]) -> Option<String> {
    // 4.x 머리를 먼저 본다. 2.x 해시 문자열의 길이 바이트가 우연히 맞아도 버전 모양이어야 한다.
    if let Some(rest) = bytes.get(8..) {
        if let Some((version, _)) = read_string(rest) {
            if major_version(&version).is_some() {
                return Some(version);
            }
        }
    }
    let (_hash, used) = read_string(bytes)?;
    let (version, _) = read_string(bytes.get(used..)?)?;
    major_version(&version)?;
    Some(version)
}

/// 문자열 하나와 쓴 바이트 수. null 이나 깨진 길이면 `None`.
fn read_string(bytes: &[u8]) -> Option<(String, usize)> {
    let (count, used) = read_varint(bytes)?;
    if count == 0 {
        return None;
    }
    let len = usize::try_from(count - 1).ok()?;
    let end = used.checked_add(len)?;
    let text = std::str::from_utf8(bytes.get(used..end)?).ok()?;
    Some((text.to_owned(), end))
}

/// 가변 길이 정수(최대 5바이트)와 쓴 바이트 수.
fn read_varint(bytes: &[u8]) -> Option<(u32, usize)> {
    let mut value = 0u32;
    for (i, &b) in bytes.iter().take(5).enumerate() {
        value |= u32::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string(text: &str) -> Vec<u8> {
        let mut out = vec![u8::try_from(text.len() + 1).unwrap_or(0)];
        out.extend_from_slice(text.as_bytes());
        out
    }

    #[test]
    fn json_version() {
        let json = r#"{"skeleton":{"hash":"x","spine":"2.1.27"},"bones":[]}"#;
        assert_eq!(read_version_json(json).as_deref(), Some("2.1.27"));
        assert_eq!(read_version_json(r#"{"skeleton":{"spine":"abc"}}"#), None);
        assert_eq!(read_version_json("not json"), None);
    }

    #[test]
    fn binary_v4_header() {
        let mut bytes = vec![1, 2, 3, 4, 5, 6, 7, 8];
        bytes.extend(string("4.2.18"));
        bytes.extend([9, 9, 9]);
        assert_eq!(read_version_binary(&bytes).as_deref(), Some("4.2.18"));
    }

    #[test]
    fn binary_v2_header() {
        let mut bytes = string("AbCdEfGhIjKlMnOpQrStUvWxYz0");
        bytes.extend(string("2.1.27"));
        assert_eq!(read_version_binary(&bytes).as_deref(), Some("2.1.27"));
        assert_eq!(read_version_binary(&[0, 0, 0]), None);
        assert_eq!(read_version_binary(&[]), None);
    }

    #[test]
    fn versions_map_like_the_original() {
        assert_eq!(SpineVersion::from_version("2.1.27"), Some(SpineVersion::V2));
        assert_eq!(SpineVersion::from_version("4.1.0"), Some(SpineVersion::V4));
        assert_eq!(
            SpineVersion::from_version("3.8.99"),
            Some(SpineVersion::Other(3))
        );
        assert_eq!(SpineVersion::from_version("4"), None);
        assert_eq!(major_version("4.2.x"), None);
    }

    #[test]
    fn long_varint() {
        assert_eq!(read_varint(&[0x80, 0x01]), Some((128, 2)));
        assert_eq!(read_varint(&[0x80; 6]), None);
    }
}
