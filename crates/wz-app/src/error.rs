//! 표면과 무관한 오류.
//!
//! 코드 하나가 CLI 종료 코드, JSON-RPC 오류, MCP `isError` 결과에 한 곳에서 대응한다.

use serde::{Deserialize, Serialize};
use wz_error::{WzCryptoError, WzError, WzFormatError, WzImageError, WzIoError};

/// 안정 오류 코드. 이름은 바깥(에이전트·스크립트)이 의존하므로 바꾸지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 입력이 스키마나 값 범위에 맞지 않는다.
    InvalidInput,
    /// 레지스트리에 없는 연산 이름.
    UnknownOperation,
    /// 경로·노드·파일을 찾을 수 없다.
    NotFound,
    /// 알 수 없거나 지원하지 않는 포맷(매직·프로파일·암호 키 종류·텍스처 포맷).
    UnsupportedFormat,
    /// 지원하는 포맷이지만 내용이 깨졌다(구조 오류·해시 불일치·압축 해제 실패 등).
    CorruptData,
    /// 호출자가 취소했다.
    Cancelled,
    /// 렌더러(GPU 어댑터)를 쓸 수 없다.
    RendererUnavailable,
    /// 그 밖의 실패. 패닉도 여기로 바뀐다.
    Internal,
}

impl ErrorCode {
    /// CLI 종료 코드. 0 성공, 1 기타, 2 입력 오류, 3 찾을 수 없음.
    /// (4 "데몬 필요"는 CLI 가 정한다 — 연산 오류가 아니다.)
    #[must_use]
    pub fn exit_code(self) -> i32 {
        match self {
            Self::InvalidInput | Self::UnknownOperation => 2,
            Self::NotFound => 3,
            Self::UnsupportedFormat
            | Self::CorruptData
            | Self::Cancelled
            | Self::RendererUnavailable
            | Self::Internal => 1,
        }
    }
}

/// 연산 오류.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AppError {
    /// 안정 코드.
    pub code: ErrorCode,
    /// 사람이 읽는 설명.
    pub message: String,
    /// 추가 정보(선택).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl AppError {
    /// 코드와 메시지로 만든다.
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    /// [`ErrorCode::InvalidInput`].
    #[must_use]
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }

    /// [`ErrorCode::NotFound`].
    #[must_use]
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message)
    }

    /// [`ErrorCode::Internal`].
    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }

    /// 산출물 파일을 만들거나 쓰지 못한 [`ErrorCode::Internal`]. `details.artifact_io` 가 참이라
    /// 호출한 쪽(예: GUI)이 변환·원본 읽기 오류와 가를 수 있다([`Self::is_artifact_io`]).
    #[must_use]
    pub fn artifact_io(message: impl Into<String>) -> Self {
        let mut err = Self::internal(message);
        err.details = Some(serde_json::json!({ "artifact_io": true }));
        err
    }

    /// [`Self::artifact_io`] 로 만든 오류인지(데몬을 거쳐 온 JSON 에서도 같다).
    #[must_use]
    pub fn is_artifact_io(&self) -> bool {
        self.code == ErrorCode::Internal
            && self
                .details
                .as_ref()
                .and_then(|d| d.get("artifact_io"))
                .and_then(serde_json::Value::as_bool)
                == Some(true)
    }

    /// 연산의 크기 한도를 넘은 [`ErrorCode::InvalidInput`]. `details.over_limit` 가 참이라 한도가 더 큰
    /// 호출자(CLI)가 잘못된 입력과 가르고 프로세스 안에서 돌릴 수 있다([`Self::is_over_limit`]).
    #[must_use]
    pub fn over_limit(message: impl Into<String>) -> Self {
        let mut err = Self::invalid_input(message);
        err.details = Some(serde_json::json!({ "over_limit": true }));
        err
    }

    /// [`Self::over_limit`] 로 만든 오류인지(데몬을 거쳐 온 JSON 에서도 같다).
    #[must_use]
    pub fn is_over_limit(&self) -> bool {
        self.code == ErrorCode::InvalidInput
            && self
                .details
                .as_ref()
                .and_then(|d| d.get("over_limit"))
                .and_then(serde_json::Value::as_bool)
                == Some(true)
    }

    /// [`ErrorCode::Cancelled`].
    #[must_use]
    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "취소됨")
    }

    /// 추가 정보를 붙인다.
    #[must_use]
    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

impl From<WzError> for AppError {
    fn from(err: WzError) -> Self {
        let code = match &err {
            WzError::NotFound(_) => ErrorCode::NotFound,
            WzError::Io(WzIoError::Open { source, .. } | WzIoError::OpenBare(source))
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                ErrorCode::NotFound
            }
            WzError::Cancelled => ErrorCode::Cancelled,
            WzError::Format(err) => format_code(err),
            WzError::Crypto(err) => crypto_code(err),
            WzError::Image(err) => image_code(err),
            WzError::Io(_) | WzError::NotOpen(_) => ErrorCode::Internal,
        };
        Self::new(code, err.to_string())
    }
}

fn format_code(err: &WzFormatError) -> ErrorCode {
    match err {
        WzFormatError::UnknownMagic { .. } | WzFormatError::UnsupportedProfile { .. } => {
            ErrorCode::UnsupportedFormat
        }
        WzFormatError::Malformed { .. }
        | WzFormatError::ObjectLengthMismatch { .. }
        | WzFormatError::UolDepthExceeded { .. }
        | WzFormatError::UolUnresolved { .. } => ErrorCode::CorruptData,
        WzFormatError::Crypto(err) => crypto_code(err),
    }
}

fn crypto_code(err: &WzCryptoError) -> ErrorCode {
    match err {
        WzCryptoError::UnknownKeyType(_) => ErrorCode::UnsupportedFormat,
        WzCryptoError::HashMismatch { .. } | WzCryptoError::StringDecode { .. } => {
            ErrorCode::CorruptData
        }
        // 키 길이는 데이터가 아니라 설정 문제다.
        WzCryptoError::Snow2KeyLen(_) | WzCryptoError::ChaCha20KeyLen(_) => ErrorCode::Internal,
    }
}

fn image_code(err: &WzImageError) -> ErrorCode {
    match err {
        WzImageError::UnsupportedFormat(..) => ErrorCode::UnsupportedFormat,
        WzImageError::ZlibHeader(_)
        | WzImageError::Inflate { .. }
        | WzImageError::SizeOverflow { .. } => ErrorCode::CorruptData,
        // 호출자가 없는 페이지를 요청했다.
        WzImageError::PageOutOfRange { .. } => ErrorCode::InvalidInput,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_serialize_as_stable_snake_case() {
        let json = serde_json::to_string(&ErrorCode::RendererUnavailable).unwrap();
        assert_eq!(json, "\"renderer_unavailable\"");
    }

    #[test]
    fn exit_codes() {
        assert_eq!(ErrorCode::InvalidInput.exit_code(), 2);
        assert_eq!(ErrorCode::UnknownOperation.exit_code(), 2);
        assert_eq!(ErrorCode::NotFound.exit_code(), 3);
        assert_eq!(ErrorCode::Internal.exit_code(), 1);
    }

    #[test]
    fn maps_domain_errors() {
        let err: AppError = WzError::NotFound("Character/x.img".into()).into();
        assert_eq!(err.code, ErrorCode::NotFound);
        let err: AppError = WzError::Cancelled.into();
        assert_eq!(err.code, ErrorCode::Cancelled);
    }

    #[test]
    fn unsupported_and_corrupt_are_distinct() {
        let err: AppError = WzError::Format(WzFormatError::UnknownMagic {
            magic: *b"ABCD",
            offset: 0,
        })
        .into();
        assert_eq!(err.code, ErrorCode::UnsupportedFormat);
        let err: AppError = WzError::Format(WzFormatError::Malformed {
            what: "header",
            offset: 4,
        })
        .into();
        assert_eq!(err.code, ErrorCode::CorruptData);
        let err: AppError = WzError::Image(WzImageError::ZlibHeader([0, 0])).into();
        assert_eq!(err.code, ErrorCode::CorruptData);
        let err: AppError = WzError::Format(WzFormatError::Crypto(WzCryptoError::HashMismatch {
            expected: 1,
            actual: 2,
        }))
        .into();
        assert_eq!(err.code, ErrorCode::CorruptData);
        let err: AppError =
            WzError::Image(WzImageError::UnsupportedFormat("bc7".into(), 99)).into();
        assert_eq!(err.code, ErrorCode::UnsupportedFormat);
    }
}
