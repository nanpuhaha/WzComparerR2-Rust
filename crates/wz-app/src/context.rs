//! 호출 하나의 문맥: 취소, 진행률, 산출물 정책.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::{AppError, ArtifactPolicy};

/// 진행률 알림.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Progress {
    /// 끝난 양.
    pub done: u64,
    /// 전체 양(모르면 `None`).
    pub total: Option<u64>,
    /// 짧은 설명.
    pub message: String,
}

type ProgressFn = dyn Fn(&Progress) + Send + Sync;

/// 호출 하나의 문맥. CLI 의 Ctrl-C, MCP 취소 알림, IPC 연결 끊김이 같은 취소 토큰을 켠다.
pub struct OpContext {
    cancel: Arc<AtomicBool>,
    progress: Option<Box<ProgressFn>>,
    artifacts: ArtifactPolicy,
}

impl std::fmt::Debug for OpContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpContext")
            .field("cancelled", &self.is_cancelled())
            .field("progress", &self.progress.is_some())
            .field("artifacts", &self.artifacts)
            .finish()
    }
}

impl OpContext {
    /// 취소 토큰과 산출물 정책으로 만든다.
    #[must_use]
    pub fn new(cancel: Arc<AtomicBool>, artifacts: ArtifactPolicy) -> Self {
        Self {
            cancel,
            progress: None,
            artifacts,
        }
    }

    /// 진행률 콜백을 붙인다.
    #[must_use]
    pub fn with_progress(mut self, progress: impl Fn(&Progress) + Send + Sync + 'static) -> Self {
        self.progress = Some(Box::new(progress));
        self
    }

    /// 취소됐는가.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// 취소됐으면 [`crate::ErrorCode::Cancelled`] 를 돌려준다. 긴 루프 안에서 부른다.
    ///
    /// # Errors
    ///
    /// 취소 토큰이 켜져 있으면 [`AppError::cancelled`].
    pub fn check_cancelled(&self) -> Result<(), AppError> {
        if self.is_cancelled() {
            Err(AppError::cancelled())
        } else {
            Ok(())
        }
    }

    /// 진행률을 알린다. 콜백이 없으면 아무것도 하지 않는다.
    pub fn report(&self, progress: &Progress) {
        if let Some(callback) = &self.progress {
            callback(progress);
        }
    }

    /// 산출물 정책.
    #[must_use]
    pub fn artifacts(&self) -> &ArtifactPolicy {
        &self.artifacts
    }
}
