//! `SummonPreset` 테이블이 가리키는 맵/몹이 실제 데이터에 있는지 확인한다.
//!
//! 원본 `SummonPreset.cs` 는 하드코딩 테이블이라 WZ 를 읽지 않는다. 그래서
//! 파싱 검증할 WZ 가 없고, 대신 **테이블의 ID 가 실데이터에 존재하는지**를
//! 본다. `WZ_DATA_ROOT` 가 없으면 조용히 건너뛴다.
//!
//! 실측 (2026-11, 이 저장소 `Data`):
//! - 맵 23/23 존재 — 220080100~300 은 `Map/Map/Map2/Map2_000.wz`,
//!   41000xxxx 는 `Map/Map/Map4/Map4_000.wz`.
//! - 몹 9/11 존재 — `Mob/_Canvas/_Canvas_NNN.wz`. `8500013`(이계의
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

    // `Mob/Mob.wz` 에는 이미지가 없고 `Mob/_Canvas/_Canvas_NNN.wz` 에 나뉘어
    // 있다. 패치마다 파일 번호가 밀리므로 번호를 고정하지 않고 분할 파일 전체에서
    // 찾는다. 같은 폴더의 단독 `.img` 나 다른 이름의 파일은 보지 않는다.
    let canvas_dir = root.join("Mob/_Canvas");
    let entries = match std::fs::read_dir(&canvas_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skip: {} 없음", canvas_dir.display());
            return;
        }
        Err(err) => panic!("{}: {err}", canvas_dir.display()),
    };
    let mut parts: Vec<_> = entries
        .map(|entry| {
            entry
                .unwrap_or_else(|err| panic!("{}: {err}", canvas_dir.display()))
                .path()
        })
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_canvas_part)
        })
        .collect();
    parts.sort();
    assert!(
        !parts.is_empty(),
        "{} 에 _Canvas_NNN.wz 없음",
        canvas_dir.display()
    );
    let images: Vec<String> = parts
        .iter()
        .flat_map(|path| {
            image_names(path).unwrap_or_else(|| panic!("{} 를 열지 못함", path.display()))
        })
        .collect();

    for mob_id in [
        8500000, 8880830, 8880831, 8880832, 8880837, 8880839, 8880840, 8880841, 8880842,
    ] {
        let image = format!("{mob_id}.img");
        assert!(
            images.contains(&image),
            "{} 안에 {image} 없음",
            canvas_dir.display()
        );
    }

    // 이 데이터셋에 없는 두 몹은 테이블에는 남아 있다. 원본 `/summon preset` 은
    // `MapData.SummonMob` 이 WZ 를 못 찾아 `false` 를 돌려 소환에 실패한다.
    let referenced = wz_db::summon_preset::referenced_mob_ids();
    for missing_id in [8500013, 8500014] {
        assert!(referenced.contains(&missing_id));
    }
    // 프리셋 이름 조회가 그대로 동작하는지 마지막으로 확인.
    assert!(map_presets(410008800).is_some());
}

/// `_Canvas_<숫자>.wz` 분할 파일 이름인가.
fn is_canvas_part(name: &str) -> bool {
    name.strip_prefix("_Canvas_")
        .and_then(|rest| rest.strip_suffix(".wz"))
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

#[test]
fn canvas_part_names() {
    assert!(is_canvas_part("_Canvas_000.wz"));
    assert!(is_canvas_part("_Canvas_029.wz"));
    assert!(!is_canvas_part("_Canvas.wz"));
    assert!(!is_canvas_part("_Canvas_.wz"));
    assert!(!is_canvas_part("_Canvas_02a.wz"));
    assert!(!is_canvas_part("8880830.img"));
    assert!(!is_canvas_part("_Canvas_029.wz.bak"));
}
