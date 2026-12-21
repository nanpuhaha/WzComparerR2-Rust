//! `engine.*` — Engine 자체의 상태.

use serde::Deserialize;

use crate::{
    AppError, Cost, Effect, Engine, EngineStats, Needs, OpContext, OpMeta, Operation, Surfaces,
};

/// 입력 없음.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}

/// `engine.stats`: 열린 아카이브 수와 캐시 적중률. `wz daemon status` 와 MCP `wz://engine/stats`.
#[derive(Debug)]
pub struct EngineStatsOp;

impl Operation for EngineStatsOp {
    const NAME: &'static str = "engine.stats";
    type Input = NoInput;
    type Output = EngineStats;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "열린 아카이브 수와 캐시 적중·실패 횟수",
            effect: Effect::ReadOnly,
            cost: Cost::Instant,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(engine: &Engine, _: NoInput, _: &OpContext) -> Result<EngineStats, AppError> {
        Ok(engine.stats())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use serde_json::json;

    use crate::{ArtifactPolicy, Engine, OpContext, Registry};

    #[test]
    fn engine_stats_through_the_registry() {
        let cx = OpContext::new(
            Arc::new(AtomicBool::new(false)),
            ArtifactPolicy::new(std::env::temp_dir()),
        );
        let out = Registry::builtin()
            .dispatch(&Engine::default(), "engine.stats", json!({}), &cx)
            .unwrap();
        assert_eq!(
            out,
            json!({"open_archives": 0, "archive_hits": 0, "archive_misses": 0})
        );
    }
}
