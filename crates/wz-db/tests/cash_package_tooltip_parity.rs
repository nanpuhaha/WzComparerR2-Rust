//! 캐시패키지 툴팁 **텍스트**를 실제 C# 실행 결과와 비교한다.
//!
//! fixture 는 `tools/csharp-worldmap cashpackagetooltips` 로 만들었다.
//! 원본 `RenderCashPackage` 는 private + GDI 라 직접 호출할 수 없으므로,
//! 하네스의 `CashPackageTooltipReference.cs` 가 **원본 본문의 문자열 구간만**
//! 옮겼다(그 사실은 해당 파일과 `docs/parity-inventory.md` 에 적혀 있다).
//!
//! 비교 범위: `0910.img` 패키지 **1,659개** × 2 스타일(기본/22) = 3,318건.
//! 각 건의 제목, 배너(순서 포함), 설명, 아이템별 문자열, 합계, 할인율을
//! JSON 으로 완전 일치시킨다.
//!
//! 상태 공유도 검증한다. 원본은 `LoadedCommoditiesBySN` 의
//! `originalPrice` 를 렌더 중에 갱신하므로, 테스트도 카탈로그 하나를
//! 1,659 패키지에 걸쳐 재사용한다.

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

/// `StringLinker` 를 실제 `String_000.wz` 로 채워 `StringEqp`/`StringItem`
/// 이름 사전을 만든다. C# 하네스와 같은 경로를 쓴다.
fn build_item_names(string_wz: &Path) -> wz_db::ItemNames {
    use wz_db::{Arena, StringLinker};

    let mut linker = StringLinker::new();
    for image in [
        "Eqp.img",
        "Cash.img",
        "Consume.img",
        "Etc.img",
        "Ins.img",
        "Pet.img",
    ] {
        let node = load_image(string_wz, image);
        let (arena, root) = Arena::from_wz_node(&node);
        linker.load_image(&arena, image, root);
    }
    wz_db::ItemNames {
        eqp: linker
            .string_eqp
            .iter()
            .map(|(id, sr)| (*id, sr.name.clone()))
            .collect(),
        item: linker
            .string_item
            .iter()
            .map(|(id, sr)| (*id, sr.name.clone()))
            .collect(),
    }
}

#[test]
fn cash_package_tooltips_match_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let item_wz = root.join("Item/Special/Special_000.wz");
    let etc_wz = root.join("Etc/Etc_000.wz");
    let string_wz = root.join("String/String_000.wz");
    if !item_wz.exists() || !etc_wz.exists() || !string_wz.exists() {
        eprintln!("skip: 입력 WZ 없음");
        return;
    }

    let item_root = load_image(&item_wz, "0910.img");
    let cash_root = load_image(&etc_wz, "CashPackage.img");
    let commodity_root = load_image(&etc_wz, "Commodity.img");

    let packages = wz_db::cash_packages_from_images(&item_root, &cash_root);
    assert_eq!(packages.len(), 1_659, "패키지 수가 예상과 다릅니다");
    let commodities = wz_db::commodities_from_image(&commodity_root);
    let names = build_item_names(&string_wz);

    let expected = fixture("cash_package_tooltips_expected.json");
    let expected_rows = expected.as_array().unwrap();
    assert_eq!(
        expected_rows.len(),
        packages.len() * 2,
        "fixture 행 수가 패키지×2 와 다릅니다"
    );

    let mut catalog = wz_db::CommodityCatalog::new(commodities);
    let mut index = 0usize;
    for package in &packages {
        for style in [
            wz_db::CashPackageTooltipStyle::Default,
            wz_db::CashPackageTooltipStyle::Ani22,
        ] {
            let got = catalog
                .render_cash_package(package, &names, style)
                .unwrap_or_else(|e| panic!("ItemID {}: {e}", package.item_id));
            let got = serde_json::to_value(&got).unwrap();
            assert_eq!(
                &got, &expected_rows[index],
                "ItemID {} style {style:?} 불일치",
                package.item_id
            );
            index += 1;
        }
    }
    assert_eq!(index, expected_rows.len());
}

#[test]
fn cash_package_tooltip_errors_are_reported() {
    use wz_db::{render_cash_package, CashPackage, CashPackageTooltipStyle, ItemNames};

    let package = CashPackage {
        item_id: 9100000,
        name: Some("패키지".to_string()),
        desc: None,
        only_cash: 0,
        sn: vec![1],
        has_icon: false,
    };
    let err = render_cash_package(
        Vec::new(),
        &package,
        &ItemNames::default(),
        CashPackageTooltipStyle::Default,
    )
    .unwrap_err();
    assert_eq!(err, wz_db::CashPackageTooltipError::MissingCommodity(1));
}
