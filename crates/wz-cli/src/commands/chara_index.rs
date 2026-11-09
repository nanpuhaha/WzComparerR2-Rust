//! `wz chara-index` — `CharaSimLoader` 통합 적재 결과 조회.
//!
//! 원본 `WzComparerR2/CharaSim/CharaSimLoader.cs` 가 한 곳에 모으는
//! 세트/아스트라 보조무기/데스티니 무기/배타장비/캐시샵 상품을 데이터 루트에서
//! 적재하고, 컬렉션별 키·요약 SHA-256 과 `LoadSetItem`/`GetActionDelay`
//! 샘플을 출력한다.

use std::path::Path;

use serde_json::json;
use wz_avatar::{set_item_json, CharaSimLoader};

pub fn cmd_chara_index(
    data: &Path,
    sets: &[i32],
    actions: &[String],
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut loader = CharaSimLoader::new(data);
    loader.load_all(0);
    let digests = loader.digests();

    let set_samples: Vec<serde_json::Value> = sets
        .iter()
        .map(|id| match loader.load_set_item(*id) {
            Some(set) => json!({
                "id": id,
                "found": true,
                "item": set_item_json(&set),
            }),
            None => json!({ "id": id, "found": false }),
        })
        .collect();

    let action_delays: Vec<serde_json::Value> = actions
        .iter()
        .map(|action| {
            json!({
                "action": action,
                "delay": loader.get_action_delay(action),
            })
        })
        .collect();

    if json {
        let output = json!({
            "data_root": data.display().to_string(),
            "digests": digests,
            "set_items": set_samples,
            "action_delays": action_delays,
        });
        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }

    let rows = [
        ("세트", &digests.set_items),
        ("아스트라 보조무기", &digests.astra_sub_weapons),
        ("데스티니 무기", &digests.destiny_weapons),
        ("배타장비", &digests.exclusive_equips),
        ("상품(SN)", &digests.commodities_by_sn),
        ("상품(아이템 ID)", &digests.commodities_by_item_id),
        ("가격 슬롯 0", &digests.commodity_prices_by_item_id[0]),
        ("가격 슬롯 1", &digests.commodity_prices_by_item_id[1]),
    ];
    for (label, digest) in rows {
        println!(
            "{label}: {}개 (keys {}, summary {})",
            digest.count,
            short(&digest.keys_sha256),
            short(&digest.summary_sha256)
        );
    }

    for sample in &set_samples {
        let id = sample["id"].as_i64().unwrap_or(0);
        if sample["found"].as_bool() == Some(true) {
            let item = &sample["item"];
            println!(
                "세트 {id}: {} (완성 {}개, 효과 {}개)",
                item["set_item_name"].as_str().unwrap_or(""),
                item["complete_count"].as_i64().unwrap_or(0),
                item["effects"].as_array().map(|v| v.len()).unwrap_or(0)
            );
        } else {
            println!("세트 {id}: 없음");
        }
    }
    for sample in &action_delays {
        println!(
            "액션 {}: {}ms",
            sample["action"].as_str().unwrap_or(""),
            sample["delay"].as_i64().unwrap_or(0)
        );
    }
    Ok(())
}

fn short(hash: &str) -> &str {
    hash.get(..16).unwrap_or(hash)
}
