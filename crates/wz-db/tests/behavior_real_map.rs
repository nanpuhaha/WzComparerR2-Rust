//! 실제 맵 발판으로 `BehaviorController` 이동/비행을 스모크 검증한다.
//!
//! `WZ_DATA_ROOT` 가 없으면 조용히 건너뛴다 (다른 실데이터 테스트와 동일).
//! `000020000` 의 실제 발판 그래프 위에 맵에 배치된 일반 몹 라이프와
//! `9833307`(fly/attack1 보유; 애니메이션 목록 자체는 GUI 테스트
//! `loads_real_ambient_mob_attack_and_fly` 가 실제 Mob 데이터로 검증)을
//! 올려 30fps 로 돌린다. `9833307` 의 애니메이션 목록은 실제
//! `Mob/_Canvas/_Canvas_087.wz` 노드 이름에서 읽는다. C# 오라클과의 비트 단위 대조는
//! `behavior_parity.rs` 가 담당하고, 이 테스트는 실데이터 구조 스모크다.

use std::path::Path;

use wz_core::WzArchive;
use wz_db::behavior::{
    BehaviorController, BehaviorRandom, FlyingState, FootholdGraph, LifeSeed, TimeSpan,
    VerticalState,
};
use wz_db::map::MapData;

fn load_map() -> Option<MapData> {
    let root = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from)?;
    let path = root.join("Map/Map/Map0/Map0_000.wz");
    if !path.exists() {
        return None;
    }
    let archive = WzArchive::open(&path).ok()?;
    let tree = archive.read_tree().ok()?;
    let entry = tree
        .root
        .entries
        .iter()
        .find(|e| e.name.as_deref() == Some("000020000.img"))?;
    let node = archive.parse_image_at(entry.offset?).ok()?;
    Some(MapData::parse_from_node(&node))
}

/// 실제 Mob 이미지의 루트 자식 노드 이름(= 애니메이션 상태 목록).
fn mob_animation_names(root: &Path, id: i32, canvas: &str) -> Option<Vec<String>> {
    let path = root.join("Mob/_Canvas").join(canvas);
    if !path.exists() {
        return None;
    }
    let archive = WzArchive::open(&path).ok()?;
    let tree = archive.read_tree().ok()?;
    let image_name = format!("{id}.img");
    let entry = tree
        .root
        .entries
        .iter()
        .find(|e| e.name.as_deref() == Some(image_name.as_str()))?;
    let node = archive.parse_image_at(entry.offset?).ok()?;
    Some(
        node.children
            .iter()
            .map(|c| c.name.to_string())
            .filter(|name| name != "info")
            .collect(),
    )
}

fn run(
    controller: &mut BehaviorController,
    frames: usize,
) -> Vec<(f32, f32, VerticalState, FlyingState)> {
    let mut out = Vec::with_capacity(frames);
    for _ in 0..frames {
        controller.update(TimeSpan::from_millis(33));
        let pos = controller.cur_pos();
        out.push((pos.x, pos.y, controller.v_state(), controller.f_state()));
    }
    out
}

#[test]
fn walks_on_real_map_footholds() {
    let Some(map) = load_map() else {
        return;
    };
    assert!(!map.footholds.is_empty(), "real map footholds");

    let graph = FootholdGraph::build(&map.footholds);
    assert!(!graph.groups().is_empty());
    // 발판 영역은 맵 VR 과 크게 어긋나지 않는다.
    if let Some(vrect) = map.info.vrect {
        let area = graph.area;
        assert!(area.x >= vrect.left - 2000 && area.right() <= vrect.right + 2000);
    }

    let mob = map
        .life
        .iter()
        .find(|l| l.life_type == "m")
        .expect("real map has a mob life");
    let life = LifeSeed::from_map_life(mob);
    let mut controller = BehaviorController::new(&life, graph, true, false, true);
    controller.init_random(BehaviorRandom::new(20240101));
    controller.set_animation_list(&["stand", "move", "jump", "chase", "hit1", "die1", "attack1"]);
    controller.set_speed(0, 0, 0);
    controller.init_fly_state();
    controller.reset();
    controller.set_base_idle();

    let frames = run(&mut controller, 900);
    for (x, y, _, _) in &frames {
        assert!(x.is_finite() && y.is_finite(), "non-finite position");
        assert!(x.abs() < 1_000_000.0 && y.abs() < 1_000_000.0);
    }
    // 실제 발판 위에서 y 가 맵 범위 안에 머문다.
    if let Some(vrect) = map.info.vrect {
        let min_y = frames.iter().map(|f| f.1).fold(f32::INFINITY, f32::min);
        let max_y = frames.iter().map(|f| f.1).fold(f32::NEG_INFINITY, f32::max);
        assert!(
            min_y >= vrect.top as f32 - 500.0 && max_y <= vrect.bottom as f32 + 500.0,
            "y escaped map: {min_y}..{max_y}"
        );
    }
    // 이동 상태가 한 번이라도 바뀐다 (정지 상태로만 남지 않음).
    let moved = frames.windows(2).any(|w| (w[0].0 - w[1].0).abs() > 0.5);
    assert!(moved, "controller never moved on real footholds");
}

#[test]
fn flying_mob_9833307_moves_on_real_map() {
    let Some(map) = load_map() else {
        return;
    };

    // 실제 flat 발판 하나를 골라 그 위 공중에 flyer 를 배치한다.
    let Some(fh) = map.footholds.iter().find(|f| f.y1 == f.y2 && f.x1 != f.x2) else {
        return;
    };
    let x = (fh.x1 + fh.x2) / 2;
    let y = fh.y1;
    let life = LifeSeed {
        id: 9_833_307,
        x,
        y,
        cy: y,
        flip: false,
        fh: fh.id,
        rx0: None,
        rx1: None,
    };

    // 실제 mob 9833307 의 애니메이션 목록 (Mob/_Canvas_087.wz). 데이터가
    // 없으면 합성 목록으로 폴백한다.
    let root = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from);
    let real_anims = root
        .as_deref()
        .and_then(|root| mob_animation_names(root, 9_833_307, "_Canvas_087.wz"));
    if let Some(names) = real_anims.as_ref() {
        assert!(
            names.iter().any(|n| n == "fly"),
            "real mob has fly: {names:?}"
        );
        assert!(
            names.iter().any(|n| n == "attack1"),
            "real mob has attack1: {names:?}"
        );
    }
    let fallback: Vec<String> = ["stand", "move", "fly", "attack1", "hit1", "die1"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let anims = real_anims.unwrap_or(fallback);

    let graph = FootholdGraph::build(&map.footholds);
    let mut controller = BehaviorController::new(&life, graph, true, false, true);
    controller.init_random(BehaviorRandom::new(9833307));
    controller.set_animation_list(&anims);
    controller.set_speed(0, 0, 0);
    controller.init_fly_state();
    controller.reset();
    controller.set_base_idle();

    let frames = run(&mut controller, 600);
    assert_eq!(controller.v_state(), VerticalState::Fly);
    let xs: Vec<f32> = frames.iter().map(|f| f.0).collect();
    let dx = xs.iter().cloned().fold(f32::NEG_INFINITY, f32::max)
        - xs.iter().cloned().fold(f32::INFINITY, f32::min);
    assert!(dx > 20.0, "flyer did not travel: dx={dx}");
    for (x, y, v, _) in &frames {
        assert_eq!(*v, VerticalState::Fly);
        assert!(x.is_finite() && y.is_finite());
    }
    // 비행 타겟을 최소 한 번은 잡는다.
    assert!(frames.iter().any(|f| f.3 == FlyingState::FlyToTarget));
}
