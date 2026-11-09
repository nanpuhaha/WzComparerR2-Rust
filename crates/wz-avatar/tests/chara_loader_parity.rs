//! `CharaSimLoader` 통합 로더를 실제 C# 실행과 대조한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `charaloader` 모드로 캡처했다.
//! 하네스는 `Wz_Structure.LoadWzFolder` 로 `Data/{Character,Etc,Item,UI}` 를
//! 열고 `MainForm.CharaSimLoader_WzFileFinding` 을 축자 전사한 핸들러를
//! 리플렉션으로 `PluginManager.WzFileFinding` 에 붙인 뒤 **실제**
//! `CharaSimLoader.Load*`/`LoadSetItem`/`GetActionDelay` 를 호출한다.
//!
//! - `digests`: 세트 644 / 아스트라 147 / 데스티니 2 / 배타장비 19 /
//!   SN 상품 19,585 / 아이템ID 상품 1,224 / 가격 슬롯 1,782+0.
//!   키와 요약 라인의 SHA-256.
//! - `set_item_samples`: `load_set_item` 결과의 전체 구조(`set_item_json`).
//! - `action_delays`: `00002000.img` 의 액션 3,916개 + 빈 이름/없는 이름 프로브.
//!
//! `WZ_DATA_ROOT` 가 없으면 skip 한다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use wz_avatar::{set_item_json, CharaSimLoader};

fn fixture() -> Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/chara_loader_expected.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("fixture 를 읽을 수 없습니다: {}", path.display()));
    serde_json::from_str(&text).expect("fixture JSON 파싱 실패")
}

fn data_root() -> Option<PathBuf> {
    std::env::var_os("WZ_DATA_ROOT")
        .map(PathBuf::from)
        .filter(|path| path.join("Etc").exists())
}

#[test]
fn digests_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };

    let mut loader = CharaSimLoader::new(&root);
    loader.load_all(0);
    let actual = serde_json::to_value(loader.digests()).expect("digest json");
    let expected = fixture();
    assert_eq!(&actual, &expected["digests"], "컬렉션 다이제스트 불일치");

    // 컬렉션별 개수도 명시적으로 고정한다 (fixture 가 바뀌면 바로 보이도록).
    let digests = loader.digests();
    assert_eq!(digests.set_items.count, 644);
    assert_eq!(digests.astra_sub_weapons.count, 147);
    assert_eq!(digests.destiny_weapons.count, 2);
    assert_eq!(digests.exclusive_equips.count, 19);
    assert_eq!(digests.commodities_by_sn.count, 19_585);
    assert_eq!(digests.commodities_by_item_id.count, 1_224);
    assert_eq!(digests.commodity_prices_by_item_id[0].count, 1_782);
    assert_eq!(digests.commodity_prices_by_item_id[1].count, 0);
}

#[test]
fn load_set_item_samples_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };

    let mut loader = CharaSimLoader::new(&root);
    loader.load_all(0);
    let expected = fixture();
    let samples = expected["set_item_samples"].as_array().expect("samples");

    for sample in samples {
        let id = sample["id"].as_i64().expect("id") as i32;
        let found = sample["found"].as_bool().expect("found");
        let set = loader.load_set_item(id);
        assert_eq!(set.is_some(), found, "세트 {id} 존재 여부 불일치");
        let Some(set) = set else { continue };

        let got = set_item_json(&set);
        assert_eq!(&got, &sample["item"], "세트 {id} 구조 불일치");

        // `LoadSetItem` 은 사전 항목과 같은 객체를 만들어야 한다.
        let cached = loader.set_items.get(&id).expect("사전 항목");
        assert_eq!(&set_item_json(cached), &got, "세트 {id} 사전/단건 불일치");
    }
}

#[test]
fn action_delays_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };

    let loader = CharaSimLoader::new(&root);
    let expected = fixture();
    let delays: BTreeMap<String, i64> = expected["action_delays"]
        .as_array()
        .expect("action_delays")
        .iter()
        .map(|row| {
            (
                row["action"].as_str().expect("action").to_string(),
                row["delay"].as_i64().expect("delay"),
            )
        })
        .collect();

    let actions = loader.action_names();
    assert!(!actions.is_empty(), "00002000.img 액션이 없습니다");
    for action in &actions {
        let want = delays
            .get(action)
            .unwrap_or_else(|| panic!("fixture 에 액션 {action} 없음"));
        assert_eq!(
            i64::from(loader.get_action_delay(action)),
            *want,
            "액션 {action} delay 불일치"
        );
    }
    // 하네스가 덧붙인 프로브: 빈 이름과 없는 이름은 0.
    assert_eq!(loader.get_action_delay(""), 0);
    assert_eq!(loader.get_action_delay("__missing__"), 0);
    assert_eq!(delays.len(), actions.len() + 2, "프로브 수 불일치");
}
