//! `BehaviorController.cs`(1,630줄) 순수 상태 머신/이동 계산 포트.
//!
//! 원본은 `LifeItem`/`FootholdManager`/`IRandom`/XNA `Vector2`·`Rectangle` 만
//! 쓰고, 그리기(`SpriteBatch`)나 사운드 재생은 컨트롤러 밖(StateMachineAnimator,
//! `LifeItem.ItemView`)에서 처리한다. 그래서 상태 전이·속도/중력/점프/비행·
//! 발판 충돌 계산은 **게임/렌더와 무관한 순수 계산**으로 옮길 수 있다.
//!
//! 여기서는 다음만 대체했다.
//! - `LifeItem` (WZ 노드/애니메이터 포함) → [`LifeSeed`] (원본이 읽는 필드만)
//! - `FootholdManager`/`FootholdGroup`/`FootholdItem` → [`FootholdGraph`]
//!   (원본과 같은 그룹 인덱스/영역/prev·next 링크 계산을 재현)
//! - `IRandom`(내부 `ParticleRandom`) → [`BehaviorRandom`] ([`DotNetRandom`] 기반)
//! - C# 이벤트(`StateChanged`/`LayerChanged`/`MobHit`) → [`BehaviorEvent`] 큐
//! - XNA `Vector2`/`Rectangle` → [`Vec2`]/[`RectI`] (연산 순서는 원본과 동일)
//!
//! 애니메이션 이름 목록만 [`BehaviorController::set_animation_list`] 로 받아
//! `move`/`jump`/`fly`/`chase`/`attack*`/`skill*` 존재 여부를 판정한다. 이는
//! 순수 문자열 판정이라 렌더 의존이 아니다.
//!
//! 오라클: `tools/csharp-worldmap behavior` 는 배포본
//! `WzComparerR2.MapRender.dll` 의 **실제 `BehaviorController`** 를 macOS 에서
//! 직접 인스턴스화해 상태 시퀀스/프레임/`HasPossibleFoothold` 를 캡처한다.
//! `crates/wz-db/tests/behavior_parity.rs` 가 이 구현과 비트 단위로 비교한다.

use std::collections::{HashMap, HashSet};

use crate::dotnet_random::DotNetRandom;
use crate::map::Foothold;
use crate::map_ui::RectI;

// ── XNA 대응 타입 ────────────────────────────────────────────────────

/// XNA `Vector2` 대응. 연산 순서를 원본과 같게 유지한다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl std::ops::Add for Vec2 {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

/// C# `TimeSpan` 대응 (100ns tick).
///
/// `restTime -= elapsedTime` 처럼 음수가 되므로 `std::time::Duration` 대신
/// 부호 있는 tick 을 쓴다. `TimeSpan.FromSeconds` 는 원본과 같이 **버림**한다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimeSpan {
    pub ticks: i64,
}

impl TimeSpan {
    pub const ZERO: Self = Self { ticks: 0 };
    const TICKS_PER_SECOND: f64 = 10_000_000.0;

    pub const fn from_millis(millis: i64) -> Self {
        Self {
            ticks: millis * 10_000,
        }
    }

    /// `TimeSpan.FromSeconds(double)` — `(long)(value * 10_000_000)` (0 방향 버림).
    pub fn from_seconds(seconds: f64) -> Self {
        Self {
            ticks: (seconds * Self::TICKS_PER_SECOND) as i64,
        }
    }

    pub fn total_seconds(self) -> f64 {
        self.ticks as f64 / Self::TICKS_PER_SECOND
    }
}

impl std::ops::Sub for TimeSpan {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self {
            ticks: self.ticks - rhs.ticks,
        }
    }
}

impl std::ops::Add for TimeSpan {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self {
            ticks: self.ticks + rhs.ticks,
        }
    }
}

// C# `Math.Min/Max(float, float)`: NaN 이면 NaN 을 돌려준다.
#[inline]
fn fmin(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a <= b {
        a
    } else {
        b
    }
}

#[inline]
fn fmax(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a >= b {
        a
    } else {
        b
    }
}

/// `MathHelper.Clamp(float, float, float)` — max 를 먼저, 그 다음 min.
#[inline]
fn clamp(value: f32, min: f32, max: f32) -> f32 {
    let value = if value > max { max } else { value };
    if value < min {
        min
    } else {
        value
    }
}

fn rect_union(a: RectI, b: RectI) -> RectI {
    let x = i32::min(a.x, b.x);
    let y = i32::min(a.y, b.y);
    RectI::new(
        x,
        y,
        i32::max(a.right(), b.right()) - x,
        i32::max(a.bottom(), b.bottom()) - y,
    )
}

fn rect_candidate(area: RectI, pos1: Vec2, pos2: Vec2, margin: i32) -> bool {
    // C#: (int)Math.Min(...) 는 0 방향 버림. Rust `as i32` 와 같다.
    let x = fmin(pos1.x, pos2.x) as i32 - margin;
    let y = fmin(pos1.y, pos2.y) as i32 - margin;
    let w = (pos1.x - pos2.x).abs() as i32 + 2 * margin;
    let h = (pos1.y - pos2.y).abs() as i32 + 2 * margin;
    area.intersects(&RectI::new(x, y, w, h))
}

fn ccw(a: Vec2, b: Vec2, c: Vec2) -> i32 {
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area > 0.0 {
        1
    } else if area < 0.0 {
        -1
    } else {
        0
    }
}

fn on_segment(a: Vec2, b: Vec2, c: Vec2) -> bool {
    fmin(a.x, b.x) <= c.x && c.x <= fmax(a.x, b.x) && fmin(a.y, b.y) <= c.y && c.y <= fmax(a.y, b.y)
}

/// `FootholdManager.intersects` (CCW 기반 선분 교차, 끝점 포함).
fn segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2, on_segment_end: bool) -> bool {
    let ab_c = ccw(a, b, c);
    let ab_d = ccw(a, b, d);
    let cd_a = ccw(c, d, a);
    let cd_b = ccw(c, d, b);

    if ab_c * ab_d < 0 && cd_a * cd_b < 0 {
        return true;
    }
    if !on_segment_end {
        return false;
    }
    if ab_c == 0 && on_segment(a, b, c) {
        return true;
    }
    if ab_d == 0 && on_segment(a, b, d) {
        return true;
    }
    if cd_a == 0 && on_segment(c, d, a) {
        return true;
    }
    if cd_b == 0 && on_segment(c, d, b) {
        return true;
    }
    false
}

// ── 상태 enum (원본 값 유지) ─────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum BaseState {
    None = -1,
    #[default]
    Regen = 0,
    Idle = 1,
    Hit = 2,
    Died = 3,
    Attack = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum HorizontalState {
    #[default]
    Stop = 0,
    MoveL = 1,
    MoveR = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum VerticalState {
    #[default]
    Stop = 0,
    Jump = 1,
    Fall = 2,
    Fly = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum ProvokeState {
    #[default]
    None = 0,
    Chase = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum StateType {
    #[default]
    Base = 0,
    Horizontal = 1,
    Vertical = 2,
    Provoke = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum FlyingState {
    #[default]
    Start = 0,
    Idle = 1,
    FlyToTarget = 2,
    NoTarget = 3,
}

pub const INIT_STATE_ALL: u32 = 1 | 2 | 4 | 8;

// ── 라이프 시드 (LifeItem 최소 대체) ─────────────────────────────────

/// 원본 `LifeItem` 중 `BehaviorController` 가 읽는 필드만 담는다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LifeSeed {
    pub id: i32,
    pub x: i32,
    pub y: i32,
    /// C# `LifeItem.Cy` — 컨트롤러 기준 y (`basePos.Y`).
    pub cy: i32,
    pub flip: bool,
    /// C# `LifeItem.Fh` — 초기 발판 ID.
    pub fh: i32,
    pub rx0: Option<i32>,
    pub rx1: Option<i32>,
}

impl LifeSeed {
    /// `wz-db::map::MapLife` → 시드. `id` 는 10진 문자열이며 파싱 실패 시 0.
    pub fn from_map_life(life: &crate::map::MapLife) -> Self {
        Self {
            id: life.id.parse().unwrap_or(0),
            x: life.x,
            y: life.y,
            cy: life.cy,
            flip: life.flip,
            fh: life.fh,
            rx0: life.rx0,
            rx1: life.rx1,
        }
    }
}

// ── 발판 그래프 (FootholdManager 최소 대체) ──────────────────────────

/// `FootholdItem` + `FootholdManager` 가 계산해 두는 파생 필드.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FootholdEntry {
    pub id: i32,
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub prev: i32,
    pub next: i32,
    /// C# `Vertical` — x1 == x2.
    pub vertical: bool,
    /// C# `Flat` — y1 == y2.
    pub flat: bool,
    /// C# `Reversed` — x1 > x2.
    pub reversed: bool,
    /// C# `FootholdArea` — `(min x, min y, |dx|, |dy|)`.
    pub area: RectI,
    pub group_index: i32,
    pub layer_level: i32,
    pub prev_fh: Option<i32>,
    pub next_fh: Option<i32>,
}

impl FootholdEntry {
    /// C# `IsWall => Vertical || Reversed`.
    #[inline]
    pub fn is_wall(&self) -> bool {
        self.vertical || self.reversed
    }
}

/// 원본 `FootholdGroup`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FootholdGroup {
    pub index: i32,
    pub footholds: Vec<i32>,
    pub group_area: RectI,
}

/// 원본 `FootholdManager` 의 읽기 전용 계산 그래프.
///
/// 입력 `Foothold` 목록의 순서를 유지하며, 연속된 `(layer, group)` 구간을
/// 하나의 그룹으로 묶고 C# `MapData.LoadFoothold` 처럼 **전역 그룹 인덱스**를
/// 증가시킨다. `prev`/`next` 링크는 같은 레이어 전체 → 전체 발판 순으로
/// 해석한다 (`FootholdGroup.Build`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FootholdGraph {
    entries: Vec<FootholdEntry>,
    groups: Vec<FootholdGroup>,
    by_id: HashMap<i32, usize>,
    group_by_index: HashMap<i32, usize>,
    /// 원본 `FootholdManager.Area` (그룹 영역 합집합).
    pub area: RectI,
}

impl FootholdGraph {
    /// 발판 목록으로 그래프를 만든다.
    pub fn build(footholds: &[Foothold]) -> Self {
        // 1) 연속 (layer, group) 런을 전역 그룹으로 묶는다.
        let mut group_ranges: Vec<((usize, usize), Vec<&Foothold>)> = Vec::new();
        for fh in footholds {
            let key = (fh.layer, fh.group);
            match group_ranges.last_mut() {
                Some((last_key, items)) if *last_key == key => items.push(fh),
                _ => group_ranges.push((key, vec![fh])),
            }
        }

        let mut entries: Vec<FootholdEntry> = Vec::with_capacity(footholds.len());
        let mut groups: Vec<FootholdGroup> = Vec::with_capacity(group_ranges.len());

        for (group_index, ((layer, _), items)) in group_ranges.iter().enumerate() {
            let group_index = group_index as i32;
            let mut group_area = RectI::new(0, 0, 0, 0);
            let mut first = true;
            let mut ids = Vec::with_capacity(items.len());
            for fh in items {
                let area = RectI::new(
                    i32::min(fh.x1, fh.x2),
                    i32::min(fh.y1, fh.y2),
                    (fh.x2 - fh.x1).abs(),
                    (fh.y2 - fh.y1).abs(),
                );
                if first || group_area == RectI::new(0, 0, 0, 0) {
                    group_area = area;
                    first = false;
                } else {
                    group_area = rect_union(group_area, area);
                }
                ids.push(fh.id);
                entries.push(FootholdEntry {
                    id: fh.id,
                    x1: fh.x1,
                    y1: fh.y1,
                    x2: fh.x2,
                    y2: fh.y2,
                    prev: fh.prev,
                    next: fh.next,
                    vertical: fh.x1 == fh.x2,
                    flat: fh.y1 == fh.y2,
                    reversed: fh.x1 > fh.x2,
                    area,
                    group_index,
                    layer_level: *layer as i32,
                    prev_fh: None,
                    next_fh: None,
                });
            }
            groups.push(FootholdGroup {
                index: group_index,
                footholds: ids,
                group_area,
            });
        }

        let mut graph = FootholdGraph {
            entries,
            groups,
            by_id: HashMap::new(),
            group_by_index: HashMap::new(),
            area: RectI::new(0, 0, 0, 0),
        };

        for (i, entry) in graph.entries.iter().enumerate() {
            graph.by_id.insert(entry.id, i);
        }
        for group in &graph.groups {
            graph
                .group_by_index
                .insert(group.index, group.index as usize);
        }

        // 2) `FootholdManager.Area` — 그룹 영역을 추가 순서대로 합집합.
        let mut area = RectI::new(0, 0, 0, 0);
        for group in &graph.groups {
            if area == RectI::new(0, 0, 0, 0) {
                area = group.group_area;
            } else {
                area = rect_union(area, group.group_area);
            }
        }
        graph.area = area;

        // 3) prev/next 링크: 같은 레이어 우선, 없으면 전체.
        let mut by_layer: HashMap<usize, HashMap<i32, usize>> = HashMap::new();
        for (i, entry) in graph.entries.iter().enumerate() {
            by_layer
                .entry(entry.layer_level as usize)
                .or_default()
                .insert(entry.id, i);
        }
        let mut links: Vec<(Option<i32>, Option<i32>)> = Vec::with_capacity(graph.entries.len());
        for entry in &graph.entries {
            let resolve = |id: i32| -> Option<i32> {
                if id == 0 {
                    return None;
                }
                by_layer
                    .get(&(entry.layer_level as usize))
                    .and_then(|m| m.get(&id))
                    .or_else(|| graph.by_id.get(&id))
                    .map(|&i| graph.entries[i].id)
            };
            links.push((resolve(entry.prev), resolve(entry.next)));
        }
        for (entry, (prev, next)) in graph.entries.iter_mut().zip(links) {
            entry.prev_fh = prev;
            entry.next_fh = next;
        }

        graph
    }

    pub fn get(&self, id: i32) -> Option<&FootholdEntry> {
        self.by_id.get(&id).map(|&i| &self.entries[i])
    }

    pub fn get_group(&self, index: i32) -> Option<&FootholdGroup> {
        self.group_by_index.get(&index).map(|&i| &self.groups[i])
    }

    pub fn groups(&self) -> &[FootholdGroup] {
        &self.groups
    }

    /// C# `GetGroupIndexByFootholdIndex`.
    pub fn group_index_by_foothold_index(&self, id: i32) -> i32 {
        self.get(id).map(|e| e.group_index).unwrap_or(-1)
    }

    /// C# `GetLayerByFoothold(FootholdItem)` — null 이면 -1.
    pub fn layer_by_foothold(&self, id: Option<i32>) -> i32 {
        id.and_then(|i| self.get(i))
            .map(|e| e.layer_level)
            .unwrap_or(-1)
    }

    /// C# `GetYOnFoothold`.
    pub fn y_on_foothold(&self, fh: &FootholdEntry, x: f32) -> i32 {
        if !fh.vertical {
            let dx = (fh.x2 - fh.x1) as f32;
            let t = (x - fh.x1 as f32) / dx;
            (fh.y1 as f32 + (fh.y2 - fh.y1) as f32 * t) as i32
        } else {
            i32::min(fh.y1, fh.y2)
        }
    }
}

// ── 고정 시드 난수 ───────────────────────────────────────────────────

/// 원본 `ParticleRandom`(=`IRandom`) 전사.
///
/// `new Random(seed)` 는 [`DotNetRandom`] 이 재현한다. C# 하네스도 같은
/// `new Random(seed)` 를 쓰므로 두 구현이 같은 수열을 소비한다.
#[derive(Debug, Clone)]
pub struct BehaviorRandom {
    pub random: DotNetRandom,
}

impl BehaviorRandom {
    pub fn new(seed: i32) -> Self {
        Self {
            random: DotNetRandom::new(seed),
        }
    }

    fn next_min_one_to_one(&mut self) -> f64 {
        self.random.next_double() * 2.0 - 1.0
    }

    /// `IRandom.NextVar(float, float, bool)`.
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

    /// `IRandom.NextVar(int, int, bool)`.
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

    /// `IRandom.Next(int)`.
    pub fn next(&mut self, max_value: i32) -> i32 {
        self.random.next(max_value)
    }

    /// `IRandom.NextPercent(float)`.
    pub fn next_percent(&mut self, percent: f32) -> bool {
        self.random.next_double() < f64::from(percent)
    }
}

// ── 이벤트 ───────────────────────────────────────────────────────────

/// C# `StateChanged`/`LayerChanged`/`MobHit` 이벤트의 값 표현.
#[derive(Debug, Clone, PartialEq)]
pub enum BehaviorEvent {
    StateChanged {
        state_type: StateType,
        /// 변경 전 상태의 원본 정수값 (BaseState 는 -1 포함).
        prev: i32,
        b: BaseState,
        h: HorizontalState,
        v: VerticalState,
        p: ProvokeState,
    },
    /// 원본 인자 이름은 Layer 지만 실제로는 **이전/현재 레이어 발판 ID** 다.
    LayerChanged {
        prev: i32,
        next: i32,
    },
    MobHit,
}

// ── 원본 상수 ────────────────────────────────────────────────────────

const WALK_FORCE: i32 = 1400;
const WALK_DRAG: i32 = 800;
const SPEED_BASE: i32 = 125;
const FLY_SPEED_BASE: i32 = 200;
const FLY_FORCE: i32 = 1200;
const FLY_DEC: f32 = 0.35;
const MAX_FALL_SPEED: i32 = 670;
const JUMP_SPEED: i32 = 555;
const GRAVITY_ACC: i32 = 2000;
const RANDOM_JUMP_PROB: f32 = 0.003;
const JUMP_TRIGGER_DISTANCE_RANGE: i32 = 7;
const DAMAGE_BASE: i32 = 70;
const DAMAGE_RANGE: i32 = 50;
const RANDOM_REST_TIME_BASE: f32 = 2.5;
const RANDOM_REST_TIME_RANGE: f32 = 2.0;
const POS_GUARD_MARGIN: i32 = 500;
const MAX_FRAME_RATE_MILLIS: i64 = 33;

// `Walk_Force`/`Walk_Drag` 는 원본에서 감가속 TODO 주석 블록에만 쓰인다.
// 상수 자체는 원본과 동일하게 남겨 둔다.
const _: i32 = WALK_FORCE + WALK_DRAG;

// ── 컨트롤러 ────────────────────────────────────────────────────────

/// 원본 `BehaviorController` 의 순수 상태 머신.
pub struct BehaviorController {
    /// 원본 `BehaviorController.ID` (= `life.ID`).
    id: i32,
    // inited (InitState 비트)
    inited: u32,
    b_state: BaseState,
    h_state: HorizontalState,
    v_state: VerticalState,
    p_state: ProvokeState,

    h_speed: f32,
    v_speed: f32,
    hp: i32,
    rest_time: TimeSpan,

    cur_layer: i32,
    cur_foothold_group_id: i32,
    cur_layer_foothold: Option<i32>,
    cur_foothold: Option<i32>,
    rel_pos: Vec2,

    attack_idx: i32,
    attack_type: i32,

    f_state: FlyingState,
    flying_phase_time: TimeSpan,
    fly_target_pos: Vec2,
    fly_target_foothold: Option<i32>,
    finish_fly_x: bool,
    finish_fly_y: bool,
    fly_to_target_dir_x: i32,
    fly_to_target_dir_y: i32,

    has_move_target: bool,
    flip_x: bool,

    ani_list: Vec<String>,
    attack_list: Vec<String>,
    skill_list: Vec<String>,
    max_frame_rate: TimeSpan,

    graph: FootholdGraph,
    random: BehaviorRandom,

    base_foothold: i32,
    base_foothold_group: i32,

    x: i32,
    y: i32,
    cy: i32,
    rx0: Option<i32>,
    rx1: Option<i32>,
    available_area: RectI,

    base_pos: Vec2,
    base_flip_x: bool,

    min_move_pos_x: i32,
    max_move_pos_x: i32,

    speed: i32,
    fly_speed: i32,
    chase_speed: i32,

    has_move_motion: bool,
    has_jump_motion: bool,
    has_fly_motion: bool,
    has_chase_motion: bool,
    has_attack_motion: bool,
    has_skill_motion: bool,

    pub movement_enabled: bool,
    pub summoned: bool,
    pub play_regen_motion: bool,
    pub play_regen_sound: bool,
    pub play_die_sound: bool,
    pub fixed: bool,
    pub block_revive: bool,

    events: Vec<BehaviorEvent>,
}

impl BehaviorController {
    /// 원본 생성자.
    pub fn new(
        life: &LifeSeed,
        graph: FootholdGraph,
        movement_enabled: bool,
        summoned: bool,
        play_regen_motion: bool,
    ) -> Self {
        let base_foothold = life.fh;
        let base_foothold_group = graph.group_index_by_foothold_index(base_foothold);
        let available_area = graph.area;
        let base_pos = Vec2::new(life.x as f32, life.cy as f32);
        let base_flip_x = life.flip;

        let mut controller = BehaviorController {
            id: life.id,
            inited: 0,
            b_state: BaseState::None,
            h_state: HorizontalState::Stop,
            v_state: VerticalState::Stop,
            p_state: ProvokeState::None,
            h_speed: 0.0,
            v_speed: 0.0,
            hp: 100,
            rest_time: TimeSpan::ZERO,
            cur_layer: -1,
            cur_foothold_group_id: -1,
            cur_layer_foothold: None,
            cur_foothold: None,
            rel_pos: Vec2::ZERO,
            attack_idx: -1,
            attack_type: -1,
            f_state: FlyingState::Start,
            flying_phase_time: TimeSpan::ZERO,
            fly_target_pos: Vec2::ZERO,
            fly_target_foothold: None,
            finish_fly_x: false,
            finish_fly_y: false,
            fly_to_target_dir_x: 0,
            fly_to_target_dir_y: 0,
            has_move_target: false,
            flip_x: base_flip_x,
            ani_list: Vec::new(),
            attack_list: Vec::new(),
            skill_list: Vec::new(),
            max_frame_rate: TimeSpan::from_millis(MAX_FRAME_RATE_MILLIS),
            graph,
            // 원본은 InitRandom 전까지 null 이다. 여기서는 시드 0 으로 두되,
            // `inited` 게이트가 걸려 있어 InitRandom 전에는 쓰이지 않는다.
            random: BehaviorRandom::new(0),
            base_foothold,
            base_foothold_group,
            x: life.x,
            y: life.y,
            cy: life.cy,
            rx0: life.rx0,
            rx1: life.rx1,
            available_area,
            base_pos,
            base_flip_x,
            min_move_pos_x: 0,
            max_move_pos_x: 0,
            speed: 0,
            fly_speed: 0,
            chase_speed: 0,
            has_move_motion: false,
            has_jump_motion: false,
            has_fly_motion: false,
            has_chase_motion: false,
            has_attack_motion: false,
            has_skill_motion: false,
            movement_enabled,
            summoned,
            play_regen_motion,
            play_regen_sound: true,
            play_die_sound: true,
            fixed: false,
            block_revive: false,
            events: Vec::new(),
        };

        controller.init_cur_foothold(base_pos);
        controller.init_move_x_limit();
        controller.cur_layer = controller.graph.layer_by_foothold(controller.cur_foothold);
        controller.cur_layer_foothold = controller.cur_foothold;
        // C# 하네스/원본 `MapData` 는 생성자 이후에 이벤트를 구독한다. 생성 중
        // 발생한 전이는 observable 하지 않으므로 큐를 비운다.
        controller.events.clear();
        controller
    }

    // ── 게터 ────────────────────────────────────────────────────

    pub fn owner_id(&self) -> i32 {
        self.id
    }

    /// 원본 `baseFoothold` — 초기 `LifeItem.Fh`.
    pub fn base_foothold(&self) -> i32 {
        self.base_foothold
    }

    /// 원본 `baseFootholdGroup`.
    pub fn base_foothold_group(&self) -> i32 {
        self.base_foothold_group
    }

    /// 원본이 보관하는 초기 x / y / cy (기준 위치는 [`Self::base_pos`]).
    pub fn life_x(&self) -> i32 {
        self.x
    }

    pub fn life_y(&self) -> i32 {
        self.y
    }

    pub fn life_cy(&self) -> i32 {
        self.cy
    }

    pub fn no_regen(&self) -> bool {
        self.summoned
    }

    /// C# `FlipX` — 이동이 꺼져 있거나 고정이면 초기 flip.
    pub fn flip_x(&self) -> bool {
        if self.movement_enabled && !self.fixed {
            self.flip_x
        } else {
            self.base_flip_x
        }
    }

    pub fn force_move_stop(&self) -> bool {
        matches!(
            self.b_state,
            BaseState::Hit | BaseState::Died | BaseState::Attack
        )
    }

    pub fn can_move(&self) -> bool {
        self.has_move_motion
    }

    pub fn can_jump(&self) -> bool {
        self.has_jump_motion && self.b_state == BaseState::Idle
    }

    pub fn can_fly(&self) -> bool {
        self.has_fly_motion
    }

    pub fn can_chase(&self) -> bool {
        self.has_chase_motion
    }

    pub fn can_attack(&self) -> bool {
        (self.has_attack_motion || self.has_skill_motion) && self.b_state == BaseState::Idle
    }

    pub fn can_hit(&self) -> bool {
        matches!(self.b_state, BaseState::Idle | BaseState::Hit)
    }

    pub fn can_die(&self) -> bool {
        self.b_state != BaseState::Died
    }

    pub fn cur_foothold(&self) -> i32 {
        self.cur_foothold.unwrap_or(-1)
    }

    pub fn cur_layer_foothold(&self) -> i32 {
        self.cur_layer_foothold.unwrap_or(-1)
    }

    pub fn cur_layer(&self) -> i32 {
        self.cur_layer
    }

    pub fn rel_pos(&self) -> Vec2 {
        self.rel_pos
    }

    pub fn cur_pos(&self) -> Vec2 {
        self.base_pos + self.rel_pos
    }

    pub fn int_rel_pos(&self) -> Vec2 {
        Vec2::new(self.rel_pos.x as i32 as f32, self.rel_pos.y as i32 as f32)
    }

    pub fn int_cur_pos(&self) -> Vec2 {
        self.base_pos + self.int_rel_pos()
    }

    pub fn b_state(&self) -> BaseState {
        self.b_state
    }

    pub fn h_state(&self) -> HorizontalState {
        self.h_state
    }

    pub fn v_state(&self) -> VerticalState {
        self.v_state
    }

    pub fn p_state(&self) -> ProvokeState {
        self.p_state
    }

    pub fn f_state(&self) -> FlyingState {
        self.f_state
    }

    pub fn hp(&self) -> i32 {
        self.hp
    }

    pub fn rest_time(&self) -> TimeSpan {
        self.rest_time
    }

    pub fn flying_phase_time(&self) -> TimeSpan {
        self.flying_phase_time
    }

    pub fn fly_target_pos(&self) -> Vec2 {
        self.fly_target_pos
    }

    pub fn fly_target_foothold(&self) -> Option<i32> {
        self.fly_target_foothold
    }

    pub fn finish_fly_x(&self) -> bool {
        self.finish_fly_x
    }

    pub fn finish_fly_y(&self) -> bool {
        self.finish_fly_y
    }

    pub fn fly_to_target_dir_x(&self) -> i32 {
        self.fly_to_target_dir_x
    }

    pub fn fly_to_target_dir_y(&self) -> i32 {
        self.fly_to_target_dir_y
    }

    pub fn min_move_pos_x(&self) -> i32 {
        self.min_move_pos_x
    }

    pub fn max_move_pos_x(&self) -> i32 {
        self.max_move_pos_x
    }

    pub fn speed(&self) -> i32 {
        self.speed
    }

    pub fn fly_speed(&self) -> i32 {
        self.fly_speed
    }

    pub fn chase_speed(&self) -> i32 {
        self.chase_speed
    }

    pub fn has_move_target(&self) -> bool {
        self.has_move_target
    }

    pub fn cur_foothold_group_id(&self) -> i32 {
        self.cur_foothold_group_id
    }

    pub fn attack_idx(&self) -> i32 {
        self.attack_idx
    }

    pub fn attack_type(&self) -> i32 {
        self.attack_type
    }

    pub fn inited(&self) -> u32 {
        self.inited
    }

    pub fn base_pos(&self) -> Vec2 {
        self.base_pos
    }

    pub fn h_speed(&self) -> f32 {
        self.h_speed
    }

    pub fn v_speed(&self) -> f32 {
        self.v_speed
    }

    pub fn graph(&self) -> &FootholdGraph {
        &self.graph
    }

    pub fn drain_events(&mut self) -> Vec<BehaviorEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn selected_attack(&self) -> &str {
        let list = match self.attack_type {
            0 => &self.attack_list,
            1 => &self.skill_list,
            _ => return "",
        };
        if self.attack_idx >= 0 && (self.attack_idx as usize) < list.len() {
            &list[self.attack_idx as usize]
        } else {
            ""
        }
    }

    fn final_speed(&self) -> i32 {
        if self.flying() {
            self.fly_speed
        } else if self.chasing() {
            self.chase_speed
        } else {
            self.speed
        }
    }

    fn jump_trigger_distance(&self) -> i32 {
        (self.final_speed() as f32 * 0.28) as i32
    }

    fn grounded(&self) -> bool {
        self.v_state == VerticalState::Stop
    }

    fn flying(&self) -> bool {
        self.v_state == VerticalState::Fly
    }

    fn flying_to_target(&self) -> bool {
        self.fly_target_foothold.is_some()
    }

    fn floating(&self) -> bool {
        matches!(self.v_state, VerticalState::Jump | VerticalState::Fall)
    }

    fn falling(&self) -> bool {
        self.v_state == VerticalState::Fall
    }

    fn chasing(&self) -> bool {
        self.p_state == ProvokeState::Chase
    }

    fn fh(&self, id: Option<i32>) -> Option<FootholdEntry> {
        id.and_then(|i| self.graph.get(i)).cloned()
    }

    // ── 초기화/설정 ─────────────────────────────────────────────

    pub fn init_random(&mut self, random: BehaviorRandom) {
        self.random = random;
        self.inited |= 1;
    }

    /// `SetAnimationList` — 애니메이션 이름 목록에서 모션 존재 여부를 판정한다.
    pub fn set_animation_list<S: AsRef<str>>(&mut self, ani: &[S]) {
        self.ani_list = ani.iter().map(|s| s.as_ref().to_string()).collect();
        self.has_move_motion = self.ani_list.iter().any(|a| a == "move");
        self.has_jump_motion = self.ani_list.iter().any(|a| a == "jump");
        self.has_fly_motion = self.ani_list.iter().any(|a| a == "fly");
        self.has_chase_motion = self.ani_list.iter().any(|a| a == "chase");
        self.attack_list = self
            .ani_list
            .iter()
            .filter(|a| a.starts_with("attack"))
            .cloned()
            .collect();
        self.skill_list = self
            .ani_list
            .iter()
            .filter(|a| a.starts_with("skill"))
            .cloned()
            .collect();
        self.has_attack_motion = !self.attack_list.is_empty();
        self.has_skill_motion = !self.skill_list.is_empty();
        self.inited |= 1 << 1;
    }

    /// `SetSpeed` — `(SpeedBase * (100 + bonus) / 100)` (버림, walk/chase 는 200 상한).
    pub fn set_speed(&mut self, speed: i32, fly_speed: i32, chase_speed: i32) {
        self.speed = i32::min(
            (SPEED_BASE as f32 * (100.0 + speed as f32) / 100.0) as i32,
            200,
        );
        self.fly_speed = (FLY_SPEED_BASE as f32 * (100.0 + fly_speed as f32) / 100.0) as i32;
        self.chase_speed = i32::min(
            (SPEED_BASE as f32 * (100.0 + chase_speed as f32) / 100.0) as i32,
            200,
        );
        self.inited |= 1 << 2;
    }

    /// `InitFlyState` — fly 모션이 있으면 비행 상태로 시작한다.
    pub fn init_fly_state(&mut self) {
        if self.can_fly() {
            self.base_pos.y = self.y as f32;
            self.set_horizontal_state(HorizontalState::MoveL, true);
            self.set_vertical_state(VerticalState::Fly, true);
            if self.summoned {
                if self.rx0.is_none() {
                    self.min_move_pos_x = self.available_area.x;
                }
                if self.rx1.is_none() {
                    self.max_move_pos_x = self.available_area.right();
                }
            } else {
                self.min_move_pos_x = self.available_area.x;
                self.max_move_pos_x = self.available_area.right();
            }
        }
        self.inited |= 1 << 3;
    }

    // ── 상태 전이 ───────────────────────────────────────────────

    pub fn reset(&mut self) {
        self.set_base_state(BaseState::Regen, true);
        if self.flying() {
            let h = if self.base_flip_x {
                HorizontalState::MoveR
            } else {
                HorizontalState::MoveL
            };
            self.set_horizontal_state(h, true);
            self.set_vertical_state(VerticalState::Fly, true);
        } else {
            self.set_horizontal_state(HorizontalState::Stop, true);
            self.set_vertical_state(VerticalState::Stop, true);
        }
        self.set_provoke_state(ProvokeState::None, true);
        self.has_move_target = false;
        self.fly_target_foothold = None;
        self.rel_pos = Vec2::ZERO;
        self.flying_phase_time = TimeSpan::ZERO;
        self.f_state = FlyingState::Start;
        self.finish_fly_x = false;
        self.finish_fly_y = false;
        self.h_speed = 0.0;
        self.v_speed = 0.0;
        self.flip_x = self.base_flip_x;
        self.init_cur_foothold(self.base_pos);
        self.hp = 100;
    }

    pub fn set_regen(&mut self) {
        self.set_base_state(BaseState::Regen, true);
    }

    pub fn set_base_idle(&mut self) {
        self.set_base_state(BaseState::Idle, true);
    }

    pub fn set_hit(&mut self) {
        self.set_base_state(BaseState::Hit, true);
        self.events.push(BehaviorEvent::MobHit);
    }

    pub fn set_died(&mut self, block_revive: bool) {
        self.block_revive = block_revive;
        self.set_base_state(BaseState::Died, true);
    }

    pub fn set_attack(&mut self) {
        if self.attack_idx < 0 || self.attack_type < 0 {
            return;
        }
        self.set_base_state(BaseState::Attack, true);
    }

    pub fn set_chase(&mut self) {
        if self.can_chase() && !self.chasing() {
            self.rest_time = TimeSpan::ZERO;
            self.set_provoke_state(ProvokeState::Chase, true);
        }
    }

    pub fn do_damage(&mut self, dam: Option<i32>) {
        self.hp -= dam.unwrap_or_else(|| self.random.next_var_i32(DAMAGE_BASE, DAMAGE_RANGE, true));
    }

    pub fn decide_die(&self) -> bool {
        self.hp <= 0
    }

    pub fn decide_attack(&mut self) -> String {
        if self.has_attack_motion || self.has_skill_motion {
            let attack_count = self.attack_list.len();
            let skill_count = self.skill_list.len();
            let percent = attack_count as f32 / (attack_count + skill_count) as f32;
            if self.random.next_percent(percent) {
                self.attack_idx = self.random.next(attack_count as i32);
                self.attack_type = 0;
            } else {
                self.attack_idx = self.random.next(skill_count as i32);
                self.attack_type = 1;
            }
        }
        self.selected_attack().to_string()
    }

    pub fn recover_hit(&mut self) {
        self.set_base_state(BaseState::Idle, true);
        self.set_chase();
    }

    pub fn recover_died(&mut self) {
        let prev = self.h_state;
        self.reset();
        self.set_horizontal_state(
            if self.flying() {
                prev
            } else {
                HorizontalState::Stop
            },
            true,
        );
        self.play_regen_sound = true;
        self.play_die_sound = true;
    }

    pub fn end_attack(&mut self) {
        self.set_base_state(BaseState::Idle, true);
    }

    pub fn end_regen(&mut self) {
        self.set_base_state(BaseState::Idle, true);
    }

    pub fn enable_movement(&mut self, value: bool) {
        self.movement_enabled = value;
        if !self.fixed {
            let v = if self.flying() {
                VerticalState::Fly
            } else if self.movement_enabled {
                VerticalState::Fall
            } else {
                VerticalState::Stop
            };
            self.set_vertical_state(v, true);
        }
    }

    // ── 업데이트 루프 ───────────────────────────────────────────

    pub fn update(&mut self, elapsed_time: TimeSpan) {
        if self.inited != INIT_STATE_ALL {
            return;
        }
        if matches!(self.b_state, BaseState::Regen | BaseState::Died) {
            return;
        }
        let mut elapsed_time = elapsed_time;
        if elapsed_time > self.max_frame_rate {
            elapsed_time = self.max_frame_rate;
        }

        if self.movement_enabled && !self.fixed {
            let prev_pos = self.cur_pos();
            self.step_move(elapsed_time, prev_pos);
        }

        if self.flying() && self.finish_fly_y {
            self.flying_phase_time = self.flying_phase_time + elapsed_time;
            return;
        }
        if self.force_move_stop() || self.has_move_target {
            return;
        }

        self.rest_time = self.rest_time - elapsed_time;
        if self.rest_time <= TimeSpan::ZERO && !self.floating() {
            let pos = self.cur_pos();
            self.decide_state(pos);
            self.rest_time = TimeSpan::from_seconds(f64::from(self.random.next_var_f32(
                RANDOM_REST_TIME_BASE,
                RANDOM_REST_TIME_RANGE,
                true,
            )));
        }
    }

    fn decide_state(&mut self, _pos: Vec2) {
        let coef = self.random.next(4);
        if self.grounded() {
            if self.chasing() {
                match coef {
                    0 | 1 => {
                        self.set_horizontal_state(HorizontalState::MoveL, true);
                        self.flip_x = false;
                    }
                    _ => {
                        self.set_horizontal_state(HorizontalState::MoveR, true);
                        self.flip_x = true;
                    }
                }
            } else if self.can_move() {
                match coef {
                    0 => {
                        self.set_horizontal_state(HorizontalState::MoveL, true);
                        self.flip_x = false;
                    }
                    1 => {
                        self.set_horizontal_state(HorizontalState::MoveR, true);
                        self.flip_x = true;
                    }
                    _ => self.set_horizontal_state(HorizontalState::Stop, true),
                }
            }
        }
    }

    fn step_move(&mut self, elapsed_time: TimeSpan, prev_pos: Vec2) {
        if self.flying() {
            self.fly_to_target(elapsed_time, prev_pos);
        } else {
            self.move_x(elapsed_time, prev_pos);
            self.move_y(elapsed_time, prev_pos);
            let pos = self.cur_pos();
            self.decide_jump(pos);
            self.random_jump();
        }
        // ExecuteOthers() 는 원본에서 빈 함수다.
        self.pos_guard();
    }

    fn move_x(&mut self, elapsed_time: TimeSpan, _prev_pos: Vec2) {
        if self.h_state != HorizontalState::Stop
            && !self.force_move_stop()
            && !self.flying_to_target()
        {
            let dir = if self.h_state == HorizontalState::MoveL {
                -1
            } else {
                1
            };
            let new_x = self.rel_pos.x
                + dir as f32
                    * i32::max(0, self.final_speed()) as f32
                    * elapsed_time.total_seconds() as f32;

            if self.is_end_of_available_range(self.base_pos.x + new_x) {
                if self.floating() {
                    self.set_horizontal_state(HorizontalState::Stop, true);
                    self.rest_time = TimeSpan::ZERO;
                    return;
                }
                self.do_flip_x();
                return;
            }

            let cur_fh = self.fh(self.cur_foothold);
            let next_fh = self.get_next_foothold(dir, self.base_pos.x + new_x);
            let is_end_of_cur = next_fh.is_none();
            // C# `if (IsEndOfCurFoothold && curfh != null) { ... } else { ... }`
            // 를 그대로 옮긴다. 발판이 끝났는데 curfh 가 null 이면 else 로 간다.
            let mut handled = false;
            if is_end_of_cur {
                if let Some(cur_fh) = cur_fh.clone() {
                    handled = true;
                    let mut can_jump_or_fall = self.can_jump();
                    if self.flying() || !can_jump_or_fall {
                        self.do_flip_x();
                        return;
                    }
                    if self.is_last_foothold(&cur_fh, dir) {
                        can_jump_or_fall = can_jump_or_fall
                            && self.has_possible_foothold(
                                Vec2::new(self.base_pos.x + new_x, self.cur_pos().y),
                                dir,
                                1000,
                                -80,
                                1500,
                                -(JUMP_SPEED as f32),
                                false,
                            );
                        if can_jump_or_fall {
                            self.do_jump();
                            self.rel_pos.x = new_x;
                            return;
                        }
                        self.do_flip_x();
                        return;
                    }
                    if can_jump_or_fall {
                        let nextfh = if dir < 0 {
                            cur_fh.prev_fh
                        } else {
                            cur_fh.next_fh
                        };
                        if let Some(nextfh) = nextfh.and_then(|id| self.fh(Some(id))) {
                            let start_pos_y = if dir < 0 { cur_fh.y1 } else { cur_fh.y2 };
                            let end_pos_y = if dir < 0 { nextfh.y1 } else { nextfh.y2 };
                            can_jump_or_fall = start_pos_y <= end_pos_y;
                        } else {
                            can_jump_or_fall = false;
                        }
                    }
                    can_jump_or_fall = can_jump_or_fall
                        && self.has_possible_foothold(
                            Vec2::new(self.base_pos.x + new_x, self.cur_pos().y),
                            dir,
                            1000,
                            0,
                            1500,
                            0.0,
                            false,
                        );
                    if can_jump_or_fall {
                        self.do_fall();
                        self.rel_pos.x = new_x;
                    } else {
                        self.do_flip_x();
                    }
                }
            }
            if !handled {
                if next_fh != self.cur_foothold {
                    self.set_cur_foothold(next_fh, true);
                }
                self.rel_pos.x = new_x;
            }
        }
        // hState == Stop 인 감속 TODO 블록은 원본에서 주석 처리되어 있다.
    }

    fn move_y(&mut self, elapsed_time: TimeSpan, prev_pos: Vec2) {
        if self.grounded() && !self.force_move_stop() {
            let pos = self.cur_pos();
            let new_y = self.get_rel_y_on_foothold(pos.x, pos.y);
            self.rel_pos.y += new_y as f32;
        } else if self.floating() {
            let dt = elapsed_time.total_seconds() as f32;
            self.v_speed += GRAVITY_ACC as f32 * dt;
            self.v_speed = fmin(self.v_speed, MAX_FALL_SPEED as f32);
            let new_y = self.v_speed * dt;
            self.rel_pos.y += new_y;
            if self.v_speed > 0.0 {
                self.set_vertical_state(VerticalState::Fall, true);
            }

            let cur = self.cur_pos();
            self.collision_test(prev_pos, cur);

            if self.falling() {
                let cur = self.cur_pos();
                let collision_on = self.get_rel_y_on_foothold(cur.x, self.base_pos.y);
                if self.rel_pos.y >= collision_on as f32 {
                    self.rel_pos.y = collision_on as f32;
                    self.v_speed = 0.0;
                    self.has_move_target = false;
                    self.set_vertical_state(VerticalState::Stop, true);
                }
            }
        }
    }

    fn fly_to_target(&mut self, elapsed_time: TimeSpan, prev_pos: Vec2) {
        if self.force_move_stop() {
            return;
        }
        let dt = elapsed_time.total_seconds() as f32;

        if self.f_state == FlyingState::Start {
            self.set_fly_target(prev_pos, 0.5, false);
        } else if self.f_state == FlyingState::Idle {
            self.set_fly_target(prev_pos, 0.99, true);
        }

        if self.f_state == FlyingState::NoTarget {
            if self.random.next_percent(0.97) {
                self.v_speed += GRAVITY_ACC as f32 * FLY_DEC * dt;
                self.v_speed = fmin(self.v_speed, MAX_FALL_SPEED as f32 * FLY_DEC);
                let new_y = self.v_speed * dt;
                self.rel_pos.y += new_y;
                if self.cur_pos().y >= self.fly_target_pos.y {
                    self.v_speed = -fmin(JUMP_SPEED as f32 * FLY_DEC, self.final_speed() as f32);
                    self.rel_pos.y = self.fly_target_pos.y - self.base_pos.y;
                }
            } else {
                self.set_fly_target(prev_pos, 0.0, false);
            }
        }

        if self.f_state == FlyingState::FlyToTarget {
            if !self.finish_fly_x {
                let dir = self.fly_to_target_dir_x;
                self.h_speed += dir as f32 * FLY_FORCE as f32 * dt;
                self.h_speed = clamp(
                    self.h_speed,
                    -(self.final_speed() as f32),
                    self.final_speed() as f32,
                );
                let new_x = self.rel_pos.x + self.h_speed * dt;

                if (dir < 0 && self.base_pos.x + new_x <= self.fly_target_pos.x)
                    || (dir > 0 && self.base_pos.x + new_x >= self.fly_target_pos.x)
                {
                    self.finish_fly_x = true;
                    self.rel_pos.x = self.fly_target_pos.x - self.base_pos.x;
                } else {
                    self.rel_pos.x = new_x;
                }
            } else {
                let max = i32::max(0, self.final_speed()) as f32;
                if self.h_state == HorizontalState::MoveL {
                    self.flip_x = true;
                    self.h_speed += FLY_FORCE as f32 * dt;
                    if self.h_speed > max {
                        self.h_speed = max;
                        self.set_horizontal_state(HorizontalState::MoveR, false);
                    }
                } else if self.h_state == HorizontalState::MoveR {
                    self.flip_x = false;
                    self.h_speed += -(FLY_FORCE as f32) * dt;
                    if self.h_speed < -max {
                        self.h_speed = -max;
                        self.set_horizontal_state(HorizontalState::MoveL, false);
                    }
                }
                let new_x = self.h_speed * dt;
                self.rel_pos.x += new_x;
            }

            if !self.finish_fly_y {
                let dir = self.fly_to_target_dir_y;
                if dir < 0 && self.v_speed >= 0.0 {
                    self.v_speed = dir as f32 * JUMP_SPEED as f32 * FLY_DEC;
                } else {
                    self.v_speed += dir as f32 * GRAVITY_ACC as f32 * FLY_DEC * dt;
                }
                self.v_speed = clamp(
                    self.v_speed,
                    -(self.final_speed() as f32),
                    self.final_speed() as f32,
                );

                let new_y = self.rel_pos.y + self.v_speed * dt;
                if (dir < 0 && self.base_pos.y + new_y <= self.fly_target_pos.y)
                    || (dir > 0 && self.base_pos.y + new_y >= self.fly_target_pos.y)
                {
                    self.finish_fly_y = true;
                    self.v_speed = -fmin(JUMP_SPEED as f32 * FLY_DEC, self.final_speed() as f32);
                    self.rel_pos.y = self.fly_target_pos.y - self.base_pos.y;
                } else {
                    self.rel_pos.y = new_y;
                }
            } else {
                self.v_speed += GRAVITY_ACC as f32 * FLY_DEC * dt;
                self.v_speed = fmin(self.v_speed, MAX_FALL_SPEED as f32 * FLY_DEC);
                let new_y = self.v_speed * dt;

                self.rel_pos.y += new_y;
                if self.cur_pos().y > self.fly_target_pos.y {
                    self.v_speed = -fmin(JUMP_SPEED as f32 * FLY_DEC, self.final_speed() as f32);
                    self.rel_pos.y = self.fly_target_pos.y - self.base_pos.y;
                }
            }

            if self.finish_fly_x && self.finish_fly_y {
                self.end_fly_target();
            }
        }
    }

    fn do_flip_x(&mut self) {
        if self.h_state == HorizontalState::MoveL {
            self.h_state = HorizontalState::MoveR;
        } else {
            self.h_state = HorizontalState::MoveL;
        }
        self.flip_x = !self.flip_x;
    }

    /// dir 방향으로 이동할 때 x 위치가 포함된 다음 발판 ID.
    fn get_next_foothold(&self, dir: i32, x: f32) -> Option<i32> {
        let mut cur = self.fh(self.cur_foothold)?;
        let mut hs: HashSet<i32> = HashSet::new();
        if dir < 0 {
            loop {
                if !hs.insert(cur.id) {
                    return None;
                }
                if x >= cur.x1 as f32 {
                    return Some(cur.id);
                }
                let prev = self.fh(cur.prev_fh)?;
                if prev.is_wall() {
                    return None;
                }
                cur = prev;
            }
        } else if dir > 0 {
            loop {
                if !hs.insert(cur.id) {
                    return None;
                }
                if x <= cur.x2 as f32 {
                    return Some(cur.id);
                }
                let next = self.fh(cur.next_fh)?;
                if next.is_wall() {
                    return None;
                }
                cur = next;
            }
        }
        // dir == 0 이면 원본은 현재 발판을 그대로 돌려준다.
        Some(cur.id)
    }

    fn is_end_of_available_range(&self, x: f32) -> bool {
        x < self.min_move_pos_x as f32 || x > self.max_move_pos_x as f32
    }

    fn is_last_foothold(&self, fh: &FootholdEntry, dir: i32) -> bool {
        if dir < 0 {
            fh.prev_fh.is_none()
        } else if dir > 0 {
            fh.next_fh.is_none()
        } else {
            false
        }
    }

    /// pos 아래(없으면 위) 가장 가까운 발판 그룹 인덱스.
    fn vray_casting_test(&self, pos: Vec2) -> i32 {
        let mut selected_below: Option<i32> = None;
        let mut selected_upper: Option<i32> = None;
        let mut below_y = i32::MAX;
        let mut upper_y = i32::MIN;
        for group in self.graph.groups() {
            if !(pos.x >= group.group_area.x as f32 && pos.x <= group.group_area.right() as f32) {
                continue;
            }
            for &fid in &group.footholds {
                let Some(fh) = self.graph.get(fid) else {
                    continue;
                };
                if fh.is_wall() || !(pos.x >= fh.area.x as f32 && pos.x <= fh.area.right() as f32) {
                    continue;
                }
                let y = self.graph.y_on_foothold(fh, pos.x);
                if y < below_y && y as f32 >= pos.y {
                    selected_below = Some(fh.group_index);
                    below_y = y;
                } else if y > upper_y && y as f32 <= pos.y {
                    selected_upper = Some(fh.group_index);
                    upper_y = y;
                }
            }
        }
        selected_below.or(selected_upper).unwrap_or(-1)
    }

    /// pos 아래에 현재 그룹 발판이 있는지.
    fn vray_casting_test_in_cur_group(&self, pos: Vec2, group_id: i32) -> bool {
        let Some(group) = self.graph.get_group(group_id) else {
            // 원본은 group 이 null 이면 NullReferenceException 이다. 여기서는
            // 방어적으로 false 를 돌려준다 (문서화된 차이).
            return false;
        };
        let mut below_y = i32::MAX;
        for &fid in &group.footholds {
            let Some(fh) = self.graph.get(fid) else {
                continue;
            };
            if fh.is_wall() || !(pos.x >= fh.area.x as f32 && pos.x <= fh.area.right() as f32) {
                continue;
            }
            let y = self.graph.y_on_foothold(fh, pos.x);
            if y < below_y && y as f32 >= pos.y {
                below_y = y;
            }
        }
        below_y != i32::MAX
    }

    fn h_collision_test(
        &self,
        prev_pos: Vec2,
        next_pos: Vec2,
        use_cur_foothold_group: bool,
    ) -> Option<i32> {
        let dir = if prev_pos.x > next_pos.x { -1 } else { 1 };
        let ydir = if prev_pos.y > next_pos.y { -1 } else { 1 };
        let gi = if use_cur_foothold_group {
            self.cur_foothold_group_id
        } else {
            self.vray_casting_test(prev_pos)
        };
        if gi == -1 {
            return None;
        }
        let group = self.graph.get_group(gi)?;
        for &fid in &group.footholds {
            let Some(fh) = self.graph.get(fid) else {
                continue;
            };
            let vertical_filter = if ydir < 0 { fh.is_wall() } else { fh.vertical };
            let slope_filter = if dir < 0 {
                fh.y1 <= fh.y2
            } else {
                fh.y1 >= fh.y2
            };
            if vertical_filter
                && slope_filter
                && rect_candidate(fh.area, prev_pos, next_pos, 20)
                && segments_intersect(
                    Vec2::new(fh.x1 as f32, fh.y1 as f32),
                    Vec2::new(fh.x2 as f32, fh.y2 as f32),
                    prev_pos,
                    next_pos,
                    true,
                )
            {
                return Some(fh.id);
            }
        }
        None
    }

    fn collision_test(&mut self, prev_pos: Vec2, next_pos: Vec2) -> bool {
        if prev_pos.y == next_pos.y {
            return false;
        }
        let use_cur_foothold_group =
            self.vray_casting_test_in_cur_group(prev_pos, self.cur_foothold_group_id);
        let mut next_pos = next_pos;
        if let Some(hfh) = self.h_collision_test(prev_pos, next_pos, use_cur_foothold_group) {
            self.handle_h_collision(hfh, prev_pos, &mut next_pos);
        }

        if self.falling() {
            // C# LINQ: 후보 그룹만 순회.
            let groups: Vec<FootholdGroup> = self
                .graph
                .groups()
                .iter()
                .filter(|g| rect_candidate(g.group_area, prev_pos, next_pos, 20))
                .cloned()
                .collect();
            for group in groups {
                for fid in group.footholds {
                    let Some(fh) = self.graph.get(fid) else {
                        continue;
                    };
                    if !fh.is_wall()
                        && rect_candidate(fh.area, prev_pos, next_pos, 20)
                        && segments_intersect(
                            Vec2::new(fh.x1 as f32, fh.y1 as f32),
                            Vec2::new(fh.x2 as f32, fh.y2 as f32),
                            prev_pos,
                            next_pos,
                            true,
                        )
                    {
                        self.handle_fall_v_collision(fid);
                        return true;
                    }
                }
            }
        }
        false
    }

    fn handle_fall_v_collision(&mut self, fh: i32) {
        if self.graph.get(fh).map(|f| f.is_wall()).unwrap_or(true) {
            return;
        }
        self.set_cur_foothold(Some(fh), true);
    }

    fn handle_h_collision(&mut self, fh: i32, prev_pos: Vec2, next_pos: &mut Vec2) {
        let Some(entry) = self.graph.get(fh).cloned() else {
            return;
        };
        if !entry.is_wall() {
            return;
        }
        self.set_horizontal_state(HorizontalState::Stop, true);
        self.rel_pos.x = prev_pos.x - self.base_pos.x;
        next_pos.x = prev_pos.x;
        if entry.reversed {
            next_pos.y = self.graph.y_on_foothold(&entry, next_pos.x) as f32;
            self.v_speed = 0.0;
        }
    }

    /// curFoothold 기준 x 위치 높이와 y 의 차이 (`int.MaxValue` = 발판 없음).
    fn get_rel_y_on_foothold(&self, x: f32, y: f32) -> i32 {
        if let Some(fh) = self.fh(self.cur_foothold) {
            if !fh.vertical {
                return (self.graph.y_on_foothold(&fh, x) as f32 - y) as i32;
            }
        }
        i32::MAX
    }

    fn decide_jump(&mut self, pos: Vec2) {
        if !self.grounded()
            || !self.can_jump()
            || self.has_move_target
            || self.h_state == HorizontalState::Stop
        {
            return;
        }

        let x = pos.x as i32;
        let dir = if self.h_state == HorizontalState::MoveL {
            -1
        } else {
            1
        };
        let Some(mut nextfh) = self.fh(self.cur_foothold) else {
            return;
        };
        if !((x >= self.min_move_pos_x || dir > 0) && (x <= self.max_move_pos_x || dir < 0)) {
            return;
        }

        let mut next = if dir < 0 { nextfh.prev } else { nextfh.next };
        let min_jump_trigger_distance = self.jump_trigger_distance() - JUMP_TRIGGER_DISTANCE_RANGE;
        let max_jump_trigger_distance = self.jump_trigger_distance() + JUMP_TRIGGER_DISTANCE_RANGE;

        let mut hs: HashSet<i32> = HashSet::new();
        loop {
            if !hs.insert(next) {
                return;
            }
            if next == 0 {
                let d = ((if dir < 0 { nextfh.x1 } else { nextfh.x2 }) - x).abs();
                if !(d <= max_jump_trigger_distance && d >= min_jump_trigger_distance) {
                    return;
                }
                break;
            }
            let candidate = if dir < 0 {
                nextfh.prev_fh
            } else {
                nextfh.next_fh
            };
            let Some(id) = candidate else {
                return;
            };
            let cfh = self.fh(Some(id)).unwrap();
            if cfh.is_wall() {
                let d = ((if dir < 0 { cfh.x1 } else { cfh.x2 }) - x).abs();
                if d <= max_jump_trigger_distance && d >= min_jump_trigger_distance {
                    break;
                }
                return;
            }
            nextfh = cfh;
            next = if dir < 0 { nextfh.prev } else { nextfh.next };
        }

        let limit_x1 = if dir < 0 {
            i32::max(i32::min(0, self.min_move_pos_x - x), -100)
        } else {
            i32::min(i32::max(0, self.max_move_pos_x - x), 100)
        };
        let can_jump = self.has_possible_foothold(
            Vec2::new(x as f32, self.cur_pos().y),
            dir,
            limit_x1.abs(),
            -80,
            0,
            -(JUMP_SPEED as f32),
            true,
        );
        if can_jump {
            self.do_jump();
            self.has_move_target = true;
        }
    }

    /// 이동 경로 시뮬레이션으로 dir 방향 limitX 범위 안에 착지 가능한 발판이
    /// 있는지 확인한다. 원본 `HasPossibleFoothold` 와 동일한 30fps 샘플링.
    #[allow(clippy::too_many_arguments)] // 원본 공개 API 인자 순서를 그대로 유지한다.
    pub fn has_possible_foothold(
        &self,
        pos: Vec2,
        dir: i32,
        limit_x: i32,
        min_limit_y: i32,
        max_limit_y: i32,
        start_v_speed: f32,
        same_group: bool,
    ) -> bool {
        if limit_x == 0 || max_limit_y - min_limit_y == 0 {
            return false;
        }
        let min_y = pos.y + min_limit_y as f32;
        let max_y = pos.y + max_limit_y as f32;
        let min_x = if dir < 0 {
            pos.x - limit_x as f32
        } else {
            pos.x
        };
        let max_x = if dir < 0 {
            pos.x
        } else {
            pos.x + limit_x as f32
        };

        let h_speed = self.final_speed() as f32;
        let mut v_speed = start_v_speed;
        let dt = 1.0f32 / 30.0;
        let timestamps = i32::max(
            1,
            i32::max(
                (limit_x as f32 / fmax(1.0, h_speed * dt)).ceil() as i32,
                ((max_limit_y - min_limit_y) as f32 / fmax(1.0, MAX_FALL_SPEED as f32 * dt)).ceil()
                    as i32,
            ),
        );
        let mut h_pos = pos.x;
        let mut v_pos = pos.y;
        let mut next_pos = pos;

        let candidate_groups: Vec<FootholdGroup> = self
            .graph
            .groups()
            .iter()
            .filter(|g| {
                (!same_group || g.index == self.cur_foothold_group_id)
                    && rect_candidate(
                        g.group_area,
                        Vec2::new(min_x, min_y),
                        Vec2::new(max_x, max_y),
                        20,
                    )
            })
            .cloned()
            .collect();

        for _ in 0..timestamps {
            let prev_pos = next_pos;
            h_pos += dir as f32 * h_speed * dt;
            h_pos = fmin(
                fmax(h_pos, self.min_move_pos_x as f32),
                self.max_move_pos_x as f32,
            );
            v_speed += GRAVITY_ACC as f32 * dt;
            v_speed = fmin(v_speed, MAX_FALL_SPEED as f32);
            v_pos += v_speed * dt;
            next_pos = Vec2::new(h_pos, v_pos);

            if self.h_collision_test(prev_pos, next_pos, true).is_some() {
                break;
            }
            if v_speed < 0.0 {
                continue;
            }
            if next_pos.x <= min_x || next_pos.x >= max_x {
                break;
            }
            if next_pos.y <= min_y || next_pos.y >= max_y {
                break;
            }

            for group in &candidate_groups {
                for &fid in &group.footholds {
                    let Some(fh) = self.graph.get(fid) else {
                        continue;
                    };
                    if !fh.is_wall()
                        && segments_intersect(
                            Vec2::new(fh.x1 as f32, fh.y1 as f32),
                            Vec2::new(fh.x2 as f32, fh.y2 as f32),
                            prev_pos,
                            next_pos,
                            true,
                        )
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn random_jump(&mut self) {
        if !self.has_move_target
            && self.can_jump()
            && self.grounded()
            && self.random.next_percent(RANDOM_JUMP_PROB)
        {
            self.do_jump();
        }
    }

    fn do_jump(&mut self) {
        self.v_speed = -(JUMP_SPEED as f32);
        self.cur_foothold = None;
        self.set_vertical_state(VerticalState::Jump, true);
    }

    fn do_fall(&mut self) {
        self.cur_foothold = None;
        self.set_vertical_state(VerticalState::Fall, true);
    }

    /// 비행 타겟 위치를 설정한다.
    fn set_fly_target(&mut self, pos: Vec2, same_group_prob: f32, different_group: bool) {
        let _dir = if self.h_state == HorizontalState::MoveL {
            -1
        } else {
            1
        };
        let mut candidates: Vec<i32> = Vec::new();
        if self.random.next_percent(same_group_prob) {
            if let Some(group) = self.graph.get_group(self.cur_foothold_group_id) {
                for &id in &group.footholds {
                    if self.graph.get(id).map(|f| !f.is_wall()).unwrap_or(false) {
                        candidates.push(id);
                    }
                }
            }
        } else {
            if different_group {
                for group in self.graph.groups() {
                    if group.index == self.cur_foothold_group_id {
                        continue;
                    }
                    for &id in &group.footholds {
                        if self.graph.get(id).map(|f| !f.is_wall()).unwrap_or(false) {
                            candidates.push(id);
                        }
                    }
                }
            }
            if !different_group || candidates.is_empty() {
                let group_count = self.graph.groups().len();
                if group_count > 0 {
                    let selected_group = self.random.next(group_count as i32) as usize;
                    candidates.clear();
                    for &id in &self.graph.groups()[selected_group].footholds {
                        if self.graph.get(id).map(|f| !f.is_wall()).unwrap_or(false) {
                            candidates.push(id);
                        }
                    }
                }
            }
        }

        let mut candidate_count = candidates.len() as i32;
        while candidate_count > 0 {
            let selected = candidates[self.random.next(candidate_count) as usize];
            if let Some(fh) = self.graph.get(selected).cloned() {
                let forbid_x_min = pos.x - 15.0;
                let forbid_x_max = pos.x + 15.0;

                let mut segments: Vec<(f32, f32)> = Vec::new();
                if (fh.x1 as f32) < forbid_x_min && fh.x1 >= self.min_move_pos_x {
                    segments.push((fh.x1 as f32, fmin(fh.x2 as f32, forbid_x_min)));
                }
                if (fh.x2 as f32) > forbid_x_max && fh.x2 <= self.max_move_pos_x {
                    segments.push((fmax(fh.x1 as f32, forbid_x_max), fh.x2 as f32));
                }

                if segments.is_empty() {
                    if let Some(index) = candidates.iter().position(|&id| id == selected) {
                        candidates.remove(index);
                    }
                    candidate_count -= 1;
                    continue;
                }

                let segment = segments[self.random.next(segments.len() as i32) as usize];
                let x = self.random.next_var_f32(
                    (segment.0 + segment.1) / 2.0,
                    (segment.1 - segment.0) / 2.0,
                    false,
                );
                let mut y = self.graph.y_on_foothold(&fh, x) as f32;
                y += self.random.next_var_i32(-15, 20, false) as f32;

                let dx = x - pos.x;
                let dy = y - pos.y;
                self.fly_to_target_dir_x = if dx < 0.0 { -1 } else { 1 };
                self.fly_to_target_dir_y = if dy < 0.0 { -1 } else { 1 };
                if self.fly_to_target_dir_x < 0 {
                    self.flip_x = false;
                    self.set_horizontal_state(HorizontalState::MoveL, false);
                } else if self.fly_to_target_dir_x > 0 {
                    self.flip_x = true;
                    self.set_horizontal_state(HorizontalState::MoveR, false);
                }

                self.fly_target_foothold = Some(selected);
                self.fly_target_pos = Vec2::new(x, y);

                if self.cur_foothold_group_id != self.graph.group_index_by_foothold_index(selected)
                {
                    self.set_cur_foothold(None, true);
                }
                self.has_move_target = true;
                self.f_state = FlyingState::FlyToTarget;
                return;
            }
        }

        self.f_state = FlyingState::NoTarget;
    }

    fn end_fly_target(&mut self) {
        self.set_cur_foothold(self.fly_target_foothold, true);
        self.fly_target_foothold = None;
        self.has_move_target = false;
        self.flying_phase_time = TimeSpan::ZERO;
        self.f_state = FlyingState::Idle;
        self.finish_fly_x = false;
        self.finish_fly_y = false;
    }

    fn pos_guard(&mut self) {
        if self.movement_enabled {
            let pos = self.cur_pos();
            if pos.x < (self.available_area.x - POS_GUARD_MARGIN) as f32
                || pos.x > (self.available_area.right() + POS_GUARD_MARGIN) as f32
                || pos.y < (self.available_area.y - POS_GUARD_MARGIN) as f32
                || pos.y > (self.available_area.bottom() + POS_GUARD_MARGIN) as f32
            {
                self.set_died(false);
            }
        }
    }

    fn set_cur_foothold(&mut self, new_fh: Option<i32>, invoke: bool) {
        if self.cur_foothold.unwrap_or(-1) == new_fh.unwrap_or(-1) {
            return;
        }
        self.cur_foothold = new_fh;
        self.cur_foothold_group_id = new_fh
            .map(|id| self.graph.group_index_by_foothold_index(id))
            .unwrap_or(-1);
        self.set_layer(new_fh, invoke);
    }

    /// 첫 소환 시 pos 아래(또는 가까운 위) 발판으로 snap.
    fn init_cur_foothold(&mut self, pos: Vec2) {
        let mut selected_below: Option<i32> = None;
        let mut selected_upper: Option<i32> = None;
        let mut below_y = i32::MAX;
        let mut upper_y = i32::MIN;
        for group in self.graph.groups() {
            if !(pos.x >= group.group_area.x as f32 && pos.x <= group.group_area.right() as f32) {
                continue;
            }
            for &fid in &group.footholds {
                let Some(fh) = self.graph.get(fid) else {
                    continue;
                };
                if fh.is_wall() || !(pos.x >= fh.area.x as f32 && pos.x <= fh.area.right() as f32) {
                    continue;
                }
                let y = self.graph.y_on_foothold(fh, pos.x);
                if y < below_y && y as f32 >= pos.y {
                    selected_below = Some(fh.id);
                    below_y = y;
                } else if y > upper_y && y as f32 <= pos.y {
                    selected_upper = Some(fh.id);
                    upper_y = y;
                }
            }
        }
        if selected_below.is_some() || selected_upper.is_some() {
            let final_selected = match (selected_below, selected_upper) {
                (Some(below), Some(upper)) => {
                    if pos.y - upper_y as f32 <= 15.0 {
                        Some(upper)
                    } else {
                        Some(below)
                    }
                }
                (below, upper) => below.or(upper),
            };
            if let Some(final_selected) = final_selected {
                self.set_cur_foothold(Some(final_selected), true);
                let v = if self.flying() {
                    VerticalState::Fly
                } else if self.movement_enabled {
                    VerticalState::Fall
                } else {
                    VerticalState::Stop
                };
                self.set_vertical_state(v, true);
                if let Some(fh) = self.graph.get(final_selected) {
                    self.fly_target_pos.y = i32::max(fh.y1, fh.y2) as f32;
                }
                return;
            }
        }

        // 초기 발판 찾기 실패
        self.cur_foothold = None;
        self.cur_foothold_group_id = -1;
        self.fixed = true;
    }

    fn init_move_x_limit(&mut self) {
        if self.summoned {
            let group_left = self
                .graph
                .get_group(self.cur_foothold_group_id)
                .map(|g| g.group_area.x)
                .unwrap_or(self.available_area.x);
            let group_right = self
                .graph
                .get_group(self.cur_foothold_group_id)
                .map(|g| g.group_area.right())
                .unwrap_or(self.available_area.right());
            self.min_move_pos_x = i32::max(self.rx0.unwrap_or(group_left), self.available_area.x);
            self.max_move_pos_x =
                i32::min(self.rx1.unwrap_or(group_right), self.available_area.right());
            if self.base_pos.x < self.min_move_pos_x as f32 {
                self.min_move_pos_x = self.base_pos.x as i32;
            } else if self.base_pos.x > self.max_move_pos_x as f32 {
                self.max_move_pos_x = self.base_pos.x as i32;
            }
            return;
        }

        self.min_move_pos_x = i32::max(
            self.rx0.unwrap_or(self.available_area.x),
            self.available_area.x,
        );
        self.max_move_pos_x = i32::min(
            self.rx1.unwrap_or(self.available_area.right()),
            self.available_area.right(),
        );
        if self.base_pos.x < self.min_move_pos_x as f32 {
            self.min_move_pos_x = self.base_pos.x as i32;
        } else if self.base_pos.x > self.max_move_pos_x as f32 {
            self.max_move_pos_x = self.base_pos.x as i32;
        }

        let Some(fh) = self.fh(self.cur_foothold) else {
            return;
        };
        if !fh.flat {
            return;
        }
        let mut prevfh = fh.clone();
        let mut nextfh = fh.clone();
        let mut min = fh.area.x + 20;
        let mut max = fh.area.right() - 20;

        let mut hs: HashSet<i32> = HashSet::new();
        loop {
            if !hs.insert(prevfh.id) {
                break;
            }
            if let Some(prev) = prevfh.prev_fh.and_then(|id| self.fh(Some(id))) {
                if prev.flat {
                    min = prev.area.x + 20;
                    prevfh = prev;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        hs.clear();
        loop {
            if !hs.insert(nextfh.id) {
                break;
            }
            if let Some(next) = nextfh.next_fh.and_then(|id| self.fh(Some(id))) {
                if next.flat {
                    max = next.area.right() - 20;
                    nextfh = next;
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        if self.min_move_pos_x > min {
            self.min_move_pos_x = min;
        }
        if self.max_move_pos_x < max {
            self.max_move_pos_x = max;
        }
    }

    // ── 상태 설정/이벤트 ────────────────────────────────────────

    fn set_base_state(&mut self, state: BaseState, invoke: bool) {
        if self.b_state == state {
            return;
        }
        let prev = self.b_state as i32;
        self.b_state = state;
        if invoke {
            self.events.push(BehaviorEvent::StateChanged {
                state_type: StateType::Base,
                prev,
                b: self.b_state,
                h: self.h_state,
                v: self.v_state,
                p: self.p_state,
            });
        }
    }

    fn set_horizontal_state(&mut self, state: HorizontalState, invoke: bool) {
        if self.h_state == state {
            return;
        }
        let prev = self.h_state as i32;
        self.h_state = state;
        if invoke {
            self.events.push(BehaviorEvent::StateChanged {
                state_type: StateType::Horizontal,
                prev,
                b: self.b_state,
                h: self.h_state,
                v: self.v_state,
                p: self.p_state,
            });
        }
    }

    fn set_vertical_state(&mut self, state: VerticalState, invoke: bool) {
        if self.v_state == state {
            return;
        }
        let prev = self.v_state as i32;
        self.v_state = state;
        if invoke {
            self.events.push(BehaviorEvent::StateChanged {
                state_type: StateType::Vertical,
                prev,
                b: self.b_state,
                h: self.h_state,
                v: self.v_state,
                p: self.p_state,
            });
        }
    }

    fn set_provoke_state(&mut self, state: ProvokeState, invoke: bool) {
        if self.p_state == state {
            return;
        }
        let prev = self.p_state as i32;
        self.p_state = state;
        if invoke {
            self.events.push(BehaviorEvent::StateChanged {
                state_type: StateType::Provoke,
                prev,
                b: self.b_state,
                h: self.h_state,
                v: self.v_state,
                p: self.p_state,
            });
        }
    }

    fn set_layer(&mut self, next_fh: Option<i32>, invoke: bool) {
        let next_layer = self.graph.layer_by_foothold(next_fh);
        if self.cur_layer == next_layer {
            return;
        }
        self.cur_layer = next_layer;
        let prev_fh = self.cur_layer_foothold.unwrap_or(-1);
        self.cur_layer_foothold = next_fh;
        if invoke {
            self.events.push(BehaviorEvent::LayerChanged {
                prev: prev_fh,
                next: self.cur_layer_foothold.unwrap_or(-1),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Foothold;

    fn flat(id: i32, x1: i32, x2: i32, y: i32, prev: i32, next: i32) -> Foothold {
        Foothold {
            id,
            layer: 0,
            group: 0,
            x1,
            y1: y,
            x2,
            y2: y,
            prev,
            next,
            piece: 0,
        }
    }

    fn life(x: i32, y: i32, fh: i32) -> LifeSeed {
        LifeSeed {
            id: 1,
            x,
            y,
            cy: y,
            flip: false,
            fh,
            rx0: None,
            rx1: None,
        }
    }

    fn controller(footholds: &[Foothold], life: LifeSeed) -> BehaviorController {
        let graph = FootholdGraph::build(footholds);
        let mut c = BehaviorController::new(&life, graph, true, false, true);
        c.init_random(BehaviorRandom::new(1));
        c.set_animation_list(&["stand", "move", "jump", "chase", "attack1", "skill1"]);
        c.set_speed(0, 0, 0);
        c.init_fly_state();
        c
    }

    #[test]
    fn graph_assigns_global_group_index_and_links() {
        let mut b = flat(2, 0, 100, 200, 1, 0);
        b.group = 1;
        let a = flat(1, -100, 0, 200, 0, 2);
        let graph = FootholdGraph::build(&[a, b]);
        assert_eq!(graph.group_index_by_foothold_index(1), 0);
        assert_eq!(graph.group_index_by_foothold_index(2), 1);
        assert_eq!(graph.get(1).unwrap().next_fh, Some(2));
        assert_eq!(graph.get(2).unwrap().prev_fh, Some(1));
        assert_eq!(graph.area, RectI::new(-100, 200, 200, 0));
    }

    #[test]
    fn state_sequence_matches_transitions() {
        let fhs = [flat(1, -100, 0, 200, 0, 2), flat(2, 0, 100, 200, 1, 0)];
        let mut c = controller(&fhs, life(10, 200, 2));
        c.reset();
        assert_eq!(c.b_state(), BaseState::Regen);
        c.set_base_idle();
        assert_eq!(c.b_state(), BaseState::Idle);
        c.set_hit();
        assert_eq!(c.b_state(), BaseState::Hit);
        assert!(matches!(
            c.drain_events().last(),
            Some(BehaviorEvent::MobHit)
        ));
        c.set_base_idle();
        c.set_died(true);
        assert_eq!(c.b_state(), BaseState::Died);
        assert!(c.block_revive);
        c.recover_died();
        assert_eq!(c.hp(), 100);
    }

    #[test]
    fn speed_uses_original_formula_and_clamp() {
        let fhs = [flat(1, -100, 100, 200, 0, 0)];
        let graph = FootholdGraph::build(&fhs);
        let mut c = BehaviorController::new(&life(0, 200, 1), graph, true, false, true);
        c.set_speed(50, 10, 100);
        assert_eq!(c.speed(), 187);
        assert_eq!(c.fly_speed(), 220);
        assert_eq!(c.chase_speed(), 200);
        c.set_speed(-80, -50, 0);
        assert_eq!(c.speed(), 25);
        assert_eq!(c.fly_speed(), 100);
    }

    #[test]
    fn walk_moves_and_stays_on_foothold() {
        let fhs = [flat(1, -400, 0, 200, 0, 2), flat(2, 0, 400, 200, 1, 0)];
        let mut c = controller(&fhs, life(-100, 200, 1));
        c.reset();
        c.set_base_idle();
        let dt = TimeSpan::from_millis(33);
        for _ in 0..300 {
            c.update(dt);
        }
        assert!((c.cur_pos().y - 200.0).abs() < 0.001);
        assert!(c.cur_pos().x >= -400.0 && c.cur_pos().x <= 400.0);
    }

    #[test]
    fn flying_controller_targets_a_foothold() {
        let fhs = [flat(1, -500, 0, 200, 0, 0), flat(2, 100, 500, 350, 0, 0)];
        let graph = FootholdGraph::build(&fhs);
        let mut c = BehaviorController::new(&life(0, 300, 0), graph, true, false, true);
        c.init_random(BehaviorRandom::new(7));
        c.set_animation_list(&["stand", "move", "fly"]);
        c.set_speed(0, 0, 0);
        c.init_fly_state();
        c.reset();
        c.set_base_idle();
        let dt = TimeSpan::from_millis(33);
        let mut moved = false;
        for _ in 0..120 {
            let before = c.cur_pos();
            c.update(dt);
            if (c.cur_pos().x - before.x).abs() > 0.01 {
                moved = true;
            }
        }
        assert!(moved);
        assert_eq!(c.v_state(), VerticalState::Fly);
    }
}
