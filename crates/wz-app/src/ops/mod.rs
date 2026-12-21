//! 내장 연산.
//!
//! 새 연산은 여기 [`ALL`] 에 넣는다. 링크 타임 수집 대신 명시적 목록이라 리뷰에서 보이고
//! 결정적이다(ADR-0007).

mod engine;

pub use engine::EngineStatsOp;

use crate::OpEntry;

/// 내장 연산 전부. 순서는 `wz ops` 출력 순서다.
pub static ALL: &[OpEntry] = &[OpEntry::of::<EngineStatsOp>()];
