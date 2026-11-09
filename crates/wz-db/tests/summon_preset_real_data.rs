//! `SummonPreset` 테이블이 가리키는 맵/몹이 실제 데이터에 있는지 확인한다.
//!
//! 원본 `SummonPreset.cs` 는 하드코딩 테이블이라 WZ 를 읽지 않는다. 그래서
//! 파싱 검증할 WZ 가 없고, 대신 **테이블의 ID 가 실데이터에 존재하는지**를
//! 본다. `WZ_DATA_ROOT` 가 없으면 조용히 건너뛴다.
//!
//! 실측 (2026-11, 이 저장소 `Data`):
//! - 맵 23/23 존재 — 220080100~300 은 `Map/Map/Map2/Map2_000.wz`,
//!   41000xxxx 는 `Map/Map/Map4/Map4_000.wz`.
//! - 몹 9/11 존재 — `Mob/_Canvas/_Canvas_0NN.wz`. `8500013`(이계의
//!   파풀라투스)/`8500014`(시간의 틈)는 이 데이터셋에 없다. 즉
//!   `/summon preset 2`(시간의 틈)와 `3`(이계의 파풀라투스)는 원본에서도
//!   `SummonMob` 이 `false` 를 돌려 소환에 실패한다 (WZ 부재).

use std::path::{Path, PathBuf};

use wz_core::WzArchive;
use wz_db::summon_preset::{map_presets, MAP_PRESETS};

fn data_root() -> Option<PathBuf> {
    std::env::var_os("WZ_DATA_ROOT").map(PathBuf::from)
}

fn image_names(path: &Path) -> Option<Vec<String>> {
    if !path.exists() {
        return None;
    }
    let archive = WzArchive::open(path).ok()?;
    let tree = archive.read_tree().ok()?;
    Some(
        tree.root
            .entries
            .iter()
            .filter_map(|entry| entry.name.as_ref().map(|name| name.to_string()))
            .collect(),
    )
}

#[test]
fn summon_preset_maps_exist_in_real_data() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };

    let mut map2 = image_names(&root.join("Map/Map/Map2/Map2_000.wz"));
    let mut map4 = image_names(&root.join("Map/Map/Map4/Map4_000.wz"));
    if map2.is_none() && map4.is_none() {
        eprintln!("skip: Map2/Map4 파티션 없음");
        return;
    }

    let mut missing = Vec::new();
    for preset in MAP_PRESETS {
        let name = format!("{}.img", preset.map_id);
        let found = map2
            .as_mut()
            .map(|list| list.contains(&name))
            .unwrap_or(false)
            || map4
                .as_mut()
                .map(|list| list.contains(&name))
                .unwrap_or(false);
        if !found {
            missing.push(preset.map_id);
        }
    }
    assert!(missing.is_empty(), "프리셋 맵 누락: {missing:?}");

    // 22008xxxx 는 Map2, 41000xxxx 는 Map4 로 정확히 갈린다.
    let map2 = image_names(&root.join("Map/Map/Map2/Map2_000.wz")).unwrap();
    let map4 = image_names(&root.join("Map/Map/Map4/Map4_000.wz")).unwrap();
    assert!(map2.iter().any(|name| name == "220080100.img"));
    assert!(!map4.iter().any(|name| name == "220080100.img"));
    assert!(map4.iter().any(|name| name == "410007140.img"));
    assert!(!map2.iter().any(|name| name == "410007140.img"));
}

#[test]
fn summon_preset_mobs_exist_in_real_data() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };

    // (몹 ID, 실데이터 캔버스 파일). `Mob/Mob.wz` 에는 이미지가 없고
    // `Mob/_Canvas/_Canvas_0NN.wz` 에 나뉘어 있다.
    let known: &[(i32, &str)] = &[
        (8500000, "_Canvas_006.wz"),
        (8880830, "_Canvas_028.wz"),
        (8880831, "_Canvas_029.wz"),
        (8880832, "_Canvas_030.wz"),
        (8880837, "_Canvas_031.wz"),
        (8880839, "_Canvas_032.wz"),
        (8880840, "_Canvas_033.wz"),
        (8880841, "_Canvas_034.wz"),
        (8880842, "_Canvas_035.wz"),
    ];

    let mut checked = 0;
    for (mob_id, canvas) in known {
        let path = root.join("Mob/_Canvas").join(canvas);
        let Some(names) = image_names(&path) else {
            eprintln!("skip: {} 없음", path.display());
            return;
        };
        let image = format!("{mob_id}.img");
        assert!(
            names.contains(&image),
            "{} 안에 {image} 없음",
            path.display()
        );
        checked += 1;
    }
    assert_eq!(checked, 9);

    // 이 데이터셋에 없는 두 몹은 테이블에는 남아 있다. 원본 `/summon preset` 은
    // `MapData.SummonMob` 이 WZ 를 못 찾아 `false` 를 돌려 소환에 실패한다.
    let referenced = wz_db::summon_preset::referenced_mob_ids();
    for missing_id in [8500013, 8500014] {
        assert!(referenced.contains(&missing_id));
    }
    // 프리셋 이름 조회가 그대로 동작하는지 마지막으로 확인.
    assert!(map_presets(410008800).is_some());
}
