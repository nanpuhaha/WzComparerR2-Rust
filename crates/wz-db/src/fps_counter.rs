//! `FpsCounter.cs` — 시간 기반 업데이트/드로우 카운터.
//!
//! 원본은 `DrawableGameComponent` 라 XNA `Game` 인스턴스 없이는 생성할 수
//! 없다. 하지만 `Update`/`Draw` 본문은 `TimeSpan`/`Stopwatch` 만 쓴다. 그래서
//! 기반 클래스와 그리기만 떼고 두 경로를 그대로 옮긴다.
//!
//! # 두 경로
//!
//! - **game time 경로** (`UseStopwatch == false`): `gameTime.TotalGameTime -
//!   last` 가 `CountInterval` 이상이면 `count / elapsed.TotalSeconds`.
//!   `lastUpdate`/`lastDraw` 는 **`TimeSpan.Zero` 에서 시작**하고, 갱신은
//!   간격을 넘겼을 때만 한다. 그래서 첫 측정은 게임 시작(0)부터의 시간이다.
//! - **stopwatch 경로** (`UseStopwatch == true`): 누적 실행 시간으로 잰다.
//!   첫 호출은 스톱워치를 켜고 **return** 한다(그 프레임은 측정하지 않는다).
//!   간격을 넘기면 `Reset()` → 측정 → 카운터 0 → `Start()`.
//!
//! 시간은 `TimeSpan.Ticks`(100ns) 정수로 다룬다. `TotalSeconds` 는
//! `ticks / 10_000_000.0` 이므로 이 나눗셈을 그대로 재현하면 C# 과 비트 단위로
//! 같은 값이 나온다 (double 나눗셈 한 번).
//!
//! `Stopwatch.Elapsed` 를 `TimeSpan` 으로 바꾸는 주파수 변환은 입력이다 —
//! 여기서는 이미 변환된 ticks 를 받는다.

/// `TimeSpan.TicksPerSecond`.
pub const TICKS_PER_SECOND: i64 = 10_000_000;

/// `TimeSpan.FromMilliseconds` 대응 (정수 ms).
pub fn ticks_from_millis(ms: i64) -> i64 {
    ms.saturating_mul(TICKS_PER_SECOND / 1000)
}

fn per_second(count: i32, elapsed_ticks: i64) -> f64 {
    // C#: `updateCount / totalElapsed.TotalSeconds` (int / double).
    count as f64 / (elapsed_ticks as f64 / TICKS_PER_SECOND as f64)
}

/// `FpsCounter` — Update/Draw 각각 독립된 카운터.
#[derive(Debug, Clone, PartialEq)]
pub struct FpsCounter {
    count_interval_ticks: i64,
    use_stopwatch: bool,
    update_per_sec: f64,
    draw_per_sec: f64,
    last_update_ticks: i64,
    update_count: i32,
    update_running: bool,
    last_draw_ticks: i64,
    draw_count: i32,
    draw_running: bool,
}

impl Default for FpsCounter {
    fn default() -> Self {
        Self::new()
    }
}

impl FpsCounter {
    /// `new FpsCounter(game)` — `CountInterval = 1s`.
    pub fn new() -> Self {
        Self {
            count_interval_ticks: TICKS_PER_SECOND,
            use_stopwatch: false,
            update_per_sec: 0.0,
            draw_per_sec: 0.0,
            last_update_ticks: 0,
            update_count: 0,
            update_running: false,
            last_draw_ticks: 0,
            draw_count: 0,
            draw_running: false,
        }
    }

    pub fn count_interval_ticks(&self) -> i64 {
        self.count_interval_ticks
    }

    pub fn set_count_interval_ticks(&mut self, ticks: i64) {
        self.count_interval_ticks = ticks;
    }

    pub fn set_count_interval_millis(&mut self, ms: i64) {
        self.set_count_interval_ticks(ticks_from_millis(ms));
    }

    pub fn use_stopwatch(&self) -> bool {
        self.use_stopwatch
    }

    pub fn set_use_stopwatch(&mut self, use_stopwatch: bool) {
        self.use_stopwatch = use_stopwatch;
    }

    /// `UpdatePerSec`.
    pub fn update_per_sec(&self) -> f64 {
        self.update_per_sec
    }

    /// `DrawPerSec`.
    pub fn draw_per_sec(&self) -> f64 {
        self.draw_per_sec
    }

    /// `Update(gameTime)`.
    ///
    /// `game_time_ticks` 는 `gameTime.TotalGameTime`, `stopwatch_ticks` 는
    /// `swUpdate.Elapsed` 다. stopwatch 값은 `UseStopwatch` 일 때만 쓰인다.
    pub fn update(&mut self, game_time_ticks: i64, stopwatch_ticks: i64) {
        self.update_count += 1;
        if self.use_stopwatch {
            if !self.update_running {
                self.update_running = true;
                return;
            }
            let elapsed = stopwatch_ticks;
            if elapsed >= self.count_interval_ticks {
                self.update_running = false;
                self.update_per_sec = per_second(self.update_count, elapsed);
                self.update_count = 0;
                self.update_running = true;
            }
        } else {
            let elapsed = game_time_ticks - self.last_update_ticks;
            if elapsed >= self.count_interval_ticks {
                self.update_per_sec = per_second(self.update_count, elapsed);
                self.update_count = 0;
                self.last_update_ticks = game_time_ticks;
            }
        }
    }

    /// `Draw(gameTime)` — `update` 와 같은 규칙, 독립 상태.
    pub fn draw(&mut self, game_time_ticks: i64, stopwatch_ticks: i64) {
        self.draw_count += 1;
        if self.use_stopwatch {
            if !self.draw_running {
                self.draw_running = true;
                return;
            }
            let elapsed = stopwatch_ticks;
            if elapsed >= self.count_interval_ticks {
                self.draw_running = false;
                self.draw_per_sec = per_second(self.draw_count, elapsed);
                self.draw_count = 0;
                self.draw_running = true;
            }
        } else {
            let elapsed = game_time_ticks - self.last_draw_ticks;
            if elapsed >= self.count_interval_ticks {
                self.draw_per_sec = per_second(self.draw_count, elapsed);
                self.draw_count = 0;
                self.last_draw_ticks = game_time_ticks;
            }
        }
    }

    pub fn update_count(&self) -> i32 {
        self.update_count
    }

    pub fn draw_count(&self) -> i32 {
        self.draw_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_interval_is_one_second() {
        let counter = FpsCounter::new();
        assert_eq!(counter.count_interval_ticks(), TICKS_PER_SECOND);
        assert_eq!(counter.update_per_sec(), 0.0);
        assert_eq!(counter.draw_per_sec(), 0.0);
    }

    #[test]
    fn game_time_path_counts_from_zero() {
        let mut counter = FpsCounter::new();
        // 100ms 프레임 10번 → 정확히 1초에서 측정.
        let mut t = 0;
        for _ in 0..10 {
            t += ticks_from_millis(100);
            counter.update(t, 0);
        }
        assert_eq!(counter.update_per_sec(), 10.0);
        assert_eq!(counter.update_count(), 0);

        // 이후 1초 동안 20프레임(50ms) → 20.
        let mut frames = 0;
        for _ in 0..20 {
            t += ticks_from_millis(50);
            counter.update(t, 0);
            frames += 1;
        }
        assert_eq!(counter.update_per_sec(), 20.0);
        assert_eq!(frames, 20);
    }

    #[test]
    fn game_time_path_first_measurement_spans_from_origin() {
        // 간격을 2초로 늘리면 첫 t=1초 호출은 아직 측정하지 않는다.
        let mut counter = FpsCounter::new();
        counter.set_count_interval_millis(2000);
        counter.update(TICKS_PER_SECOND, 0);
        assert_eq!(counter.update_per_sec(), 0.0);
        assert_eq!(counter.update_count(), 1);
        counter.update(2 * TICKS_PER_SECOND, 0);
        // 2 카운트 / 2.0s.
        assert_eq!(counter.update_per_sec(), 1.0);
    }

    #[test]
    fn draw_tracks_independently() {
        let mut counter = FpsCounter::new();
        let mut t = 0;
        for _ in 0..10 {
            t += ticks_from_millis(100);
            counter.draw(t, 0);
        }
        assert_eq!(counter.draw_per_sec(), 10.0);
        assert_eq!(counter.update_per_sec(), 0.0);
        // update 를 한 번도 부르지 않았으므로 update 카운트는 0.
        assert_eq!(counter.update_count(), 0);
        assert_eq!(counter.draw_count(), 0);
    }

    #[test]
    fn stopwatch_path_skips_first_frame() {
        let mut counter = FpsCounter::new();
        counter.set_use_stopwatch(true);
        // 첫 호출: 스톱워치 시작만.
        counter.update(0, 0);
        assert_eq!(counter.update_per_sec(), 0.0);
        assert_eq!(counter.update_count(), 1);
        // 10프레임 / 1초. 첫 프레임은 스톱워치만 켜지만 카운트에는 들어간다.
        for n in 1..=10 {
            counter.update(0, n * ticks_from_millis(100));
        }
        assert_eq!(counter.update_per_sec(), 11.0);
        assert_eq!(counter.update_count(), 0);
        // 이후 20프레임 / 1초.
        for n in 1..=20 {
            counter.update(0, n * ticks_from_millis(50));
        }
        assert_eq!(counter.update_per_sec(), 20.0);
    }

    #[test]
    fn zero_interval_produces_infinity_like_csharp() {
        let mut counter = FpsCounter::new();
        counter.set_count_interval_ticks(0);
        counter.update(0, 0);
        // 1 / 0.0 → +inf (C# double 나눗셈과 동일).
        assert!(counter.update_per_sec().is_infinite());
        assert!(counter.update_per_sec() > 0.0);
    }

    #[test]
    fn millis_conversion_saturates() {
        assert_eq!(ticks_from_millis(1000), TICKS_PER_SECOND);
        assert_eq!(ticks_from_millis(0), 0);
        assert_eq!(ticks_from_millis(i64::MAX), i64::MAX);
    }
}
