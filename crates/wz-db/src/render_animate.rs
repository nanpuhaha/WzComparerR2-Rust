//! `RenderAnimate.cs` 타임라인 + `Patches/RenderPatch.UpdateCurrentFrameIndex` 포트.
//!
//! 원본에서 실제 계산은 두 곳에 나뉘어 있다.
//!
//! 1. `RenderAnimate.UpdateTimeLine` — 프레임 delay 누적 배열 (`timeLine[i+1] =
//!    timeLine[i] + frames[i].Delay`, `timeLine[0] = 0`).
//! 2. `RenderPatch.UpdateCurrentFrameIndex(TimeSpan totalTime, out float played)`
//!    — 전체 시간/재생 시작 시각/`Repeat` 로 현재 프레임 인덱스와 구간 보간
//!    비율을 구한다.
//!
//! # 원본 의미론
//!
//! - `Repeat <= 0 || Repeat >= frames.Length` 면 **전체 프레임 반복**.
//! - `Repeat > 0 && Repeat < frames.Length` 면 첫 사이클은 전체, 이후에는
//!   `Repeat` 프레임부터 끝까지만 반복한다.
//! - 누적 시간이 0 이하(`timeLine[last] <= 0`)면 인덱스 0, 비율 0.
//! - 반복 구간 길이가 0 이하이면 `Repeat` 인덱스를 그대로 돌려준다.
//! - `totalTime`/`playStateChangedTime` 은 `TimeSpan` 이므로 밀리초 double
//!   (`Ticks / 10000.0`) 로 계산한다.

/// `RenderAnimate.UpdateTimeLine` — 프레임 delay → 누적 타임라인.
///
/// `delays` 가 비면 `[0]` (원본과 동일).
pub fn build_timeline(delays: &[i32]) -> Vec<i32> {
    if delays.is_empty() {
        return vec![0];
    }
    let mut timeline = vec![0; delays.len() + 1];
    for (i, &delay) in delays.iter().enumerate() {
        timeline[i + 1] = timeline[i] + delay;
    }
    timeline
}

/// `RenderAnimate` — 프레임 delay 배열 + `Repeat` + 타임라인.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderAnimate {
    delays: Vec<i32>,
    repeat: i32,
    timeline: Vec<i32>,
}

impl RenderAnimate {
    pub fn new(delays: Vec<i32>) -> Self {
        let timeline = build_timeline(&delays);
        Self {
            delays,
            repeat: 0,
            timeline,
        }
    }

    /// `RenderAnimate.Length` — 프레임 수 (`frames == null` 이면 -1 이지만
    /// 여기서는 항상 배열이 있다).
    pub fn length(&self) -> i32 {
        self.delays.len() as i32
    }

    pub fn repeat(&self) -> i32 {
        self.repeat
    }

    /// `RenderAnimate.Repeat` setter — 타임라인은 다시 만들지 않는다.
    pub fn set_repeat(&mut self, repeat: i32) {
        self.repeat = repeat;
    }

    pub fn delays(&self) -> &[i32] {
        &self.delays
    }

    pub fn timeline(&self) -> &[i32] {
        &self.timeline
    }

    /// `RenderPatch.UpdateCurrentFrameIndex(totalTime, out framePlayed)`.
    pub fn frame_index(&self, total_ms: f64, play_state_changed_ms: f64) -> (i32, f32) {
        update_current_frame_index(
            &self.timeline,
            self.repeat,
            self.delays.len(),
            total_ms,
            play_state_changed_ms,
        )
    }
}

/// `RenderPatch.UpdateCurrentFrameIndex` 본문 이식 — `(index, framePlayed)`.
///
/// `timeline` 은 [`build_timeline`] 결과이고 `frames_len` 은 프레임 수다.
pub fn update_current_frame_index(
    timeline: &[i32],
    repeat: i32,
    frames_len: usize,
    total_ms: f64,
    play_state_changed_ms: f64,
) -> (i32, f32) {
    if frames_len == 0 || timeline.len() <= 1 {
        return (-1, 0.0);
    }
    let last = timeline[timeline.len() - 1];
    if last <= 0 {
        return (0, 0.0);
    }

    let mut ms = total_ms - play_state_changed_ms;
    let mut start_time_line = 1usize;

    if repeat <= 0 || repeat as usize >= frames_len {
        // 전체 프레임 반복.
        ms %= last as f64;
    } else if ms < last as f64 {
        // 첫 사이클.
        ms %= last as f64;
    } else {
        // 반복 구간 (Repeat 프레임부터 끝까지).
        start_time_line = repeat as usize + 1;
        ms -= last as f64;
        let new_delay = last - timeline[repeat as usize];
        if new_delay <= 0 {
            return (repeat, 0.0);
        }
        ms = ms % new_delay as f64 + timeline[repeat as usize] as f64;
    }

    for i in start_time_line..timeline.len() {
        let cur = timeline[i] as f64;
        if ms < cur {
            let prev = timeline[i - 1] as f64;
            let played = (ms - prev) / (cur - prev);
            return (i as i32 - 1, played as f32);
        }
    }
    (repeat, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_accumulates_delays() {
        let mut anim = RenderAnimate::new(vec![100, 200, 300]);
        assert_eq!(anim.timeline(), &[0, 100, 300, 600]);
        assert_eq!(anim.length(), 3);
        anim.set_repeat(2);
        assert_eq!(anim.repeat(), 2);
        assert_eq!(build_timeline(&[]), vec![0]);
    }

    #[test]
    fn whole_frame_loop_wraps_by_total_duration() {
        let anim = RenderAnimate::new(vec![100, 200, 300]);
        assert_eq!(anim.frame_index(0.0, 0.0), (0, 0.0));
        assert_eq!(anim.frame_index(50.0, 0.0), (0, 0.5));
        assert_eq!(anim.frame_index(150.0, 0.0), (1, 0.25));
        // 600ms → 0 으로 되돌아간다.
        assert_eq!(anim.frame_index(600.0, 0.0), (0, 0.0));
        assert_eq!(anim.frame_index(650.0, 0.0), (0, 0.5));
    }

    #[test]
    fn repeat_loop_starts_at_repeat_frame() {
        // repeat=1: 첫 사이클 600ms 후에는 [100,600) 구간만 반복.
        let mut anim = RenderAnimate::new(vec![100, 200, 300]);
        anim.set_repeat(1);
        // 첫 사이클.
        assert_eq!(anim.frame_index(150.0, 0.0), (1, 0.25));
        // 600 + 0 → 반복 구간 시작(timeline[1] = 100)이므로 인덱스 1.
        let (index, played) = anim.frame_index(600.0, 0.0);
        assert_eq!(index, 1);
        assert_eq!(played, 0.0);
        // 600 + 100 → 반복 구간 100ms 진행 (인덱스 1 의 50%).
        assert_eq!(anim.frame_index(700.0, 0.0), (1, 0.5));
        // 600 + 300 → 반복 구간 300ms 진행 = 인덱스 2 의 1/3.
        let (index, played) = anim.frame_index(900.0, 0.0);
        assert_eq!(index, 2);
        assert!((played - 1.0 / 3.0).abs() < 1e-6);
        // 반복 구간 길이 500 → 1200ms 는 100 + (500 % 500) = 200 → 인덱스 1 의 50%.
        assert_eq!(anim.frame_index(1200.0, 0.0), (1, 0.5));
    }

    #[test]
    fn zero_length_repeat_returns_repeat_index() {
        // repeat=2, 구간 길이 0 (마지막 프레임 delay 0).
        let mut anim = RenderAnimate::new(vec![100, 100, 0]);
        anim.set_repeat(2);
        assert_eq!(anim.frame_index(500.0, 0.0), (2, 0.0));
    }

    #[test]
    fn zero_total_delay_yields_first_frame() {
        let anim = RenderAnimate::new(vec![0, 0]);
        assert_eq!(anim.frame_index(1234.0, 0.0), (0, 0.0));
        let empty = RenderAnimate::new(vec![]);
        assert_eq!(empty.frame_index(0.0, 0.0), (-1, 0.0));
    }

    #[test]
    fn play_state_offset_subtracts() {
        let anim = RenderAnimate::new(vec![100, 200]);
        assert_eq!(anim.frame_index(1000.0, 900.0), (1, 0.0));
        assert_eq!(anim.frame_index(1000.0, 850.0), (1, 0.25));
    }
}
