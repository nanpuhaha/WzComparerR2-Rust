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
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Header {
    /// 컨테이너 프로파일(`PKG1`, `PKG2_32B_HEADER` …).
    pub profile: String,
    /// 헤더 길이.
    pub header_size: u32,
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
#[derive(Debug, Serialize, schemars::JsonSchema)]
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

/// `archive.detect` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct DetectOutput {
    /// 파일 크기(바이트).
    pub file_size: u64,
    /// 헤더 정보.
    pub header: Header,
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
        let path = std::path::Path::new(&input.path);
        let source = wz_pool::open_file(path).map_err(AppError::from)?;
        let file_size = source.len().map_err(AppError::from)?;
        let detected = wz_core::detect::detect(source.as_ref()).map_err(|err| {
            AppError::new(
                crate::ErrorCode::UnsupportedFormat,
                format!("헤더를 알아보지 못했다: {err}"),
            )
        })?;
        cx.check_cancelled()?;
        let header = Header {
            profile: detected.profile.clone(),
            header_size: detected.header_len,
            capabilities: detected.capabilities.bits(),
            hash1: detected.hash1.map(|h| format!("{h:#018x}")),
            hash2: detected.hash2.map(|h| format!("{h:#018x}")),
        };
        let (version, version_error) = match engine.archive(path, 0) {
            Ok(archive) => {
                let d = archive.detection();
                (
                    Some(Version {
                        wz_version: d.profile.wz_version,
                        hash_version: format!("{:#018x}", d.hash_version),
                        root_entry_count: d.root_entry_count,
                        reason: d.reason.clone(),
                    }),
                    None,
                )
            }
            Err(err) => (None, Some(err.message)),
        };
        // 아카이브 열기(버전 판별)는 중간에 멈출 수 없다. 끝난 뒤 취소됐으면 결과를 버린다.
        cx.check_cancelled()?;
        Ok(DetectOutput {
            file_size,
            header,
            version,
            version_error,
        })
    }
}
