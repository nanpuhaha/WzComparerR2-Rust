//! `wz-app` — CLI·MCP·데몬·GUI 가 공유하는 서비스 계층 (ADR-0007).
//!
//! 연산(operation) 하나는 "입력 구조체 → 출력 구조체" 인 순수 함수다. 모든 표면이 같은
//! [`Registry`] 를 거쳐 연산을 부르므로, 데몬이 있든 없든, CLI 든 MCP 든 GUI 든 결과가 같다.
//!
//! * [`Operation`] — 연산 하나의 타입 정의 (이름, 입력·출력 스키마, 메타, 실행)
//! * [`Registry`] — 이름으로 연산을 찾고 JSON 으로 호출하는 입구. 연산마다 패닉을 격리한다
//! * [`Engine`] — 연산들이 공유하는 상태 (열린 아카이브 캐시)
//! * [`OpContext`] — 호출 하나의 취소 토큰·진행률·산출물 정책
//! * [`AppError`] — 표면과 무관한 안정 오류 코드
//! * [`Artifact`] — 이미지 같은 큰 결과물
//! * [`Workspace`] — 데이터 루트를 `Character/Weapon/01302000.img/info/icon` 같은 가상 경로로

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod artifact;
mod base64;
mod context;
mod engine;
mod error;
mod op;
pub mod ops;
mod registry;
mod workspace;

pub use artifact::{read_artifact, Artifact, ArtifactLocation, ArtifactPolicy};
pub use context::{OpContext, Progress};
pub use engine::{Engine, EngineConfig, EngineStats};
pub use error::{AppError, ErrorCode};
pub use op::{Cost, Effect, Needs, OpMeta, Operation, Surfaces};
pub use registry::{filesystem_fields, OpDescription, OpEntry, Registry};
pub use workspace::{Child, NodeKind, Workspace};
