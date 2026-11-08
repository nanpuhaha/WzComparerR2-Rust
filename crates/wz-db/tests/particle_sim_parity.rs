//! `.NET Random` 과 파티클 시뮬레이션을 C# 오라클과 대조한다.
//!
//! 오라클은 배포본 `WzComparerR2.MapRender.dll` 의 실제
//! `Particles.ParticleSystem`/`ParticleEmitter` 를 macOS 에서 직접 실행한
//! 결과다(`tools/csharp-worldmap particlesim`). 하네스는 XNA 수학 타입만
//! 쓰는 생성/적분/회수 경로를 호출하고, 그리기 단계의 색/크기/회전 계산도
//! 원본 private `Lerp`/`CalcAlphaFromPoints` 를 리플렉션으로 호출해 덤프한다.
//!
//! 입력은 `particle_sim_cases.json`, 기대값은 `particle_sim.json` 이다.
//! 모든 float 는 IEEE-754 비트(hex)로 비교한다.

use std::collections::HashMap;

use serde::Deserialize;
use wz_db::dotnet_random::DotNetRandom;
use wz_db::particle::{ParticleDesc, ParticleGravity, ParticleRadius};
use wz_db::particle_sim::{Color, ParticleRandom, ParticleSystem};

// ---------------------------------------------------------------------------
// 입력(cases) 파싱
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct CasesRoot {
    random: Vec<RandomCase>,
    cases: Vec<CaseInput>,
}

#[derive(Deserialize)]
struct RandomCase {
    seed: i32,
}

#[derive(Deserialize)]
struct CaseInput {
    name: String,
    seed: i32,
    dt: f64,
    frames: usize,
    desc: DescInput,
    #[serde(default)]
    emitter: Option<HashMap<String, serde_json::Value>>,
    #[serde(default)]
    groups: Vec<[f32; 2]>,
}

#[derive(Deserialize, Default)]
struct DescInput {
    #[serde(default)]
    total_particle: i32,
    #[serde(default)]
    angle: f32,
    #[serde(default)]
    angle_var: f32,
    #[serde(default)]
    duration: f32,
    #[serde(default)]
    blend_func_src: i32,
    #[serde(default)]
    blend_func_dst: i32,
    #[serde(default)]
    start_color: u32,
    #[serde(default)]
    start_color_var: u32,
    #[serde(default)]
    end_color: u32,
    #[serde(default)]
    end_color_var: u32,
    #[serde(default)]
    middle_point0: i32,
    #[serde(default)]
    middle_point_alpha0: i32,
    #[serde(default)]
    middle_point1: i32,
    #[serde(default)]
    middle_point_alpha1: i32,
    #[serde(default)]
    start_size: f32,
    #[serde(default)]
    start_size_var: f32,
    #[serde(default)]
    end_size: f32,
    #[serde(default)]
    end_size_var: f32,
    #[serde(default)]
    pos_x: f32,
    #[serde(default)]
    pos_y: f32,
    #[serde(default)]
    pos_var_x: f32,
    #[serde(default)]
    pos_var_y: f32,
    #[serde(default)]
    start_spin: f32,
    #[serde(default)]
    start_spin_var: f32,
    #[serde(default)]
    end_spin: f32,
    #[serde(default)]
    end_spin_var: f32,
    #[serde(default)]
    life: f32,
    #[serde(default)]
    life_var: f32,
    #[serde(default)]
    opacity_modify_rgb: i32,
    #[serde(default)]
    position_type: i32,
    #[serde(default)]
    gravity: Option<GravityInput>,
    #[serde(default)]
    radius: Option<RadiusInput>,
}

#[derive(Deserialize, Default)]
struct GravityInput {
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    speed: f32,
    #[serde(default)]
    speed_var: f32,
    #[serde(default)]
    radial_accel: f32,
    #[serde(default)]
    radial_accel_var: f32,
    #[serde(default)]
    tangential_accel: f32,
    #[serde(default)]
    tangential_accel_var: f32,
    #[serde(default)]
    rotation_is_dir: i32,
}

#[derive(Deserialize, Default)]
struct RadiusInput {
    #[serde(default)]
    start_radius: f32,
    #[serde(default)]
    start_radius_var: f32,
    #[serde(default)]
    end_radius: f32,
    #[serde(default)]
    end_radius_var: f32,
    #[serde(default)]
    rotate_per_second: f32,
    #[serde(default)]
    rotate_per_second_var: f32,
}

impl DescInput {
    fn to_desc(&self, name: &str) -> ParticleDesc {
        ParticleDesc {
            name: name.to_string(),
            total_particle: self.total_particle,
            angle: self.angle,
            angle_var: self.angle_var,
            duration: self.duration,
            blend_func_src: self.blend_func_src,
            blend_func_dst: self.blend_func_dst,
            start_color: self.start_color,
            start_color_var: self.start_color_var,
            end_color: self.end_color,
            end_color_var: self.end_color_var,
            middle_point0: self.middle_point0,
            middle_point_alpha0: self.middle_point_alpha0,
            middle_point1: self.middle_point1,
            middle_point_alpha1: self.middle_point_alpha1,
            start_size: self.start_size,
            start_size_var: self.start_size_var,
            end_size: self.end_size,
            end_size_var: self.end_size_var,
            pos_x: self.pos_x,
            pos_y: self.pos_y,
            pos_var_x: self.pos_var_x,
            pos_var_y: self.pos_var_y,
            start_spin: self.start_spin,
            start_spin_var: self.start_spin_var,
            end_spin: self.end_spin,
            end_spin_var: self.end_spin_var,
            gravity: self.gravity.as_ref().map(|g| ParticleGravity {
                x: g.x,
                y: g.y,
                speed: g.speed,
                speed_var: g.speed_var,
                radial_accel: g.radial_accel,
                radial_accel_var: g.radial_accel_var,
                tangential_accel: g.tangential_accel,
                tangential_accel_var: g.tangential_accel_var,
                rotation_is_dir: g.rotation_is_dir != 0,
            }),
            radius: self.radius.as_ref().map(|r| ParticleRadius {
                start_radius: r.start_radius,
                start_radius_var: r.start_radius_var,
                end_radius: r.end_radius,
                end_radius_var: r.end_radius_var,
                rotate_per_second: r.rotate_per_second,
                rotate_per_second_var: r.rotate_per_second_var,
            }),
            life: self.life,
            life_var: self.life_var,
            opacity_modify_rgb: self.opacity_modify_rgb != 0,
            position_type: self.position_type,
            ..Default::default()
        }
    }
}

// ---------------------------------------------------------------------------
// 기대값 파싱
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ExpectedRoot {
    random: Vec<ExpectedRandom>,
    cases: Vec<ExpectedCase>,
}

#[derive(Deserialize)]
struct ExpectedRandom {
    seed: i32,
    next_double: Vec<String>,
    next: Vec<ExpectedNext>,
    ranges: Vec<ExpectedRange>,
    vars: Vec<ExpectedVar>,
}

#[derive(Deserialize)]
struct ExpectedNext {
    max: i32,
    values: Vec<i32>,
}

#[derive(Deserialize)]
struct ExpectedRange {
    min: i32,
    max: i32,
    values: Vec<i32>,
}

#[derive(Deserialize)]
struct ExpectedVar {
    b: String,
    v: String,
    nn: bool,
    values: Vec<String>,
}

#[derive(Deserialize)]
struct ExpectedCase {
    name: String,
    ticks: i64,
    frame_time: String,
    particle_count: i32,
    duration: String,
    gravity: Vec<String>,
    emission_rate: String,
    frames: Vec<Vec<ExpectedGroup>>,
}

#[derive(Deserialize)]
struct ExpectedGroup {
    time: String,
    active: bool,
    count: usize,
    particles: Vec<ExpectedParticle>,
}

#[derive(Deserialize)]
struct ExpectedParticle {
    pos: Vec<String>,
    dir: Vec<String>,
    angle: String,
    start_color: [u8; 4],
    end_color: [u8; 4],
    start_size: String,
    end_size: String,
    start_spin: String,
    end_spin: String,
    life: String,
    time: String,
    normalized_time: String,
    radial_acc: String,
    tangential_acc: String,
    start_radius: String,
    end_radius: String,
    rotate_per_second: String,
    draw: ExpectedDraw,
}

#[derive(Deserialize)]
struct ExpectedDraw {
    color: [u8; 4],
    size: String,
    rotation: String,
}

fn hex_f32(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s.trim_start_matches("0x"), 16).expect("f32 hex"))
}

fn hex_f64(s: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(s.trim_start_matches("0x"), 16).expect("f64 hex"))
}

fn assert_f32(path: &str, expected: f32, actual: f32) {
    assert_eq!(
        expected.to_bits(),
        actual.to_bits(),
        "{path}: expected {expected:?} ({:#010X}), got {actual:?} ({:#010X})",
        expected.to_bits(),
        actual.to_bits()
    );
}

fn load() -> (CasesRoot, ExpectedRoot) {
    let cases: CasesRoot = serde_json::from_str(
        &std::fs::read_to_string("tests/fixtures/particle_sim_cases.json").expect("cases"),
    )
    .expect("parse cases");
    let expected: ExpectedRoot = serde_json::from_str(
        &std::fs::read_to_string("tests/fixtures/particle_sim.json").expect("expected"),
    )
    .expect("parse expected");
    (cases, expected)
}

// ---------------------------------------------------------------------------
// 테스트
// ---------------------------------------------------------------------------

#[test]
fn dotnet_random_matches_oracle() {
    let (cases, expected) = load();
    assert_eq!(cases.random.len(), expected.random.len());
    for (input, exp) in cases.random.iter().zip(expected.random.iter()) {
        assert_eq!(input.seed, exp.seed);

        let mut r = DotNetRandom::new(input.seed);
        for (i, bits) in exp.next_double.iter().enumerate() {
            let got = r.next_double();
            assert_eq!(
                got.to_bits(),
                hex_f64(bits).to_bits(),
                "seed {} next_double[{i}]",
                input.seed
            );
        }

        for spec in &exp.next {
            let mut r = DotNetRandom::new(input.seed);
            for (i, want) in spec.values.iter().enumerate() {
                assert_eq!(
                    r.next(spec.max),
                    *want,
                    "seed {} Next({})[{i}]",
                    input.seed,
                    spec.max
                );
            }
        }

        for spec in &exp.ranges {
            let mut r = DotNetRandom::new(input.seed);
            for (i, want) in spec.values.iter().enumerate() {
                assert_eq!(
                    r.next_range(spec.min, spec.max),
                    *want,
                    "seed {} Next({},{})[{i}]",
                    input.seed,
                    spec.min,
                    spec.max
                );
            }
        }
    }
}

#[test]
fn particle_random_next_var_matches_oracle() {
    let (cases, expected) = load();
    for (input, exp) in cases.random.iter().zip(expected.random.iter()) {
        if exp.vars.is_empty() {
            continue;
        }
        // 하네스와 같이 하나의 Random 을 specs 순서대로 이어서 쓴다.
        let mut r = ParticleRandom::new(input.seed);
        for spec in &exp.vars {
            let base = hex_f32(&spec.b);
            let var = hex_f32(&spec.v);
            for (i, bits) in spec.values.iter().enumerate() {
                let got = r.next_var_f32(base, var, spec.nn);
                assert_eq!(
                    got.to_bits(),
                    hex_f32(bits).to_bits(),
                    "seed {} NextVar({base}, {var}, {})[{i}]",
                    input.seed,
                    spec.nn
                );
            }
        }
    }
}

#[test]
fn particle_simulation_matches_oracle() {
    let (cases, expected) = load();
    assert_eq!(cases.cases.len(), expected.cases.len());

    for (input, exp) in cases.cases.iter().zip(expected.cases.iter()) {
        assert_eq!(input.name, exp.name, "case order");
        assert_eq!(input.frames, exp.frames.len(), "{} frame count", exp.name);
        let desc = input.desc.to_desc(&input.name);

        let mut system = ParticleSystem::new(input.seed);
        system.load_description(&desc);
        if let Some(overrides) = &input.emitter {
            apply_overrides(&mut system, overrides);
        }

        assert_eq!(
            system.particle_count, exp.particle_count,
            "{} count",
            exp.name
        );
        assert_f32(
            &format!("{} duration", exp.name),
            hex_f32(&exp.duration),
            system.duration,
        );
        assert_f32(
            &format!("{} gravity.x", exp.name),
            hex_f32(&exp.gravity[0]),
            system.gravity[0],
        );
        assert_f32(
            &format!("{} gravity.y", exp.name),
            hex_f32(&exp.gravity[1]),
            system.gravity[1],
        );
        assert_f32(
            &format!("{} emission_rate", exp.name),
            hex_f32(&exp.emission_rate),
            system.emitter.emission_rate,
        );

        // 입력 dt 는 TimeSpan 틱으로 양자화된다(하네스와 같은 규칙).
        let elapsed_seconds = exp.ticks as f64 / 10_000_000.0;
        assert_f32(
            &format!("{} time span", exp.name),
            hex_f32(&exp.frame_time),
            elapsed_seconds as f32,
        );
        assert_eq!(
            (input.dt * 10_000_000.0) as i64,
            exp.ticks,
            "{} dt ticks",
            exp.name
        );

        // 원본 PreloadResource 처럼 서브아이템마다 그룹을 만든다.
        let group_count = input.groups.len().max(1);
        let mut groups = Vec::new();
        for _ in 0..group_count {
            let mut group = system.create_group(None);
            group.activate();
            groups.push(group);
        }
        for group in groups {
            system.groups.push(group);
        }

        for (frame, exp_frame) in exp.frames.iter().enumerate() {
            system.update(elapsed_seconds);
            assert_eq!(
                exp_frame.len(),
                system.groups.len(),
                "{} frame {frame} groups",
                exp.name
            );
            for (gi, (exp_group, group)) in exp_frame.iter().zip(system.groups.iter()).enumerate() {
                let path = format!("{} frame {frame} group {gi}", exp.name);
                assert_f32(
                    &format!("{path} group.time"),
                    hex_f32(&exp_group.time),
                    group.time,
                );
                assert_eq!(exp_group.active, group.is_active, "{path} active");
                assert_eq!(exp_group.count, group.particles.len(), "{path} count");
                for (pi, (exp_p, p)) in exp_group
                    .particles
                    .iter()
                    .zip(group.particles.iter())
                    .enumerate()
                {
                    let path = format!("{path} particle {pi}");
                    assert_f32(&format!("{path} pos.x"), hex_f32(&exp_p.pos[0]), p.pos[0]);
                    assert_f32(&format!("{path} pos.y"), hex_f32(&exp_p.pos[1]), p.pos[1]);
                    assert_f32(&format!("{path} dir.x"), hex_f32(&exp_p.dir[0]), p.dir[0]);
                    assert_f32(&format!("{path} dir.y"), hex_f32(&exp_p.dir[1]), p.dir[1]);
                    assert_f32(&format!("{path} angle"), hex_f32(&exp_p.angle), p.angle);
                    assert_eq!(
                        exp_p.start_color,
                        [
                            p.start_color.r,
                            p.start_color.g,
                            p.start_color.b,
                            p.start_color.a
                        ],
                        "{path} start_color"
                    );
                    assert_eq!(
                        exp_p.end_color,
                        [p.end_color.r, p.end_color.g, p.end_color.b, p.end_color.a],
                        "{path} end_color"
                    );
                    assert_f32(
                        &format!("{path} start_size"),
                        hex_f32(&exp_p.start_size),
                        p.start_size,
                    );
                    assert_f32(
                        &format!("{path} end_size"),
                        hex_f32(&exp_p.end_size),
                        p.end_size,
                    );
                    assert_f32(
                        &format!("{path} start_spin"),
                        hex_f32(&exp_p.start_spin),
                        p.start_spin,
                    );
                    assert_f32(
                        &format!("{path} end_spin"),
                        hex_f32(&exp_p.end_spin),
                        p.end_spin,
                    );
                    assert_f32(&format!("{path} life"), hex_f32(&exp_p.life), p.life);
                    assert_f32(&format!("{path} time"), hex_f32(&exp_p.time), p.time);
                    assert_f32(
                        &format!("{path} normalized_time"),
                        hex_f32(&exp_p.normalized_time),
                        p.normalized_time,
                    );
                    assert_f32(
                        &format!("{path} radial_acc"),
                        hex_f32(&exp_p.radial_acc),
                        p.radial_acc,
                    );
                    assert_f32(
                        &format!("{path} tangential_acc"),
                        hex_f32(&exp_p.tangential_acc),
                        p.tangential_acc,
                    );
                    assert_f32(
                        &format!("{path} start_radius"),
                        hex_f32(&exp_p.start_radius),
                        p.start_radius,
                    );
                    assert_f32(
                        &format!("{path} end_radius"),
                        hex_f32(&exp_p.end_radius),
                        p.end_radius,
                    );
                    assert_f32(
                        &format!("{path} rotate_per_second"),
                        hex_f32(&exp_p.rotate_per_second),
                        p.rotate_per_second,
                    );

                    let color = system.particle_color(p);
                    assert_eq!(
                        exp_p.draw.color,
                        [color.r, color.g, color.b, color.a],
                        "{path} draw.color"
                    );
                    assert_f32(
                        &format!("{path} draw.size"),
                        hex_f32(&exp_p.draw.size),
                        system.particle_size(p),
                    );
                    assert_f32(
                        &format!("{path} draw.rotation"),
                        hex_f32(&exp_p.draw.rotation),
                        system.particle_rotation(p),
                    );
                }
            }
        }
    }
}

fn apply_overrides(system: &mut ParticleSystem, overrides: &HashMap<String, serde_json::Value>) {
    let em = &mut system.emitter;
    for (key, value) in overrides {
        let f = value.as_f64().expect("emitter override number") as f32;
        match key.as_str() {
            "angle" => em.angle = f,
            "angle_var" => em.angle_var = f,
            "speed" => em.speed = f,
            "speed_var" => em.speed_var = f,
            "start_radius" => em.start_radius = f,
            "start_radius_var" => em.start_radius_var = f,
            "end_radius" => em.end_radius = f,
            "end_radius_var" => em.end_radius_var = f,
            "rotate_per_second" => em.rotate_per_second = f,
            "rotate_per_second_var" => em.rotate_per_second_var = f,
            "emission_rate" => em.emission_rate = f,
            "life" => em.life = f,
            "life_var" => em.life_var = f,
            "radial_accel" => em.radial_accel = f,
            "radial_accel_var" => em.radial_accel_var = f,
            "tangential_accel" => em.tangential_accel = f,
            "tangential_accel_var" => em.tangential_accel_var = f,
            "rotation_is_dir" => em.rotation_is_dir = f != 0.0,
            other => panic!("unknown emitter override {other}"),
        }
    }
}

#[allow(dead_code)]
fn _color_roundtrip() {
    assert_eq!(
        Color::from_argb(0xAABBCCDD),
        Color::new(0xBB, 0xCC, 0xDD, 0xAA)
    );
}
