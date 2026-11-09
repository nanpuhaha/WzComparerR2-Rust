//! `Coroutine.cs` — 프레임 단위 코루틴 스케줄러.
//!
//! C# 구현은 `yield return` 으로 컴파일러가 만든 `IEnumerator` 상태 머신을
//! `LinkedList<Coroutine>` 로 스케줄한다. Rust 에 `yield` 가 없으므로 문법을
//! 흉내내지 않고, **스케줄링 의미만** 명시적 상태로 옮긴다. 각 코루틴은
//! [`Frame`] 하나이고, `step()` 의 반환값이 C# `yield return` 의 세 경우와
//! 대응한다.
//!
//! | C# | 여기 |
//! |---|---|
//! | `yield return null;` | [`Step::Wait`] — 다음 update 까지 대기 |
//! | `yield return child;` | [`Step::Push`] — 자식을 스택에 push, 부모는 대기 |
//! | `yield break;` / 열거자 끝 | [`Step::Done`] — 프레임 pop |
//!
//! 원본 코루틴 본문이 `cm.StartCoroutine(...)`/`cm.StopCoroutine(...)` 을 직접
//! 부르는 것에 대응해, `step()` 은 [`Commands`] 를 받는다. 여기서 시작/정지한
//! 항목은 update 중 즉시가 아니라 **현재 항목의 처리가 끝난 뒤** 반영된다
//! (원본 `preAdd`/`preRemove`).
//!
//! # 원본 `CoroutineManager.Update` 의미론 (그대로)
//!
//! 1. runList 를 **순서대로** 돈다. 각 항목마다 `preAdd`/`preRemove` 를 비우고,
//!    현재 코루틴(스택 꼭대기)에서 `MoveNext()` 를 한 번 부른다.
//! 2. `MoveNext()` 가 `false` 면 `Prev`(부모)로 올라가 **같은 update 안에서**
//!    계속 `MoveNext()` 한다. 그래서 자식이 끝나는 순간 부모가 이어서 한 걸음
//!    더 진행한다.
//! 3. 한 걸음이 `Wait`/`Push` 를 내면 거기서 멈추고 다음 runList 항목으로 간다.
//! 4. 모든 프레임이 끝난 항목은 runList 에서 제거한다.
//! 5. update 중 추가된 항목은 runList **끝**에 붙으므로, 같은 update 안에서
//!    실행될 수 있다.
//!
//! # 원본에서 고치는 것
//!
//! - 원본에서 진행 중인 코루틴을 자기 자신에 대해 `StopCoroutine` 하면, 루프
//!   끝에서 같은 노드를 두 번 제거해 `InvalidOperationException` 이 난다.
//!   여기서는 두 번째 제거를 무시한다.
//! - `StartCoroutine` 된 뒤 같은 update 에서 `StopCoroutine` 되면 원본은
//!   아직 runList 에 없는 노드를 제거하려다 예외가 난다. 여기서는
//!   preRemove → preAdd 순서를 지켜 항목이 살아남는다(원본 순서와 동일).
//! - `WaitTaskCompletedCoroutine` 은 `Task` 대신 술어 프레임으로 표현한다
//!   ([`wait_until`]).

/// 코루틴(스케줄 항목) 핸들.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(pub u64);

/// `yield return` 결과.
pub enum Step {
    /// `yield return null;` — 다음 update 까지 대기.
    Wait,
    /// `yield return child;` — 자식 프레임 push.
    Push(Box<dyn Frame>),
    /// `yield break;` — 이 프레임 종료.
    Done,
}

/// 코루틴 본문이 스케줄러에 요청하는 동작 (`cm.StartCoroutine`/`StopCoroutine`).
pub struct Commands<'a> {
    pending_add: &'a mut Vec<Box<dyn Frame>>,
    pending_remove: &'a mut Vec<JobId>,
    next_id: &'a mut u64,
}

impl Commands<'_> {
    /// `StartCoroutine(IE)` — update 중이면 runList 끝에 붙는다.
    pub fn start<F: Frame + 'static>(&mut self, frame: F) -> JobId {
        self.start_boxed(Box::new(frame))
    }

    pub fn start_boxed(&mut self, frame: Box<dyn Frame>) -> JobId {
        let id = JobId(*self.next_id);
        *self.next_id += 1;
        self.pending_add.push(frame);
        id
    }

    /// `cm.Post(action)` — 첫 걸음에서 한 번 실행하고 끝나는 코루틴.
    pub fn post<F: FnOnce() + 'static>(&mut self, action: F) -> JobId {
        self.start(post(action))
    }

    /// `StopCoroutine` — 현재 항목의 처리가 끝난 뒤 반영된다.
    pub fn stop(&mut self, id: JobId) {
        if !self.pending_remove.contains(&id) {
            self.pending_remove.push(id);
        }
    }
}

/// 코루틴 한 프레임. `step()` 이 한 번의 `MoveNext()` 다.
pub trait Frame {
    fn step(&mut self, cm: &mut Commands<'_>) -> Step;
}

impl Frame for Box<dyn Frame> {
    fn step(&mut self, cm: &mut Commands<'_>) -> Step {
        (**self).step(cm)
    }
}

struct Job {
    stack: Vec<Box<dyn Frame>>,
}

/// `CoroutineManager` — runList/preAdd/preRemove.
#[derive(Default)]
pub struct CoroutineScheduler {
    jobs: Vec<Option<Job>>,
    run_list: Vec<JobId>,
    pending_add: Vec<Box<dyn Frame>>,
    pending_remove: Vec<JobId>,
    next_id: u64,
}

impl std::fmt::Debug for CoroutineScheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CoroutineScheduler")
            .field("run_list", &self.run_list)
            .finish_non_exhaustive()
    }
}

impl CoroutineScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// `StartCoroutine(IE)` / `StartCoroutine(Coroutine)`.
    pub fn start<F: Frame + 'static>(&mut self, frame: F) -> JobId {
        self.start_boxed(Box::new(frame))
    }

    pub fn start_boxed(&mut self, frame: Box<dyn Frame>) -> JobId {
        let id = JobId(self.next_id);
        self.next_id += 1;
        self.jobs.push(Some(Job { stack: vec![frame] }));
        self.run_list.push(id);
        id
    }

    /// `cm.Post(action)`.
    pub fn post<F: FnOnce() + 'static>(&mut self, action: F) -> JobId {
        self.start(post(action))
    }

    /// `StopCoroutine`.
    pub fn stop(&mut self, id: JobId) {
        if let Some(pos) = self.run_list.iter().position(|job| *job == id) {
            self.run_list.remove(pos);
        }
        if let Some(slot) = self.jobs.get_mut(id.0 as usize) {
            *slot = None;
        }
    }

    /// runList 길이 (C# `runList.Count`).
    pub fn len(&self) -> usize {
        self.run_list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.run_list.is_empty()
    }

    /// 현재 runList 순서 (테스트/디버깅용).
    pub fn run_order(&self) -> &[JobId] {
        &self.run_list
    }

    /// 스택 깊이 (최상위 프레임 포함). 제거된 항목은 `None`.
    pub fn stack_depth(&self, id: JobId) -> Option<usize> {
        self.jobs
            .get(id.0 as usize)
            .and_then(|slot| slot.as_ref())
            .map(|job| job.stack.len())
    }

    /// `CoroutineManager.Update(gameTime)` — 시간 인자는 원본에서도 쓰이지 않는다.
    pub fn update(&mut self) {
        let mut i = 0;
        while i < self.run_list.len() {
            let id = self.run_list[i];
            self.pending_add.clear();
            self.pending_remove.clear();

            let remove_me = self.step_job(id);

            // preRemove 반영.
            let mut removed_current = false;
            for rid in std::mem::take(&mut self.pending_remove) {
                if let Some(pos) = self.run_list.iter().position(|job| *job == rid) {
                    self.run_list.remove(pos);
                    if pos < i {
                        i -= 1;
                    } else if pos == i {
                        removed_current = true;
                    }
                }
                if let Some(slot) = self.jobs.get_mut(rid.0 as usize) {
                    *slot = None;
                }
            }
            // preAdd 반영: id 순서대로 슬롯을 채우고 runList 끝에 붙인다.
            for frame in std::mem::take(&mut self.pending_add) {
                let id = JobId(self.jobs.len() as u64);
                self.jobs.push(Some(Job { stack: vec![frame] }));
                self.run_list.push(id);
            }

            if remove_me {
                // C# 은 현재 노드를 제거한 뒤 `node.Previous` 로 되돌아간다.
                if !removed_current {
                    self.run_list.remove(i);
                }
            } else if !removed_current {
                i += 1;
            }
        }
    }

    /// 한 항목을 꼭대기부터 `Prev` 방향으로 훑는다. 모든 프레임이 끝났으면 `true`.
    fn step_job(&mut self, id: JobId) -> bool {
        // `Commands` 가 `&mut self` 의 다른 필드를 빌릴 수 있도록 잡을 꺼낸다.
        let slot = self.jobs.get_mut(id.0 as usize);
        let job = match slot.map(Option::take) {
            Some(Some(job)) => job,
            _ => return true,
        };
        let mut job = job;
        let mut remove_me = true;
        while let Some(frame) = job.stack.last_mut() {
            let mut cm = Commands {
                pending_add: &mut self.pending_add,
                pending_remove: &mut self.pending_remove,
                next_id: &mut self.next_id,
            };
            match frame.step(&mut cm) {
                Step::Done => {
                    job.stack.pop();
                }
                Step::Wait => {
                    remove_me = false;
                    break;
                }
                Step::Push(child) => {
                    job.stack.push(child);
                    remove_me = false;
                    break;
                }
            }
        }
        if remove_me {
            // 슬롯은 이미 비어 있다 (`take`).
        } else {
            self.jobs[id.0 as usize] = Some(job);
        }
        remove_me
    }
}

/// `CoroutineManager.Post(action)` — 첫 update 에서 한 번 실행하고 끝난다.
///
/// C# `InvokeActionCoroutine` 은 생성자에서 `GetEnumerator()` 를 부르지만
/// 제너레이터 본문은 첫 `MoveNext()` 에서 실행된다. 즉 실제 실행 시점은
/// **다음 update** 다.
pub struct Post<F: FnOnce()> {
    action: Option<F>,
}

impl<F: FnOnce()> Post<F> {
    pub fn new(action: F) -> Self {
        Self {
            action: Some(action),
        }
    }
}

impl<F: FnOnce()> Frame for Post<F> {
    fn step(&mut self, _cm: &mut Commands<'_>) -> Step {
        if let Some(action) = self.action.take() {
            action();
        }
        Step::Done
    }
}

/// `cm.Post(action)` 대응 편의 함수.
pub fn post<F: FnOnce() + 'static>(action: F) -> Box<dyn Frame> {
    Box::new(Post::new(action))
}

/// `n` 번의 update 를 기다린 뒤 끝난다 (`yield return null;` × n).
#[derive(Debug, Clone, Default)]
pub struct WaitFrames {
    remaining: u32,
}

impl WaitFrames {
    pub fn new(updates: u32) -> Self {
        Self { remaining: updates }
    }
}

impl Frame for WaitFrames {
    fn step(&mut self, _cm: &mut Commands<'_>) -> Step {
        if self.remaining == 0 {
            Step::Done
        } else {
            self.remaining -= 1;
            Step::Wait
        }
    }
}

/// `WaitTaskCompletedCoroutine` 의 비-Task 표현. 술어가 참이 되면 끝난다.
///
/// 원본도 첫 `MoveNext()` 에서 `IsCompleted` 를 먼저 보므로, 처음부터
/// 완료 상태면 한 update 도 기다리지 않는다.
pub struct WaitUntil<F: FnMut() -> bool> {
    predicate: F,
}

impl<F: FnMut() -> bool> WaitUntil<F> {
    pub fn new(predicate: F) -> Self {
        Self { predicate }
    }
}

impl<F: FnMut() -> bool> Frame for WaitUntil<F> {
    fn step(&mut self, _cm: &mut Commands<'_>) -> Step {
        if (self.predicate)() {
            Step::Done
        } else {
            Step::Wait
        }
    }
}

/// 술어가 참이 될 때까지 대기하는 프레임.
pub fn wait_until<F: FnMut() -> bool + 'static>(predicate: F) -> Box<dyn Frame> {
    Box::new(WaitUntil::new(predicate))
}

/// update 횟수만큼 기다리는 프레임.
pub fn wait_frames(updates: u32) -> Box<dyn Frame> {
    Box::new(WaitFrames::new(updates))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    /// 스크립트 프레임 — C# 제너레이터 본문을 값으로 표현한 것.
    /// 하네스(`mapmisc` 의 `coroutine` 절)가 같은 스크립트를 C# 제너레이터로
    /// 실행해 결과를 대조한다.
    pub enum Act {
        Wait,
        /// `label;` 실행 후 `yield return null;`
        Do(&'static str),
        /// `label;` 실행 후 `yield break;`
        DoEnd(&'static str),
        /// `yield return <script>;`
        Push(Vec<Act>),
        /// `cm.StartCoroutine(<script>);` — 시작한 id 를 `started` 에 기록.
        Start(Vec<Act>),
    }

    struct Script {
        acts: VecDeque<Act>,
        log: Rc<RefCell<Vec<String>>>,
        started: Rc<RefCell<Vec<JobId>>>,
    }

    impl Frame for Script {
        fn step(&mut self, cm: &mut Commands<'_>) -> Step {
            match self.acts.pop_front() {
                None => Step::Done,
                Some(Act::Wait) => Step::Wait,
                Some(Act::Do(label)) => {
                    self.log.borrow_mut().push(label.to_string());
                    Step::Wait
                }
                Some(Act::DoEnd(label)) => {
                    self.log.borrow_mut().push(label.to_string());
                    Step::Done
                }
                Some(Act::Push(acts)) => Step::Push(Box::new(Script {
                    acts: acts.into(),
                    log: self.log.clone(),
                    started: self.started.clone(),
                })),
                Some(Act::Start(acts)) => {
                    let id = cm.start(Script {
                        acts: acts.into(),
                        log: self.log.clone(),
                        started: self.started.clone(),
                    });
                    self.started.borrow_mut().push(id);
                    // C# 제너레이터는 이 문장 뒤에서 `yield return null` 을 만난다.
                    Step::Wait
                }
            }
        }
    }

    /// 스크립트를 `updates` 번 돌리고 (update 별 실행 라벨, update 별 runList 길이)를 낸다.
    fn run(script: Vec<Act>, updates: usize) -> (Vec<Vec<String>>, Vec<usize>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let started = Rc::new(RefCell::new(Vec::new()));
        let mut scheduler = CoroutineScheduler::new();
        scheduler.start(Script {
            acts: script.into(),
            log: log.clone(),
            started: started.clone(),
        });
        let mut per_update = Vec::new();
        let mut lengths = Vec::new();
        for _ in 0..updates {
            log.borrow_mut().clear();
            scheduler.update();
            per_update.push(log.borrow().clone());
            lengths.push(scheduler.len());
        }
        (per_update, lengths)
    }

    fn labels(per_update: &[Vec<String>]) -> Vec<&str> {
        per_update.iter().flatten().map(String::as_str).collect()
    }

    #[test]
    fn empty_coroutine_is_removed_on_first_update() {
        let (per_update, lengths) = run(vec![], 3);
        assert!(labels(&per_update).is_empty());
        assert_eq!(lengths, [0, 0, 0]);
    }

    #[test]
    fn wait_holds_until_next_update() {
        // [wait, do(a), do(b)] — update1: wait, update2: a, update3: b.
        let (per_update, lengths) = run(vec![Act::Wait, Act::Do("a"), Act::Do("b")], 5);
        assert_eq!(per_update[0], Vec::<String>::new());
        assert_eq!(per_update[1], ["a"]);
        assert_eq!(per_update[2], ["b"]);
        // 마지막 Action 이 yield 하므로 update4 에 Done → 제거.
        assert_eq!(lengths, [1, 1, 1, 0, 0]);
    }

    #[test]
    fn pushed_child_runs_next_update_and_parent_resumes_in_same_update() {
        // root: [do(r0), push(child: [do(c0), wait]), doend(r1)]
        //
        // update1: r0, Push(child)                  → child 는 다음 update.
        // update2: c0, wait                          → child 대기
        // update5: child Done → pop → parent r1      (같은 update!)
        let (per_update, lengths) = run(
            vec![
                Act::Do("r0"),
                Act::Push(vec![Act::Do("c0"), Act::Wait]),
                Act::DoEnd("r1"),
            ],
            6,
        );
        assert_eq!(labels(&per_update), ["r0", "c0", "r1"]);
        assert_eq!(lengths, [1, 1, 1, 1, 0, 0]);
    }

    #[test]
    fn nested_chain_unwinds_in_one_update() {
        // 3단: root → mid → leaf(즉시 Done)
        // update1: root wait … update4: mid push leaf … update5: 모두 풀린다.
        let (per_update, lengths) = run(
            vec![
                Act::Wait,
                Act::Push(vec![Act::Wait, Act::Push(vec![]), Act::DoEnd("mid-done")]),
                Act::DoEnd("root-done"),
            ],
            8,
        );
        assert_eq!(per_update[4], ["mid-done", "root-done"]);
        assert_eq!(lengths, [1, 1, 1, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn post_runs_on_next_update_only() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut scheduler = CoroutineScheduler::new();
        let l = log.clone();
        scheduler.post(move || l.borrow_mut().push("posted".to_string()));
        assert!(log.borrow().is_empty());
        scheduler.update();
        assert_eq!(*log.borrow(), ["posted"]);
        assert_eq!(scheduler.len(), 0);
    }

    #[test]
    fn start_during_update_runs_at_end_of_same_update() {
        let (per_update, lengths) = run(vec![Act::Start(vec![Act::DoEnd("child")])], 2);
        assert_eq!(per_update[0], ["child"]);
        assert_eq!(lengths, [1, 0]);
    }

    #[test]
    fn multiple_jobs_run_in_start_order() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut scheduler = CoroutineScheduler::new();
        for label in ["a", "b"] {
            let l = log.clone();
            scheduler.start(Script {
                acts: vec![Act::DoEnd(label)].into(),
                log: l,
                started: Rc::new(RefCell::new(Vec::new())),
            });
        }
        scheduler.update();
        assert_eq!(*log.borrow(), ["a", "b"]);
        assert_eq!(scheduler.len(), 0);
    }

    #[test]
    fn stop_before_update_removes_job() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut scheduler = CoroutineScheduler::new();
        let id = scheduler.start(Script {
            acts: vec![Act::DoEnd("x")].into(),
            log: log.clone(),
            started: Rc::new(RefCell::new(Vec::new())),
        });
        scheduler.stop(id);
        scheduler.update();
        assert!(log.borrow().is_empty());
        assert!(scheduler.is_empty());
        assert_eq!(scheduler.stack_depth(id), None);
    }

    #[test]
    fn stop_self_during_update_does_not_panic() {
        // 스크립트 프레임이 자기 자신을 멈추는 경우: 원본은 이중 제거로 예외.
        struct SelfStopper(JobId);
        impl Frame for SelfStopper {
            fn step(&mut self, cm: &mut Commands<'_>) -> Step {
                cm.stop(self.0);
                Step::Wait
            }
        }
        let mut scheduler = CoroutineScheduler::new();
        let id = scheduler.start(SelfStopper(JobId(0)));
        assert_eq!(id, JobId(0));
        scheduler.update();
        assert!(scheduler.is_empty());
        // 다음 update 도 안전.
        scheduler.update();
        assert!(scheduler.is_empty());
    }

    #[test]
    fn stop_other_job_before_it_is_visited() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut scheduler = CoroutineScheduler::new();

        struct StopOther(Rc<RefCell<Option<JobId>>>);
        impl Frame for StopOther {
            fn step(&mut self, cm: &mut Commands<'_>) -> Step {
                if let Some(id) = *self.0.borrow() {
                    cm.stop(id);
                }
                Step::Wait
            }
        }

        // stopper 가 먼저 runList 에 들어가고, 그 다음 victim 을 시작한다.
        let target = Rc::new(RefCell::new(None));
        let stopper = scheduler.start(StopOther(target.clone()));
        let victim = scheduler.start(Script {
            acts: vec![Act::DoEnd("victim")].into(),
            log: log.clone(),
            started: Rc::new(RefCell::new(Vec::new())),
        });
        *target.borrow_mut() = Some(victim);

        scheduler.update();
        // 첫 항목이 두 번째 항목을 방문 전에 멈춘다.
        assert!(log.borrow().is_empty());
        assert_eq!(scheduler.run_order(), &[stopper]);
    }

    #[test]
    fn wait_until_finishes_when_predicate_true() {
        let flag = Rc::new(RefCell::new(false));
        let mut scheduler = CoroutineScheduler::new();
        let f = flag.clone();
        scheduler.start(wait_until(move || *f.borrow()));
        scheduler.update();
        scheduler.update();
        assert_eq!(scheduler.len(), 1);
        *flag.borrow_mut() = true;
        scheduler.update();
        assert_eq!(scheduler.len(), 0);
    }

    #[test]
    fn wait_frames_counts_updates() {
        let mut scheduler = CoroutineScheduler::new();
        scheduler.start(wait_frames(2));
        scheduler.update();
        assert_eq!(scheduler.len(), 1);
        scheduler.update();
        assert_eq!(scheduler.len(), 1);
        scheduler.update();
        assert_eq!(scheduler.len(), 0);
    }
}
