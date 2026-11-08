//! `BehaviorController` 상태 머신/이동 계산을 C# 오라클과 대조한다.
//!
//! 오라클은 `tools/csharp-worldmap behavior` 가 배포본
//! `WzComparerR2.MapRender.dll` 의 **실제 `BehaviorController`** 를 macOS 에서
//! 직접 인스턴스화해 만든 `behavior.json` 이다. 입력은
//! `behavior_cases.json` 이며, 고정 `Random(seed)` 로 상태 전이/프레임별
//! 위치/`HasPossibleFoothold` 를 캡처한다.
//!
//! float 는 JSON 숫자 대신 IEEE-754 비트(`0x...`)로 비교한다.

use serde::Deserialize;
use serde_json::Value;
use wz_db::behavior::{
    BaseState, BehaviorController, BehaviorEvent, BehaviorRandom, FootholdGraph, HorizontalState,
    LifeSeed, ProvokeState, StateType, TimeSpan, Vec2, VerticalState,
};
use wz_db::map::Foothold;

#[derive(Deserialize)]
struct CasesRoot {
    cases: Vec<CaseInput>,
}

#[derive(Deserialize)]
struct CaseInput {
    name: String,
    seed: i32,
    #[serde(default = "one")]
    movement_enabled: i32,
    #[serde(default)]
    summoned: i32,
    #[serde(default = "one")]
    play_regen_motion: i32,
    life: LifeInput,
    animations: Vec<String>,
    speed: [i32; 3],
    layers: Vec<Vec<Vec<FootholdInput>>>,
    script: Vec<StepInput>,
}

fn one() -> i32 {
    1
}

#[derive(Deserialize)]
struct LifeInput {
    id: i32,
    x: i32,
    y: i32,
    cy: i32,
    #[serde(default)]
    flip: i32,
    #[serde(default)]
    fh: i32,
    #[serde(default)]
    rx0: Option<i32>,
    #[serde(default)]
    rx1: Option<i32>,
}

#[derive(Deserialize)]
struct FootholdInput {
    id: i32,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    #[serde(default)]
    prev: i32,
    #[serde(default)]
    next: i32,
    #[serde(default)]
    piece: i32,
}

#[derive(Deserialize)]
struct StepInput {
    op: String,
    #[serde(default)]
    frames: Option<i32>,
    #[serde(default)]
    dt_ms: Option<i32>,
    #[serde(default)]
    pos: Option<[f32; 2]>,
    #[serde(default)]
    dir: Option<i32>,
    #[serde(default)]
    limit_x: Option<i32>,
    #[serde(default)]
    min_limit_y: Option<i32>,
    #[serde(default)]
    max_limit_y: Option<i32>,
    #[serde(default)]
    start_v_speed: Option<f32>,
    #[serde(default)]
    same_group: Option<i32>,
    #[serde(default)]
    value: Option<i32>,
    #[serde(default)]
    block: Option<i32>,
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{}", env!("CARGO_MANIFEST_DIR"), name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).expect("valid json")
}

fn bits(value: &Value) -> u32 {
    let s = value.as_str().expect("bit string");
    u32::from_str_radix(s.trim_start_matches("0x"), 16).expect("hex bits")
}

fn assert_bits(expected: &Value, actual: f32, path: &str) {
    assert_eq!(
        bits(expected),
        actual.to_bits(),
        "{path}: expected bits {expected} got {:08X} ({actual})",
        actual.to_bits()
    );
}

fn assert_vec_bits(expected: &Value, actual: Vec2, path: &str) {
    let arr = expected.as_array().expect("vec bits");
    assert_bits(&arr[0], actual.x, &format!("{path}.x"));
    assert_bits(&arr[1], actual.y, &format!("{path}.y"));
}

fn assert_i32(expected: &Value, actual: i32, path: &str) {
    assert_eq!(expected.as_i64().expect("i32") as i32, actual, "{path}");
}

fn assert_bool(expected: &Value, actual: bool, path: &str) {
    assert_eq!(expected.as_bool().expect("bool"), actual, "{path}");
}

fn event_value(event: &BehaviorEvent) -> Value {
    match event {
        BehaviorEvent::StateChanged {
            state_type,
            prev,
            b,
            h,
            v,
            p,
        } => serde_json::json!({
            "type": "state",
            "s_type": *state_type as i32,
            "prev": prev,
            "b": *b as i32,
            "h": *h as i32,
            "v": *v as i32,
            "p": *p as i32,
        }),
        BehaviorEvent::LayerChanged { prev, next } => serde_json::json!({
            "type": "layer",
            "prev": prev,
            "next": next,
        }),
        BehaviorEvent::MobHit => serde_json::json!({ "type": "mob_hit" }),
    }
}

fn assert_events(expected: &Value, actual: &[BehaviorEvent], path: &str) {
    let arr = expected.as_array().expect("events");
    assert_eq!(arr.len(), actual.len(), "{path}: event count");
    for (i, (e, a)) in arr.iter().zip(actual).enumerate() {
        let ours = event_value(a);
        for key in ["type", "s_type", "prev", "b", "h", "v", "p", "next"] {
            if let Some(v) = e.get(key) {
                assert_eq!(
                    &ours[key], v,
                    "{path}[{i}].{key}: expected {v} got {}",
                    ours[key]
                );
            }
        }
    }
}

fn compare_snapshot(expected: &Value, c: &mut BehaviorController, path: &str) {
    let snap = &expected["snap"];
    assert_i32(&snap["b"], c.b_state() as i32, &format!("{path}.b"));
    assert_i32(&snap["h"], c.h_state() as i32, &format!("{path}.h"));
    assert_i32(&snap["v"], c.v_state() as i32, &format!("{path}.v"));
    assert_i32(&snap["p"], c.p_state() as i32, &format!("{path}.p"));
    assert_bool(&snap["flip"], c.flip_x(), &format!("{path}.flip"));
    assert_bool(&snap["is_fixed"], c.fixed, &format!("{path}.is_fixed"));
    assert_i32(&snap["cur_fh"], c.cur_foothold(), &format!("{path}.cur_fh"));
    assert_i32(
        &snap["cur_layer_fh"],
        c.cur_layer_foothold(),
        &format!("{path}.cur_layer_fh"),
    );
    assert_vec_bits(&snap["rel"], c.rel_pos(), &format!("{path}.rel"));
    assert_vec_bits(&snap["pos"], c.cur_pos(), &format!("{path}.pos"));
    let int_rel = c.int_rel_pos();
    assert_i32(
        &snap["int_rel"].as_array().unwrap()[0],
        int_rel.x as i32,
        &format!("{path}.int_rel.x"),
    );
    assert_i32(
        &snap["int_rel"].as_array().unwrap()[1],
        int_rel.y as i32,
        &format!("{path}.int_rel.y"),
    );
    let int_pos = c.int_cur_pos();
    assert_i32(
        &snap["int_pos"].as_array().unwrap()[0],
        int_pos.x as i32,
        &format!("{path}.int_pos.x"),
    );
    assert_i32(
        &snap["int_pos"].as_array().unwrap()[1],
        int_pos.y as i32,
        &format!("{path}.int_pos.y"),
    );
    assert_vec_bits(&snap["base_pos"], c.base_pos(), &format!("{path}.base_pos"));
    assert_i32(&snap["hp"], c.hp(), &format!("{path}.hp"));
    assert_eq!(
        snap["attack"].as_str().unwrap_or(""),
        c.selected_attack(),
        "{path}.attack"
    );
    assert_bool(&snap["can_move"], c.can_move(), &format!("{path}.can_move"));
    assert_bool(&snap["can_jump"], c.can_jump(), &format!("{path}.can_jump"));
    assert_bool(&snap["can_fly"], c.can_fly(), &format!("{path}.can_fly"));
    assert_bool(
        &snap["can_chase"],
        c.can_chase(),
        &format!("{path}.can_chase"),
    );
    assert_bool(
        &snap["can_attack"],
        c.can_attack(),
        &format!("{path}.can_attack"),
    );
    assert_bool(&snap["can_hit"], c.can_hit(), &format!("{path}.can_hit"));
    assert_bool(&snap["can_die"], c.can_die(), &format!("{path}.can_die"));
    assert_bool(
        &snap["force_stop"],
        c.force_move_stop(),
        &format!("{path}.force_stop"),
    );

    let internals = &snap["internals"];
    assert_i32(
        &internals["f_state"],
        c.f_state() as i32,
        &format!("{path}.f_state"),
    );
    assert_eq!(
        internals["flying_phase_ticks"].as_i64().unwrap(),
        c.flying_phase_time().ticks,
        "{path}.flying_phase_ticks"
    );
    assert_vec_bits(
        &internals["fly_target"],
        c.fly_target_pos(),
        &format!("{path}.fly_target"),
    );
    let expected_fly_fh = internals["fly_target_fh"].as_i64().map(|v| v as i32);
    assert_eq!(
        expected_fly_fh,
        c.fly_target_foothold(),
        "{path}.fly_target_fh"
    );
    assert_bool(
        &internals["finish_fly_x"],
        c.finish_fly_x(),
        &format!("{path}.finish_fly_x"),
    );
    assert_bool(
        &internals["finish_fly_y"],
        c.finish_fly_y(),
        &format!("{path}.finish_fly_y"),
    );
    assert_i32(
        &internals["fly_dir_x"],
        c.fly_to_target_dir_x(),
        &format!("{path}.fly_dir_x"),
    );
    assert_i32(
        &internals["fly_dir_y"],
        c.fly_to_target_dir_y(),
        &format!("{path}.fly_dir_y"),
    );
    assert_i32(
        &internals["min_move_x"],
        c.min_move_pos_x(),
        &format!("{path}.min_move_x"),
    );
    assert_i32(
        &internals["max_move_x"],
        c.max_move_pos_x(),
        &format!("{path}.max_move_x"),
    );
    assert_i32(&internals["speed"], c.speed(), &format!("{path}.speed"));
    assert_i32(
        &internals["fly_speed"],
        c.fly_speed(),
        &format!("{path}.fly_speed"),
    );
    assert_i32(
        &internals["chase_speed"],
        c.chase_speed(),
        &format!("{path}.chase_speed"),
    );
    assert_eq!(
        internals["rest_ticks"].as_i64().unwrap(),
        c.rest_time().ticks,
        "{path}.rest_ticks"
    );
    assert_bits(
        &internals["h_speed"],
        c.h_speed(),
        &format!("{path}.h_speed"),
    );
    assert_bits(
        &internals["v_speed"],
        c.v_speed(),
        &format!("{path}.v_speed"),
    );
    assert_bool(
        &internals["has_move_target"],
        c.has_move_target(),
        &format!("{path}.has_move_target"),
    );
    assert_i32(
        &internals["cur_fh_group"],
        c.cur_foothold_group_id(),
        &format!("{path}.cur_fh_group"),
    );
    assert_i32(
        &internals["cur_layer"],
        c.cur_layer(),
        &format!("{path}.cur_layer"),
    );
    assert_i32(
        &internals["attack_idx"],
        c.attack_idx(),
        &format!("{path}.attack_idx"),
    );
    assert_i32(
        &internals["attack_type"],
        c.attack_type(),
        &format!("{path}.attack_type"),
    );
    assert_i32(
        &internals["inited"],
        c.inited() as i32,
        &format!("{path}.inited"),
    );
    let events = c.drain_events();
    assert_events(&snap["events"], &events, &format!("{path}.events"));
}

fn compare_frame(expected: &Value, c: &BehaviorController, path: &str) {
    assert_i32(&expected["b"], c.b_state() as i32, &format!("{path}.b"));
    assert_i32(&expected["h"], c.h_state() as i32, &format!("{path}.h"));
    assert_i32(&expected["v"], c.v_state() as i32, &format!("{path}.v"));
    assert_bool(&expected["flip"], c.flip_x(), &format!("{path}.flip"));
    assert_i32(
        &expected["cur_fh"],
        c.cur_foothold(),
        &format!("{path}.cur_fh"),
    );
    assert_i32(
        &expected["cur_layer_fh"],
        c.cur_layer_foothold(),
        &format!("{path}.cur_layer_fh"),
    );
    assert_vec_bits(&expected["rel"], c.rel_pos(), &format!("{path}.rel"));
    assert_vec_bits(&expected["pos"], c.cur_pos(), &format!("{path}.pos"));
    assert_eq!(
        expected["rest_ticks"].as_i64().unwrap(),
        c.rest_time().ticks,
        "{path}.rest_ticks"
    );
    assert_bits(
        &expected["h_speed"],
        c.h_speed(),
        &format!("{path}.h_speed"),
    );
    assert_bits(
        &expected["v_speed"],
        c.v_speed(),
        &format!("{path}.v_speed"),
    );
    assert_i32(
        &expected["f_state"],
        c.f_state() as i32,
        &format!("{path}.f_state"),
    );
    assert_bool(
        &expected["finish_fly_x"],
        c.finish_fly_x(),
        &format!("{path}.finish_fly_x"),
    );
    assert_bool(
        &expected["finish_fly_y"],
        c.finish_fly_y(),
        &format!("{path}.finish_fly_y"),
    );
    assert_bool(
        &expected["has_move_target"],
        c.has_move_target(),
        &format!("{path}.has_move_target"),
    );
}

fn run_op(c: &mut BehaviorController, step: &StepInput) {
    match step.op.as_str() {
        "reset" => c.reset(),
        "set_regen" => c.set_regen(),
        "set_idle" => c.set_base_idle(),
        "set_hit" => c.set_hit(),
        "set_died" => c.set_died(step.block.unwrap_or(0) != 0),
        "set_attack" => c.set_attack(),
        "set_chase" => c.set_chase(),
        "recover_hit" => c.recover_hit(),
        "recover_died" => c.recover_died(),
        "end_attack" => c.end_attack(),
        "end_regen" => c.end_regen(),
        "do_damage" => c.do_damage(step.value),
        "enable_movement" => c.enable_movement(step.value.unwrap_or(0) != 0),
        "set_fixed" => c.fixed = step.value.unwrap_or(0) != 0,
        other => panic!("unknown op {other}"),
    }
}

#[test]
fn behavior_matches_csharp_oracle() {
    let cases_val = fixture("behavior_cases.json");
    let expected_val = fixture("behavior.json");
    let cases: CasesRoot = serde_json::from_value(cases_val).expect("cases");
    let expected_cases = expected_val["cases"].as_array().expect("cases array");
    assert_eq!(cases.cases.len(), expected_cases.len(), "case count");

    let mut total_frames = 0;
    let mut total_probes = 0;
    let mut total_steps = 0;

    for (case, expected) in cases.cases.iter().zip(expected_cases) {
        assert_eq!(case.name, expected["name"].as_str().unwrap(), "case name");

        // 입력 발판 → `wz-db::map::Foothold` (그룹은 레이어 내 노드 인덱스).
        let mut footholds: Vec<Foothold> = Vec::new();
        for (layer_idx, layer) in case.layers.iter().enumerate() {
            for (group_idx, group) in layer.iter().enumerate() {
                for fh in group {
                    footholds.push(Foothold {
                        id: fh.id,
                        layer: layer_idx,
                        group: group_idx,
                        x1: fh.x1,
                        y1: fh.y1,
                        x2: fh.x2,
                        y2: fh.y2,
                        prev: fh.prev,
                        next: fh.next,
                        piece: fh.piece,
                    });
                }
            }
        }

        let graph = FootholdGraph::build(&footholds);
        let life = LifeSeed {
            id: case.life.id,
            x: case.life.x,
            y: case.life.y,
            cy: case.life.cy,
            flip: case.life.flip != 0,
            fh: case.life.fh,
            rx0: case.life.rx0,
            rx1: case.life.rx1,
        };
        let mut c = BehaviorController::new(
            &life,
            graph,
            case.movement_enabled != 0,
            case.summoned != 0,
            case.play_regen_motion != 0,
        );
        c.init_random(BehaviorRandom::new(case.seed));
        c.set_animation_list(&case.animations);
        c.set_speed(case.speed[0], case.speed[1], case.speed[2]);
        c.init_fly_state();

        let expected_steps = expected["steps"].as_array().expect("steps");
        assert_eq!(case.script.len() + 1, expected_steps.len(), "step count");
        compare_snapshot(&expected_steps[0], &mut c, &format!("{}.setup", case.name));

        let mut frame_cursor = 0i32;
        for (step_idx, step) in case.script.iter().enumerate() {
            total_steps += 1;
            let expected_step = &expected_steps[step_idx + 1];
            let path = format!("{}.{}[{}]", case.name, step.op, step_idx);
            match step.op.as_str() {
                "run" => {
                    let frames = step.frames.unwrap_or(0);
                    let dt_ms = step.dt_ms.unwrap_or(33);
                    let mut events = Vec::new();
                    for i in 0..frames {
                        c.update(TimeSpan::from_millis(dt_ms as i64));
                        events.extend(c.drain_events());
                        let expected_frames = expected_step["frames"].as_array().unwrap();
                        compare_frame(
                            &expected_frames[i as usize],
                            &c,
                            &format!("{path}.frame{frame_cursor}"),
                        );
                        frame_cursor += 1;
                        total_frames += 1;
                    }
                    assert_events(&expected_step["events"], &events, &format!("{path}.events"));
                }
                "probe" => {
                    total_probes += 1;
                    let pos = step.pos.expect("probe pos");
                    let result = c.has_possible_foothold(
                        Vec2::new(pos[0], pos[1]),
                        step.dir.unwrap_or(0),
                        step.limit_x.unwrap_or(0),
                        step.min_limit_y.unwrap_or(0),
                        step.max_limit_y.unwrap_or(0),
                        step.start_v_speed.unwrap_or(0.0),
                        step.same_group.unwrap_or(0) != 0,
                    );
                    let probe = &expected_step["probe"];
                    assert_bool(&probe["result"], result, &format!("{path}.result"));
                    let epos = probe["pos"].as_array().unwrap();
                    assert_bits(&epos[0], pos[0], &format!("{path}.pos.x"));
                    assert_bits(&epos[1], pos[1], &format!("{path}.pos.y"));
                    assert_i32(&probe["dir"], step.dir.unwrap(), &format!("{path}.dir"));
                    assert_i32(
                        &probe["limit_x"],
                        step.limit_x.unwrap(),
                        &format!("{path}.limit_x"),
                    );
                    assert_i32(
                        &probe["min_limit_y"],
                        step.min_limit_y.unwrap(),
                        &format!("{path}.min_limit_y"),
                    );
                    assert_i32(
                        &probe["max_limit_y"],
                        step.max_limit_y.unwrap(),
                        &format!("{path}.max_limit_y"),
                    );
                    assert_bits(
                        &probe["start_v_speed"],
                        step.start_v_speed.unwrap(),
                        &format!("{path}.start_v_speed"),
                    );
                    assert_events(
                        &expected_step["events"],
                        &c.drain_events(),
                        &format!("{path}.events"),
                    );
                }
                _ => {
                    if step.op == "decide_die" {
                        // 원본 `DecideDie` 반환값은 스냅샷의 hp 로도 검증되지만,
                        // 명시적으로 결과도 대조한다.
                        let returned = c.decide_die();
                        assert_bool(
                            &expected_step["result"]["returned"],
                            returned,
                            &format!("{path}.returned"),
                        );
                        compare_snapshot(expected_step, &mut c, &path);
                        continue;
                    }
                    if step.op == "decide_attack" {
                        let selected = c.decide_attack();
                        if let Some(expected_attack) = expected_step["result"]["returned"].as_str()
                        {
                            assert_eq!(selected, expected_attack, "{path}.returned");
                        }
                        compare_snapshot(expected_step, &mut c, &path);
                        continue;
                    }
                    run_op(&mut c, step);
                    compare_snapshot(expected_step, &mut c, &path);
                }
            }
        }
    }

    eprintln!(
        "behavior parity: {} cases, {} steps, {} frames, {} probes",
        cases.cases.len(),
        total_steps,
        total_frames,
        total_probes
    );
    assert!(total_frames > 2000, "frame coverage too low");
    assert!(total_probes >= 8, "probe coverage too low");
    // enum 값이 원본과 같은지 컴파일 타임에 확인.
    assert_eq!(BaseState::None as i32, -1);
    assert_eq!(HorizontalState::MoveR as i32, 2);
    assert_eq!(VerticalState::Fly as i32, 3);
    assert_eq!(ProvokeState::Chase as i32, 1);
    assert_eq!(StateType::Provoke as i32, 3);
}
