//! `wz query` — `node.query`(#64)과 같은 함수로 이름 패턴·속성 조건 검색.

/// `wz query <wz> [--name N] [--prop COND]... [--json]`.
///
/// 비교 기호가 없는 조건은 예전처럼 무시한다(`node.query` 는 오류로 알린다).
use wz_app::ops::QueryMatch;

pub fn cmd_query(
    wz_path: &std::path::Path,
    name_pattern: &str,
    props: &[String],
    json: bool,
    mode: super::daemon::DaemonMode,
) -> Result<(), Box<dyn std::error::Error>> {
    // 비교 기호가 없는 조건은 예전처럼 건너뛴다(연산은 오류로 본다).
    let (props, values): (Vec<_>, Vec<_>) = props
        .iter()
        .filter_map(|p| Some((p, wz_app::ops::parse_prop_filter(p)?)))
        .unzip();
    let relayed = super::relay::relay(
        mode,
        "node.query",
        &[("root", wz_path)],
        serde_json::json!({
            "name": name_pattern,
            "props": props,
            "limit": wz_db::DEFAULT_MAX_RESULTS,
            "all_images": true,
        }),
        |mut output| super::relay::typed::<Vec<QueryMatch>>(output["results"].take()),
    )?;
    let results = match relayed {
        Some(results) => results,
        None => {
            let ws = wz_app::Workspace::open(wz_path)?;
            wz_app::ops::query_nodes(
                &wz_app::Engine::default(),
                &ws,
                "",
                name_pattern,
                values,
                wz_db::DEFAULT_MAX_RESULTS,
                usize::MAX,
                &super::ops::local_context(),
            )?
            .results
            .into_iter()
            .map(QueryMatch::from)
            .collect()
        }
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&results)?);
    } else {
        println!("=== 질의 검색 결과 ({}건) ===", results.len());
        for r in &results {
            if r.value.is_empty() {
                println!("  {}", r.path);
            } else {
                println!("  {} -> {}", r.path, r.value);
            }
        }
    }
    Ok(())
}
