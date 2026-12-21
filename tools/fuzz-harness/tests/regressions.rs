//! 퍼징이 찾은 입력(`fuzz/regressions/<타깃>/`)과 합성 시드를 타깃 본문에 다시 넣는다(#46).
//!
//! 패닉이면 시험이 실패한다. 과할당은 이 시험 바이너리의 전역 할당자가 가장 큰 한 번의 할당
//! 요청을 재서 잡는다(퍼저의 `-malloc_limit_mb` 와 같은 기준).

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// 한 번의 할당 요청 상한. `fuzz.yml` 의 `-malloc_limit_mb` 와 같다.
const MAX_SINGLE_ALLOC: usize = 256 << 20;

/// 가장 큰 할당 요청 크기를 기록하는 할당자. 할당 자체는 `System` 에 맡긴다.
struct Largest;

static LARGEST: AtomicUsize = AtomicUsize::new(0);

#[expect(
    unsafe_code,
    reason = "GlobalAlloc 은 unsafe trait 이다. System 에 그대로 넘기고 크기만 기록한다"
)]
unsafe impl GlobalAlloc for Largest {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        // SAFETY: 호출자가 지킨 `GlobalAlloc::alloc` 계약을 그대로 넘긴다.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        // SAFETY: 위와 같다.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        LARGEST.fetch_max(new_size, Ordering::Relaxed);
        // SAFETY: 위와 같다.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: 위와 같다.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Largest = Largest;

fn regressions_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/regressions")
}

#[test]
fn every_regressions_dir_names_a_known_target() {
    let dir = regressions_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(
            fuzz_harness::TARGETS.iter().any(|(t, _)| *t == name),
            "알 수 없는 타깃 디렉터리: {name}"
        );
    }
}

#[test]
fn regression_inputs_do_not_panic() {
    let start = Instant::now();
    let mut count = 0;
    for (target, run) in fuzz_harness::TARGETS {
        let Ok(entries) = std::fs::read_dir(regressions_dir().join(target)) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            let data = std::fs::read(&path).unwrap();
            // 다른 시험 스레드의 할당이 섞일 수 있지만, 이 파일의 시험은 상한보다 크게 잡지 않는다.
            LARGEST.store(0, Ordering::Relaxed);
            run(&data);
            let largest = LARGEST.load(Ordering::Relaxed);
            assert!(
                largest <= MAX_SINGLE_ALLOC,
                "{}: 한 번에 {largest} 바이트 할당",
                path.display()
            );
            count += 1;
        }
    }
    assert!(count > 0, "회귀 시드가 하나도 없다");
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn seeds_run_and_cover_every_target() {
    let seeds = fuzz_harness::seeds();
    for (target, run) in fuzz_harness::TARGETS {
        let mine: Vec<_> = seeds.iter().filter(|(t, _, _)| t == target).collect();
        assert!(!mine.is_empty(), "{target} 시드가 없다");
        for (_, _, bytes) in mine {
            run(bytes);
        }
    }
}

/// 합성 WZ 시드는 실제로 열리고 이미지까지 파싱된다(시드가 파서 깊이 들어가는지).
#[test]
fn archive_seeds_open() {
    use std::sync::Arc;
    for (target, name, bytes) in fuzz_harness::seeds() {
        if target != "wz_archive" {
            continue;
        }
        let src: Arc<dyn wz_pool::ByteSource> =
            Arc::new(wz_pool::MemorySource::named(bytes, "Data/Mob/Mob_000.wz"));
        let archive =
            wz_core::WzArchive::open_source(src, 0).unwrap_or_else(|e| panic!("{name}: {e}"));
        archive
            .read_tree()
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}
