//! 캐시샵/패키지/배타장비 모델을 실제 C# 실행 결과와 비교한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `commodities` / `cashpackages` /
//! `exclusiveequips` 모드로 실제 WZ 를 읽어 캡처했다.
//!
//! - `commodities_expected.json`: `Commodity.img` 19,585행 (전 필드)
//! - `cash_packages_expected.json`: `0910.img` + `CashPackage.img` 1,659행
//! - `exclusive_equips_expected.json`: `ExclusiveEquip.img` 19행
//!
//! `has_icon` 은 원본 `BitmapOrigin.CreateFromNode` 의 **해석 경로만** 따라
//! PNG 값 존재 여부로 비교한다. macOS 에서는 `System.Drawing.Bitmap` 생성이
//! 불가능해 실제 픽셀 디코드는 수행하지 않는다.

use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use wz_core::image::Node;
use wz_core::WzArchive;

fn data_root() -> Option<std::path::PathBuf> {
    std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from)
}

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("fixture 를 읽을 수 없습니다: {}", path.display()));
    serde_json::from_str(&text).expect("fixture JSON 파싱 실패")
}

fn load_image(path: &Path, image_name: &str) -> Node {
    let archive = WzArchive::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let tree = archive.read_tree().unwrap();
    let entry = tree
        .root
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some(image_name))
        .unwrap_or_else(|| panic!("{} 에 {image_name} 이 없습니다", path.display()));
    let mut node = archive
        .parse_image_at(entry.offset.expect("이미지 오프셋"))
        .unwrap();
    node.name = Arc::from(image_name);
    node
}

#[test]
fn commodities_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let etc_wz = root.join("Etc/Etc_000.wz");
    if !etc_wz.exists() {
        eprintln!("skip: {} 없음", etc_wz.display());
        return;
    }

    let expected = fixture("commodities_expected.json");
    let node = load_image(&etc_wz, "Commodity.img");
    let rows = wz_db::commodities_from_image(&node);
    let actual = serde_json::to_value(&rows).unwrap();

    let expected_rows = expected.as_array().unwrap();
    assert_eq!(rows.len(), expected_rows.len(), "행 수가 다릅니다");
    assert_eq!(rows.len(), 19_585, "Commodity.img 행 수가 예상과 다릅니다");

    for (index, (got, want)) in rows.iter().zip(expected_rows).enumerate() {
        let got = serde_json::to_value(got).unwrap();
        assert_eq!(&got, want, "commodity[{index}] 불일치");
    }
    assert_eq!(actual.as_array().unwrap().len(), expected_rows.len());
}

#[test]
fn exclusive_equips_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let etc_wz = root.join("Etc/Etc_000.wz");
    if !etc_wz.exists() {
        eprintln!("skip: {} 없음", etc_wz.display());
        return;
    }

    let expected = fixture("exclusive_equips_expected.json");
    let node = load_image(&etc_wz, "ExclusiveEquip.img");
    let rows = wz_db::exclusive_equips_from_image(&node);
    let actual = serde_json::to_value(&rows).unwrap();
    assert_eq!(&actual, &expected);
    assert_eq!(rows.len(), 19);
}

#[test]
fn cash_packages_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let item_wz = root.join("Item/Special/Special_000.wz");
    let etc_wz = root.join("Etc/Etc_000.wz");
    if !item_wz.exists() || !etc_wz.exists() {
        eprintln!("skip: 입력 WZ 없음");
        return;
    }

    let expected = fixture("cash_packages_expected.json");
    let item_root = load_image(&item_wz, "0910.img");
    let cash_root = load_image(&etc_wz, "CashPackage.img");
    let rows = wz_db::cash_packages_from_images(&item_root, &cash_root);
    let actual = serde_json::to_value(&rows).unwrap();
    assert_eq!(&actual, &expected);
    assert_eq!(rows.len(), 1_659);
}
