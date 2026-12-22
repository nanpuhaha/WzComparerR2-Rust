//! 원본 `UnityException`.

use std::fmt;

/// Unity 데이터를 읽다가 난 오류. 원본처럼 사람이 읽을 설명 하나만 갖는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnityError {
    message: String,
}

impl UnityError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for UnityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for UnityError {}

impl From<std::io::Error> for UnityError {
    fn from(err: std::io::Error) -> Self {
        Self::new(format!("파일을 읽지 못했다: {err}"))
    }
}

pub type Result<T> = std::result::Result<T, UnityError>;

/// `format!` 으로 오류를 만든다.
macro_rules! unity_err {
    ($($arg:tt)*) => { $crate::error::UnityError::new(format!($($arg)*)) };
}
pub(crate) use unity_err;
