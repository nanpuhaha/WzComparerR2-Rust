//! `wz query` — `node.query`(#64)과 같은 함수로 이름 패턴·속성 조건 검색.

/// `wz query <wz> [--name N] [--prop COND]... [--json]`.
///
/// 비교 기호가 없는 조건은 예전처럼 무시한다(`node.query` 는 오류로 알린다).
pub fn cmd_query(
    wz_path: &std::path::Path,
    name_pattern: &str,
    props: &[String],
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let values = props
        .iter()
        .filter_map(|p| wz_app::ops::parse_prop_filter(p))
        .collect();
    let engine = wz_app::Engine::default();
    let cx = wz_app::OpContext::new(
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        wz_app::ArtifactPolicy::new(std::env::temp_dir()),
    );
    let ws = wz_app::Workspace::open(wz_path)?;
    let exec = wz_app::ops::query_nodes(
        &engine,
        &ws,
        "",
        name_pattern,
        values,
        wz_db::DEFAULT_MAX_RESULTS,
        usize::MAX,
        &cx,
    )?;
    if json {
        let items: Vec<serde_json::Value> = exec
            .results
            .iter()
            .map(|r| {
                serde_json::json!({
                    "path": r.path,
                    "value": r.value,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&items)?);
    } else {
        println!("=== 질의 검색 결과 ({}건) ===", exec.results.len());
        for r in &exec.results {
            if r.value.is_empty() {
                println!("  {}", r.path);
            } else {
                println!("  {} -> {}", r.path, r.value);
            }
        }
    }
    Ok(())
}
