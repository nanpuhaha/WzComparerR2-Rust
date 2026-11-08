//! `ParticleSystem` 실제 시뮬레이션 (`ParticleSystem.cs`, `ParticleEmitter.cs`).
//!
//! 원본은 XNA `Vector2`/`Color`/`MathHelper` 만 쓰고 `SpriteBatch` 는 그리기
//! 단계에서만 등장한다. 따라서 생성·적분·회수 로직은 그래픽 장치 없이 그대로
//! 옮길 수 있다. 여기서는 **원본과 같은 순서로 같은 float 연산**을 수행해
//! 프레임별 상태가 비트 단위로 일치하도록 했다.
//!
//! 원본에서 그대로 보존한 특이점:
//!
//! - `CreateEmitter` 의 `RADIUS` 분기가 비어 있다. 즉 `ParticleDesc::radius`
//!   값은 emitter 로 복사되지 않는다(원본 버그). 반경 모드를 시험하려면
//!   [`ParticleEmitter`] 필드를 직접 설정해야 한다.
//! - `UpdateGroup` 의 접선 가속도는 `Vector2.Zero` 로 고정되어 있다
//!   (`tangent not works in the game?`). `Particle::tangential_acc` 는
//!   초기화되지만 적분에는 쓰이지 않는다.
//! - `RotationIsDir` 은 `EndSpin` 대신 **`EndSize`** 를 덮어쓴다(원본 버그).
//! - `Particle::Reset` 은 `Angle` 을 초기화하지 않는다.

use crate::dotnet_random::DotNetRandom;
use crate::particle::ParticleDesc;

/// XNA `Color`(RGBA 바이트).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    /// `new Color(r, g, b, a)` (바이트 생성자).
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// 표준 ARGB(`0xAARRGGBB`) → XNA `Color`.
    pub const fn from_argb(packed: u32) -> Self {
        Self {
            r: ((packed >> 16) & 0xFF) as u8,
            g: ((packed >> 8) & 0xFF) as u8,
            b: (packed & 0xFF) as u8,
            a: ((packed >> 24) & 0xFF) as u8,
        }
    }

    /// `Color.ToVector4()`. 각 성분을 `255f` 로 나눈다.
    pub fn to_vector4(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }

    /// `new Color(float r, float g, float b, float a)`.
    ///
    /// MonoGame 구현과 같이 각 성분을 `[0, 1]` 로 클램프한 뒤 `255f` 를 곱해
    /// **버림**한다.
    pub fn from_f32(r: f32, g: f32, b: f32, a: f32) -> Self {
        let conv = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
        Self {
            r: conv(r),
            g: conv(g),
            b: conv(b),
            a: conv(a),
        }
    }
}

/// 원본 `MathHelper.Lerp(float, float, float)`.
#[inline]
pub fn lerp(v1: f32, v2: f32, amount: f32) -> f32 {
    v1 + (v2 - v1) * amount
}

/// 원본 `MathHelper.ToRadians`.
///
/// MonoGame 구현은 `(float)(degrees * (Math.PI / 180.0))` 로, float 상수를 곱한
/// 뒤 캐스팅하는 것이 아니라 **double 로 곱한 뒤 float 로 좁힌다**. 이 차이가
/// 1 ULP 를 만든다.
#[inline]
pub fn to_radians(degrees: f32) -> f32 {
    (f64::from(degrees) * (std::f64::consts::PI / 180.0)) as f32
}

/// XNA `Vector2.Normalize()` 인스턴스 메서드.
#[inline]
fn normalize(v: [f32; 2]) -> [f32; 2] {
    let val = 1.0f32 / f64::from((v[0] * v[0]) + (v[1] * v[1])).sqrt() as f32;
    [v[0] * val, v[1] * val]
}

/// `ParticleRandom`(원본 `IRandom` 구현)의 재현.
///
/// `NextVar` 의 인자 순서와 단락(short-circuit) 규칙이 RNG 소비 순서를
/// 결정하므로 원본 그대로 유지해야 한다.
#[derive(Debug, Clone)]
pub struct ParticleRandom {
    random: DotNetRandom,
}

impl ParticleRandom {
    pub fn new(seed: i32) -> Self {
        Self {
            random: DotNetRandom::new(seed),
        }
    }

    fn next_min_one_to_one(&mut self) -> f64 {
        self.random.next_double() * 2.0 - 1.0
    }

    /// `NextVar(float baseValue, float varRange, bool nonNegative = false)`.
    pub fn next_var_f32(&mut self, base_value: f32, var_range: f32, non_negative: bool) -> f32 {
        if var_range == 0.0 {
            return base_value;
        }
        let mut val = base_value + (self.next_min_one_to_one() as f32) * var_range;
        if non_negative && val < 0.0 {
            val = 0.0;
        }
        val
    }

    /// `NextVar(int baseValue, int varRange, bool nonNegative = false)`.
    pub fn next_var_i32(&mut self, base_value: i32, var_range: i32, non_negative: bool) -> i32 {
        if var_range == 0 {
            return base_value;
        }
        let mut val = self
            .random
            .next_range(base_value - var_range, base_value + var_range + 1);
        if non_negative && val < 0 {
            val = 0;
        }
        val
    }

    /// `NextVar(Vector2, Vector2)` — x 를 먼저 뽑는다.
    pub fn next_var_vec2(&mut self, base_value: [f32; 2], var_range: [f32; 2]) -> [f32; 2] {
        [
            self.next_var_f32(base_value[0], var_range[0], false),
            self.next_var_f32(base_value[1], var_range[1], false),
        ]
    }

    /// `NextVar(Color, Color)`.
    pub fn next_var_color(&mut self, base_value: Color, var_range: Color) -> Color {
        let base_vec = base_value.to_vector4();
        let var_vec = var_range.to_vector4();
        Color::from_f32(
            self.next_var_f32(base_vec[0], var_vec[0], false),
            self.next_var_f32(base_vec[1], var_vec[1], false),
            self.next_var_f32(base_vec[2], var_vec[2], false),
            self.next_var_f32(base_vec[3], var_vec[3], false),
        )
    }

    /// `Next(maxValue)`.
    pub fn next(&mut self, max_value: i32) -> i32 {
        self.random.next(max_value)
    }

    /// `NextPercent(float percent)`.
    pub fn next_percent(&mut self, percent: f32) -> bool {
        self.random.next_double() < f64::from(percent)
    }
}

/// 파티클 하나의 상태 (`Particle.cs`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Particle {
    pub pos: [f32; 2],
    pub angle: f32,
    pub start_color: Color,
    pub end_color: Color,
    pub start_size: f32,
    pub end_size: f32,
    pub start_spin: f32,
    pub end_spin: f32,
    pub life: f32,

    // gravity
    pub dir: [f32; 2],
    pub radial_acc: f32,
    pub tangential_acc: f32,

    // radius
    pub start_radius: f32,
    pub end_radius: f32,
    pub rotate_per_second: f32,

    // lifecycle
    pub time: f32,
    pub normalized_time: f32,
}

impl Particle {
    /// `Reset()`. 원본은 `Angle` 을 초기화하지 않는다.
    pub fn reset(&mut self) {
        self.pos = [0.0, 0.0];
        self.start_color = Color::default();
        self.end_color = Color::default();
        self.start_size = 0.0;
        self.end_size = 0.0;
        self.start_spin = 0.0;
        self.end_spin = 0.0;
        self.life = 0.0;
        self.dir = [0.0, 0.0];
        self.radial_acc = 0.0;
        self.tangential_acc = 0.0;
        self.start_radius = 0.0;
        self.end_radius = 0.0;
        self.rotate_per_second = 0.0;
        self.time = 0.0;
        self.normalized_time = 0.0;
    }
}

/// `ParticleEmitter` 의 설정값.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticleEmitter {
    pub angle: f32,
    pub angle_var: f32,

    pub start_color: Color,
    pub start_color_var: Color,
    pub end_color: Color,
    pub end_color_var: Color,

    pub start_size: f32,
    pub start_size_var: f32,
    pub end_size: f32,
    pub end_size_var: f32,

    pub pos: [f32; 2],
    pub pos_var: [f32; 2],

    pub start_spin: f32,
    pub start_spin_var: f32,
    pub end_spin: f32,
    pub end_spin_var: f32,

    // gravity
    pub speed: f32,
    pub speed_var: f32,
    pub radial_accel: f32,
    pub radial_accel_var: f32,
    pub tangential_accel: f32,
    pub tangential_accel_var: f32,
    pub rotation_is_dir: bool,

    // radius
    pub start_radius: f32,
    pub start_radius_var: f32,
    pub end_radius: f32,
    pub end_radius_var: f32,
    pub rotate_per_second: f32,
    pub rotate_per_second_var: f32,

    // life
    pub life: f32,
    pub life_var: f32,

    pub emission_rate: f32,
}

impl Default for ParticleEmitter {
    fn default() -> Self {
        Self {
            angle: 0.0,
            angle_var: 0.0,
            start_color: Color::default(),
            start_color_var: Color::default(),
            end_color: Color::default(),
            end_color_var: Color::default(),
            start_size: 0.0,
            start_size_var: 0.0,
            end_size: 0.0,
            end_size_var: 0.0,
            pos: [0.0, 0.0],
            pos_var: [0.0, 0.0],
            start_spin: 0.0,
            start_spin_var: 0.0,
            end_spin: 0.0,
            end_spin_var: 0.0,
            speed: 0.0,
            speed_var: 0.0,
            radial_accel: 0.0,
            radial_accel_var: 0.0,
            tangential_accel: 0.0,
            tangential_accel_var: 0.0,
            rotation_is_dir: false,
            start_radius: 0.0,
            start_radius_var: 0.0,
            end_radius: 0.0,
            end_radius_var: 0.0,
            rotate_per_second: 0.0,
            rotate_per_second_var: 0.0,
            life: 0.0,
            life_var: 0.0,
            // 원본 `ParticleEmitter` 의 초기값.
            emission_rate: 200.0,
        }
    }
}

impl ParticleEmitter {
    /// `Emit()` — 풀에서 꺼내 초기화한다.
    pub fn emit(&self, rand: &mut ParticleRandom, pool: &mut Vec<Particle>) -> Particle {
        let mut particle = pool.pop().unwrap_or_default();
        particle.reset();
        self.init_particle(&mut particle, rand);
        particle
    }

    /// `InitParticle`. RNG 소비 순서가 원본과 같아야 한다.
    fn init_particle(&self, particle: &mut Particle, rand: &mut ParticleRandom) {
        particle.pos = rand.next_var_vec2(self.pos, self.pos_var);
        particle.start_size = rand.next_var_f32(self.start_size, self.start_size_var, true);
        particle.end_size = rand.next_var_f32(self.end_size, self.end_size_var, true);
        particle.start_color = rand.next_var_color(self.start_color, self.start_color_var);
        particle.end_color = rand.next_var_color(self.end_color, self.end_color_var);
        particle.start_spin = rand.next_var_f32(self.start_spin, self.start_spin_var, false);
        particle.end_spin = rand.next_var_f32(self.end_spin, self.end_spin_var, false);

        // 초기 속도 방향.
        let speed = rand.next_var_f32(self.speed, self.speed_var, false);
        let rot_angle = rand.next_var_f32(self.angle, self.angle_var, false);
        let rot = to_radians(rot_angle);
        let dir = [(rot as f64).cos() as f32, -((rot as f64).sin() as f32)];
        particle.dir = [dir[0] * speed, dir[1] * speed];
        if self.rotation_is_dir {
            let delta_spin = particle.end_spin - particle.start_spin;
            particle.start_spin = rot_angle;
            // 원본 버그: EndSpin 이 아니라 EndSize 를 덮어쓴다.
            particle.end_size = rot_angle + delta_spin;
        }

        // 원운동.
        particle.start_radius = rand.next_var_f32(self.start_radius, self.start_radius_var, true);
        particle.end_radius = rand.next_var_f32(self.end_radius, self.end_radius_var, true);
        particle.rotate_per_second =
            rand.next_var_f32(self.rotate_per_second, self.rotate_per_second_var, true);
        particle.angle = rot_angle;

        // 가속도.
        particle.radial_acc = rand.next_var_f32(self.radial_accel, self.radial_accel_var, false);
        particle.tangential_acc =
            rand.next_var_f32(self.tangential_accel, self.tangential_accel_var, false);

        // 수명.
        particle.life = rand.next_var_f32(self.life, self.life_var, true);
    }
}

/// `ParticleSystem+AlphaPoint`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlphaPoint {
    pub time: f32,
    pub alpha: i32,
}

/// 파티클 그룹 (`ParticleGroup`).
#[derive(Debug, Clone, PartialEq)]
pub struct ParticleGroup {
    pub name: Option<String>,
    pub particles: Vec<Particle>,
    pub position: [f32; 2],
    pub time: f32,
    pub is_active: bool,
}

impl ParticleGroup {
    pub fn new(name: Option<String>) -> Self {
        Self {
            name,
            particles: Vec::new(),
            position: [0.0, 0.0],
            time: 0.0,
            is_active: false,
        }
    }

    /// `Active()`.
    pub fn activate(&mut self) {
        self.is_active = true;
        self.time = 0.0;
    }
}

/// `ParticleSystem`.
#[derive(Debug, Clone)]
pub struct ParticleSystem {
    pub rand: ParticleRandom,
    pub particle_pool: Vec<Particle>,
    pub emitter: ParticleEmitter,
    pub groups: Vec<ParticleGroup>,

    pub particle_count: i32,
    pub duration: f32,
    pub gravity: [f32; 2],
    pub opacity_modify_rgb: bool,
    pub blend_func_src: i32,
    pub blend_func_dst: i32,

    alpha_points: Vec<AlphaPoint>,
}

impl ParticleSystem {
    /// 고정 시드로 시스템을 만든다. 원본은 공유 `IRandom` 을 받는다.
    pub fn new(seed: i32) -> Self {
        Self {
            rand: ParticleRandom::new(seed),
            particle_pool: Vec::new(),
            emitter: ParticleEmitter::default(),
            groups: Vec::new(),
            particle_count: 0,
            duration: 0.0,
            gravity: [0.0, 0.0],
            opacity_modify_rgb: false,
            blend_func_src: 0,
            blend_func_dst: 0,
            alpha_points: Vec::new(),
        }
    }

    pub fn alpha_points(&self) -> &[AlphaPoint] {
        &self.alpha_points
    }

    /// `LoadDescription`.
    pub fn load_description(&mut self, desc: &ParticleDesc) {
        self.particle_count = desc.total_particle;
        self.duration = desc.duration;
        self.opacity_modify_rgb = desc.opacity_modify_rgb;
        if let Some(g) = &desc.gravity {
            self.gravity = [g.x, g.y];
        }
        let mut alpha_points = Vec::new();
        if desc.middle_point0 > 0 {
            alpha_points.push(AlphaPoint {
                time: desc.middle_point0 as f32 / 100.0,
                alpha: desc.middle_point_alpha0,
            });
        }
        if desc.middle_point1 > 0 {
            alpha_points.push(AlphaPoint {
                time: desc.middle_point1 as f32 / 100.0,
                alpha: desc.middle_point_alpha1,
            });
        }
        self.alpha_points = alpha_points;
        self.blend_func_src = desc.blend_func_src;
        self.blend_func_dst = desc.blend_func_dst;
        self.create_emitter(desc);
    }

    /// `CreateEmitter`.
    fn create_emitter(&mut self, desc: &ParticleDesc) {
        self.emitter = ParticleEmitter {
            angle: desc.angle,
            angle_var: desc.angle_var,
            start_color: Color::from_argb(desc.start_color),
            start_color_var: Color::from_argb(desc.start_color_var),
            end_color: Color::from_argb(desc.end_color),
            end_color_var: Color::from_argb(desc.end_color_var),
            start_size: desc.start_size,
            start_size_var: desc.start_size_var,
            end_size: desc.end_size,
            end_size_var: desc.end_size_var,
            pos: [desc.pos_x, desc.pos_y],
            pos_var: [desc.pos_var_x, desc.pos_var_y],
            start_spin: desc.start_spin,
            start_spin_var: desc.start_spin_var,
            end_spin: desc.end_spin,
            end_spin_var: desc.end_spin_var,
            ..ParticleEmitter::default()
        };
        if let Some(g) = &desc.gravity {
            self.emitter.speed = g.speed;
            self.emitter.speed_var = g.speed_var;
            self.emitter.radial_accel = g.radial_accel;
            self.emitter.radial_accel_var = g.radial_accel_var;
            self.emitter.tangential_accel = g.tangential_accel;
            self.emitter.tangential_accel_var = g.tangential_accel_var;
            self.emitter.rotation_is_dir = g.rotation_is_dir;
        }
        if desc.radius.is_some() {
            // 원본은 이 분기가 비어 있다. RADIUS desc 는 emitter 로 복사되지
            // 않는다 — 그래서 반경 모드는 desc 만으로는 동작하지 않는다.
        }
        self.emitter.life = desc.life;
        self.emitter.life_var = desc.life_var;

        // 발사율 계산.
        if desc.duration > 0.0 {
            self.emitter.emission_rate = desc.total_particle as f32 / desc.duration.min(1.0);
        } else {
            let life_min = (desc.life - desc.life_var).max(0.0);
            let life_max = (desc.life + desc.life_var).max(0.0);
            let mut life = (life_min + life_max) / 2.0;
            if life <= 0.0 {
                life = 1.0;
            }
            self.emitter.emission_rate = desc.total_particle as f32 / life;
        }
    }

    /// `CreateGroup`.
    pub fn create_group(&mut self, name: Option<String>) -> ParticleGroup {
        let mut group = ParticleGroup::new(name);
        group.particles.reserve(self.particle_count.max(0) as usize);
        group
    }

    /// `Update`.
    pub fn update(&mut self, elapsed_seconds: f64) {
        for index in 0..self.groups.len() {
            self.update_group(index, elapsed_seconds);
        }
    }

    /// `UpdateGroup`.
    pub fn update_group(&mut self, index: usize, elapsed_seconds: f64) {
        let time = elapsed_seconds as f32;

        if self.groups[index].is_active {
            if self.groups[index].particles.len() < self.particle_count.max(0) as usize {
                let emit_count = self.emitter.emission_rate * time;
                let mut count = emit_count as i32;
                if self.rand.next_percent(emit_count % 1.0) {
                    count += 1;
                }
                let remaining = self.particle_count - self.groups[index].particles.len() as i32;
                count = count.min(remaining);
                for _ in 0..count {
                    let emitter = self.emitter.clone();
                    let p = emitter.emit(&mut self.rand, &mut self.particle_pool);
                    if p.life <= 0.0 {
                        continue;
                    }
                    self.groups[index].particles.push(p);
                }
            }

            if self.duration > 0.0 {
                self.groups[index].time += time;
                if self.groups[index].time > self.duration {
                    self.groups[index].is_active = false;
                }
            }
        }

        if self.groups[index].particles.is_empty() {
            return;
        }

        let gravity = self.gravity;
        for p in self.groups[index].particles.iter_mut() {
            p.time += time;
            p.normalized_time = if p.life <= 0.0 { 0.0 } else { p.time / p.life };
            if p.normalized_time >= 1.0 {
                continue;
            }

            let mut acc_dir = p.pos;
            if acc_dir != [0.0, 0.0] {
                acc_dir = normalize(acc_dir);
            }
            let radial = [acc_dir[0] * p.radial_acc, acc_dir[1] * p.radial_acc];
            // tangent 는 원본에서 항상 0 이다.
            let acc = [gravity[0] + radial[0], gravity[1] + radial[1]];
            p.dir[0] += acc[0] * time;
            p.dir[1] += acc[1] * time;
            p.pos[0] += p.dir[0] * time;
            p.pos[1] += p.dir[1] * time;

            p.angle += p.rotate_per_second * time;
            let rad = lerp(p.start_radius, p.end_radius, p.normalized_time);
            if rad > 0.0 {
                let radian = to_radians(p.angle);
                acc_dir = [(radian as f64).cos() as f32, (radian as f64).sin() as f32];
                p.pos[0] += acc_dir[0] * rad * time;
                p.pos[1] += acc_dir[1] * rad * time;
            }
        }

        // 회수.
        let mut i = 0;
        while i < self.groups[index].particles.len() {
            if self.groups[index].particles[i].normalized_time >= 1.0 {
                let particle = self.groups[index].particles.remove(i);
                self.particle_pool.push(particle);
            } else {
                i += 1;
            }
        }
    }

    /// `DrawGroup` 의 색 계산(알파 재계산 + `OpacityModifyRGB` 포함).
    pub fn particle_color(&self, p: &Particle) -> Color {
        let mut color = lerp_color(p.start_color, p.end_color, p.normalized_time);
        if !self.alpha_points.is_empty() {
            color.a = self.calc_alpha_from_points(p) as u8;
        }
        if self.opacity_modify_rgb && color.r == 0 && color.g == 0 && color.b == 0 {
            color.r = color.a;
            color.g = color.a;
            color.b = color.a;
        }
        color
    }

    /// `DrawGroup` 의 크기 보간.
    pub fn particle_size(&self, p: &Particle) -> f32 {
        lerp(p.start_size, p.end_size, p.normalized_time)
    }

    /// `DrawGroup` 의 회전(라디안).
    pub fn particle_rotation(&self, p: &Particle) -> f32 {
        to_radians(lerp(p.start_spin, p.end_spin, p.normalized_time))
    }

    fn calc_alpha_from_points(&self, p: &Particle) -> i32 {
        let points = &self.alpha_points;
        let time = p.normalized_time;
        if time < points[0].time {
            return lerp_int(
                i32::from(p.start_color.a),
                points[0].alpha,
                0.0,
                points[0].time,
                time,
            );
        }
        for i in 1..points.len() {
            if time < points[i].time {
                return lerp_int(
                    points[i - 1].alpha,
                    points[i].alpha,
                    points[i - 1].time,
                    points[i].time,
                    time,
                );
            }
        }
        let last = points[points.len() - 1];
        lerp_int(last.alpha, i32::from(p.end_color.a), last.time, 1.0, time)
    }
}

/// `ParticleSystem.Lerp(Color, Color, float)` — 성분별 `(byte)` 버림.
fn lerp_color(color1: Color, color2: Color, amount: f32) -> Color {
    Color {
        r: lerp(f32::from(color1.r), f32::from(color2.r), amount) as u8,
        g: lerp(f32::from(color1.g), f32::from(color2.g), amount) as u8,
        b: lerp(f32::from(color1.b), f32::from(color2.b), amount) as u8,
        a: lerp(f32::from(color1.a), f32::from(color2.a), amount) as u8,
    }
}

/// `ParticleSystem.Lerp(int, int, float, float, float)`.
fn lerp_int(int1: i32, int2: i32, from: f32, to: f32, value: f32) -> i32 {
    if from == to {
        return int2;
    }
    let amount = (value - from) / (to - from);
    lerp(int1 as f32, int2 as f32, amount) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particle::{ParticleGravity, ParticleRadius};

    fn gravity_desc() -> ParticleDesc {
        ParticleDesc {
            name: "test".into(),
            total_particle: 12,
            angle: 90.0,
            angle_var: 30.0,
            start_color: 0xC8_64_32_FF,
            start_color_var: 0x10_10_10_00,
            end_color: 0x0A_14_1E_00,
            start_size: 40.0,
            start_size_var: 6.0,
            end_size: 80.0,
            end_size_var: 5.0,
            pos_x: 5.0,
            pos_y: -3.0,
            pos_var_x: 2.0,
            pos_var_y: 4.0,
            end_spin: 90.0,
            life: 1.5,
            life_var: 0.2,
            middle_point0: 50,
            middle_point_alpha0: 128,
            gravity: Some(ParticleGravity {
                y: 100.0,
                speed: 120.0,
                speed_var: 20.0,
                radial_accel: 5.0,
                radial_accel_var: 1.0,
                tangential_accel: 7.0,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn run(desc: &ParticleDesc, seed: i32, frames: usize, dt: f64) -> Vec<Vec<Particle>> {
        let mut system = ParticleSystem::new(seed);
        system.load_description(desc);
        let mut group = system.create_group(Some("0".into()));
        group.activate();
        system.groups.push(group);
        let mut out = Vec::new();
        for _ in 0..frames {
            system.update(dt);
            out.push(system.groups[0].particles.clone());
        }
        out
    }

    #[test]
    fn emission_and_integration_are_deterministic() {
        let desc = gravity_desc();
        let a = run(&desc, 12345, 30, 1.0 / 60.0);
        let b = run(&desc, 12345, 30, 1.0 / 60.0);
        assert_eq!(a, b);
        assert!(!a.last().unwrap().is_empty());
        // 수명이 끝난 파티클은 회수된다.
        let long = run(&desc, 12345, 400, 1.0 / 60.0);
        assert!(long.last().unwrap().len() <= 12);
    }

    #[test]
    fn tangential_accel_is_not_integrated() {
        let mut with_tangent = gravity_desc();
        with_tangent.gravity.as_mut().unwrap().tangential_accel = 50.0;
        let mut without = gravity_desc();
        without.gravity.as_mut().unwrap().tangential_accel = 0.0;
        // RNG 소비는 동일하므로 위치/속도도 같아야 한다.
        let a = run(&with_tangent, 9, 20, 1.0 / 60.0);
        let b = run(&without, 9, 20, 1.0 / 60.0);
        for (fa, fb) in a.iter().zip(b.iter()) {
            assert_eq!(fa.len(), fb.len());
            for (pa, pb) in fa.iter().zip(fb.iter()) {
                assert_eq!(pa.pos, pb.pos);
                assert_eq!(pa.dir, pb.dir);
                assert_eq!(pa.normalized_time, pb.normalized_time);
            }
        }
    }

    #[test]
    fn radius_mode_moves_particles_in_a_circle() {
        let mut desc = gravity_desc();
        desc.gravity = None;
        desc.angle = 0.0;
        desc.angle_var = 0.0;
        let mut system = ParticleSystem::new(3);
        system.load_description(&desc);
        // 원본 버그 때문에 desc.Radius 는 복사되지 않는다. 직접 설정한다.
        system.emitter.start_radius = 50.0;
        system.emitter.end_radius = 50.0;
        system.emitter.rotate_per_second = 90.0;
        let mut group = system.create_group(None);
        group.activate();
        system.groups.push(group);
        for _ in 0..60 {
            system.update(1.0 / 60.0);
        }
        let p = &system.groups[0].particles[0];
        assert!(p.pos != [0.0, 0.0]);
        assert!(p.angle > 0.0);
    }

    #[test]
    fn emitter_ignores_radius_desc_like_original() {
        let mut desc = gravity_desc();
        desc.radius = Some(ParticleRadius {
            start_radius: 50.0,
            end_radius: 100.0,
            rotate_per_second: 90.0,
            ..Default::default()
        });
        let mut system = ParticleSystem::new(1);
        system.load_description(&desc);
        assert_eq!(system.emitter.start_radius, 0.0);
        assert_eq!(system.emitter.end_radius, 0.0);
        assert_eq!(system.emitter.rotate_per_second, 0.0);
    }

    #[test]
    fn finite_duration_deactivates_group() {
        let mut desc = gravity_desc();
        desc.duration = 0.25;
        let mut system = ParticleSystem::new(5);
        system.load_description(&desc);
        let mut group = system.create_group(None);
        group.activate();
        system.groups.push(group);
        system.update(0.3);
        assert!(!system.groups[0].is_active);
    }

    #[test]
    fn color_interpolation_is_byte_truncated() {
        let p = Particle {
            start_color: Color::new(0, 0, 0, 255),
            end_color: Color::new(255, 255, 255, 0),
            normalized_time: 0.5,
            ..Default::default()
        };
        let mut system = ParticleSystem::new(0);
        system.particle_count = 0;
        assert_eq!(system.particle_color(&p), Color::new(127, 127, 127, 127));
    }
}
