//! `archive.*` — WZ 파일 자체에 대한 정보.

use serde::{Deserialize, Serialize};

use crate::{AppError, Cost, Effect, Engine, Needs, OpContext, OpMeta, Operation, Surfaces};

/// `archive.detect` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DetectInput {
    /// WZ 파일 경로.
    pub path: String,
}

/// 헤더에서 읽은 컨테이너 정보.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Header {
    /// 컨테이너 프로파일(`PKG1`, `PKG2_32B_HEADER` …).
    pub profile: String,
    /// 헤더 길이.
    pub header_size: u32,
    /// 디렉터리 블록 시작 위치(원본 `Wz_Header.DirStartPosition`).
    pub dir_start_position: i64,
    /// 능력치 비트(원본 `Wz_Capabilities`).
    pub capabilities: u32,
    /// PKG2 `hash1`(16진수).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash1: Option<String>,
    /// PKG2 `hash2`(16진수).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash2: Option<String>,
}

/// 확정된 클라이언트 버전 정보.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Version {
    /// 클라이언트 버전(KMST).
    pub wz_version: u32,
    /// `hashVersion`(16진수).
    pub hash_version: String,
    /// 루트 블록 엔트리 수.
    pub root_entry_count: i32,
    /// 이 프로파일을 고른 이유.
    pub reason: String,
}

impl Version {
    fn of(d: &wz_core::detect_version::Detection) -> Self {
        Self {
            wz_version: d.profile.wz_version,
            hash_version: format!("{:#018x}", d.hash_version),
            root_entry_count: d.root_entry_count,
            reason: d.reason.clone(),
        }
    }
}

/// `archive.detect` 출력.
// CLI 가 데몬 응답을 다시 읽으므로 역직렬화도 한다(#234).
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DetectOutput {
    /// 파일 크기(바이트).
    pub file_size: u64,
    /// 헤더 정보. 알아보지 못하면 없고 `header_error` 가 있다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<Header>,
    /// 헤더를 알아보지 못한 이유(감지기 메시지 그대로).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_error: Option<String>,
    /// 버전 감지 결과. 헤더는 읽었지만 버전을 못 정하면 없고 `version_error` 가 있다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<Version>,
    /// 버전 감지 실패 이유.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_error: Option<String>,
}

/// `archive.detect`: 컨테이너 프로파일과 클라이언트 버전 감지.
#[derive(Debug)]
pub struct ArchiveDetect;

impl Operation for ArchiveDetect {
    const NAME: &'static str = "archive.detect";
    const FILESYSTEM_FIELDS: &'static [&'static str] = &["path"];
    type Input = DetectInput;
    type Output = DetectOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "WZ 파일의 컨테이너 프로파일·헤더·클라이언트 버전(hashVersion) 감지",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(engine: &Engine, input: DetectInput, cx: &OpContext) -> Result<DetectOutput, AppError> {
        detect_file(engine, std::path::Path::new(&input.path), cx)
    }
}

/// `archive.detect` 와 `wz detect` 가 함께 쓰는 감지. 경로를 문자열로 바꾸지 않고 그대로 연다.
///
/// # Errors
///
/// 파일을 열지 못하면, 또는 취소되면 [`AppError`]. 헤더를 알아보지 못한 것은 오류가 아니라
/// [`DetectOutput::header_error`] 다.
pub fn detect_file(
    engine: &Engine,
    path: &std::path::Path,
    cx: &OpContext,
) -> Result<DetectOutput, AppError> {
    let source = wz_pool::open_file(path).map_err(AppError::from)?;
    let file_size = source.len().map_err(AppError::from)?;
    let detected = match wz_core::detect::detect(source.as_ref()) {
        Ok(detected) => detected,
        Err(err) => {
            return Ok(DetectOutput {
                file_size,
                header: None,
                header_error: Some(err.to_string()),
                version: None,
                version_error: None,
            })
        }
    };
    cx.check_cancelled()?;
    // 오프셋 계산이 아니라 헤더 해석이다(원본 `Wz_File.cs:210,219`).
    let dir_start_position = if detected.profile.starts_with("PKG1") {
        i64::from(detected.header_len)
            + if detected.capabilities.encver_missing {
                0
            } else {
                2
            }
    } else if detected.capabilities.pkg2_random_header || detected.capabilities.pkg2_random_header64
    {
        i64::from(detected.header_len)
    } else {
        i64::from(detected.header_len) + 8
    };
    let header = Header {
        profile: detected.profile.clone(),
        header_size: detected.header_len,
        dir_start_position,
        capabilities: detected.capabilities.bits(),
        hash1: detected.hash1.map(|h| format!("{h:#018x}")),
        hash2: detected.hash2.map(|h| format!("{h:#018x}")),
    };
    let (version, version_error) = match engine.archive(path, 0) {
        Ok(archive) => (Some(Version::of(archive.detection())), None),
        Err(err) => (None, Some(err.message)),
    };
    // 아카이브 열기(버전 판별)는 중간에 멈출 수 없다. 끝난 뒤 취소됐으면 결과를 버린다.
    cx.check_cancelled()?;
    Ok(DetectOutput {
        file_size,
        header: Some(header),
        header_error: None,
        version,
        version_error,
    })
}

/// 디렉터리 블록 엔트리 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryType {
    /// 하위 디렉터리.
    Dir,
    /// 이미지.
    Image,
    /// 이름을 다른 위치에서 빌리는 이미지(`IMAGE_NAMED_BY_REF`).
    ImageRef,
}

/// 디렉터리 블록 엔트리 하나(원본 값 그대로).
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TreeEntry {
    /// 종류.
    #[serde(rename = "type")]
    pub kind: EntryType,
    /// 이름(풀지 못하면 빈 문자열).
    pub name: String,
    /// 파일 안 위치. 풀지 못하면 없다.
    pub offset: Option<u64>,
    /// 데이터 길이.
    pub len: i32,
    /// 체크섬 필드(`cs32`).
    pub cs32: i32,
}

/// `archive.tree` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreeInput {
    /// WZ 파일 경로.
    pub path: String,
    /// `hashVersion` 을 강제한다. 0 이면 자동 검출.
    #[serde(default)]
    pub hash_version: u64,
    /// 루트 블록만 읽는다.
    #[serde(default)]
    pub shallow: bool,
    /// 이 읽기에 쓴 버전(`hash_version` 으로 강제한 값 포함)과 헤더 길이도 돌려준다.
    #[serde(default)]
    pub with_version: bool,
}

/// `archive.tree` 출력(`with_version` 이 없으면 `wz tree --json` 과 같다).
// CLI 가 데몬 응답을 다시 읽으므로 역직렬화도 한다(#234).
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TreeOutput {
    /// 루트 블록.
    pub root: Vec<TreeEntry>,
    /// 하위 디렉터리 블록들(파일에 나오는 순서).
    pub subdirs: Vec<Vec<TreeEntry>>,
    /// `with_version` 을 줬을 때 이 읽기에 쓴 버전.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<Version>,
    /// `with_version` 을 줬을 때 헤더 길이.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_size: Option<u32>,
}

/// `archive.tree`: 디렉터리 블록 원본(오프셋·길이·체크섬).
#[derive(Debug)]
pub struct ArchiveTree;

impl Operation for ArchiveTree {
    const NAME: &'static str = "archive.tree";
    const FILESYSTEM_FIELDS: &'static [&'static str] = &["path"];
    type Input = TreeInput;
    type Output = TreeOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "WZ 파일의 디렉터리 블록 원본(엔트리 종류·이름·오프셋·길이·cs32). 이름으로 탐색하려면 node.list",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(engine: &Engine, input: TreeInput, cx: &OpContext) -> Result<TreeOutput, AppError> {
        tree_file(
            engine,
            std::path::Path::new(&input.path),
            input.hash_version,
            input.shallow,
            input.with_version,
            cx,
        )
    }
}

/// `archive.tree` 와 `wz tree` 가 함께 쓰는 디렉터리 블록 읽기.
///
/// # Errors
///
/// 파일을 열거나 디렉터리 블록을 읽지 못하면, 또는 취소되면 [`AppError`].
pub fn tree_file(
    engine: &Engine,
    path: &std::path::Path,
    hash_version: u64,
    shallow: bool,
    with_version: bool,
    cx: &OpContext,
) -> Result<TreeOutput, AppError> {
    use wz_core::dirtree::{node_type, DirBlock};

    if path.is_dir() {
        return Err(AppError::invalid_input(format!(
            "WZ 파일 경로여야 한다(폴더는 node.list): {}",
            path.display()
        )));
    }
    let archive = engine.archive(path, hash_version)?;
    let tree = archive
        .read_tree_with_mode(shallow)
        .map_err(AppError::from)?;
    cx.check_cancelled()?;
    let block = |b: &DirBlock| {
        b.entries
            .iter()
            .map(|e| TreeEntry {
                kind: match e.node_type {
                    node_type::DIRECTORY => EntryType::Dir,
                    node_type::IMAGE_NAMED_BY_REF => EntryType::ImageRef,
                    _ => EntryType::Image,
                },
                name: e.name.as_deref().unwrap_or("").to_owned(),
                offset: e.offset,
                len: e.data_len,
                cs32: e.cs32,
            })
            .collect()
    };
    let detection = with_version.then(|| archive.detection());
    Ok(TreeOutput {
        root: block(&tree.root),
        subdirs: tree.blocks.iter().map(block).collect(),
        version: detection.map(Version::of),
        header_size: detection.map(|d| d.detected.header_len),
    })
}
