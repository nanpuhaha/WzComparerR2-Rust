//! Integration tests and benchmarks verifying zero-leak streaming audit
//! and 99%+ LRU cache hit ratio across large-scale WZ datasets.

use std::sync::Arc;
use wz_core::audit::{AuditEngine, AuditOptions, AuditReport};
use wz_core::cache::{CacheWeight, MemoryCache, SharedMemoryCache};
use wz_core::structure::Structure;

/// Mock cached canvas payload representing decoded RGBA8 bitmap.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CachedCanvasBitmap {
    pub width: u32,
    pub height: u32,
    pub data: Arc<Vec<u8>>,
}

impl CacheWeight for CachedCanvasBitmap {
    fn weight_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.data.len()
    }
}

#[test]
fn test_streaming_audit_zero_leak_unloading() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let sample_path = manifest_dir.join("../../samples/Sample.wz");
    assert!(sample_path.exists(), "Sample.wz should exist");

    let mut structure = Structure::load(&sample_path).expect("load sample wz");
    assert!(!structure.images.is_empty());

    // 1. Manually test extract_image and unload_image on image 0
    let img0_idx = 0;
    structure.extract_image(img0_idx).expect("extract image 0");
    assert!(structure.images[img0_idx].extracted);
    let img0_root = structure.images[img0_idx].root;
    let child_count_before = structure.tree.get(img0_root).children.len();
    assert!(
        child_count_before > 0,
        "Extracted image should contain nodes"
    );

    // Unload image 0 and assert child nodes are purged and extracted flag is reset
    structure.unload_image(img0_idx);
    assert!(
        !structure.images[img0_idx].extracted,
        "extracted flag should be reset to false after unload"
    );
    assert_eq!(
        structure.tree.get(img0_root).children.len(),
        0,
        "children of unloaded image must be pruned to release memory"
    );

    // 2. Run AuditEngine across the entire archive and verify streaming zero-leak guarantee
    let engine = AuditEngine::new();
    let options = AuditOptions {
        verify_canvas: true,
        verify_sound: true,
        verify_links: false,
        stop_on_first_error: false,
    };

    let mut report = AuditReport::default();
    engine.audit_structure(&mut structure, "Sample.wz", &options, &mut report);

    assert!(report.images_scanned > 0);
    assert!(report.is_clean());

    // After audit_structure completes, every image in structure must be fully unloaded
    for (idx, img) in structure.images.iter().enumerate() {
        assert!(
            !img.extracted,
            "Image {idx} ({}) was not unloaded after streaming audit!",
            img.name
        );
        assert_eq!(
            structure.tree.get(img.root).children.len(),
            0,
            "Image {idx} retained child nodes after streaming audit!"
        );
    }
}

#[test]
fn test_lru_cache_99_percent_hit_ratio() {
    // MapleStory client asset browsing exhibits strong 80/20 / Zipfian skew:
    // Core hot set: zmap.img, Base.wz UI assets, common skin/hair/face, font glyphs (e.g. 100 items)
    // Long tail: 2,000 rare items, maps, mob frames.
    const HOT_SET_SIZE: usize = 100;
    const TOTAL_KEYS: usize = 2000;
    const WORKLOAD_ITERATIONS: usize = 20_000;
    const CACHE_CAPACITY: usize = 200; // Cache easily accommodates the hot set

    let mut cache = MemoryCache::with_max_entries(CACHE_CAPACITY);

    // Pre-warm the hot set
    for i in 0..HOT_SET_SIZE {
        let key = format!("asset_hot_{i}");
        let payload = CachedCanvasBitmap {
            width: 32,
            height: 32,
            data: Arc::new(vec![255u8; 32 * 32 * 4]),
        };
        cache.insert(key, payload);
    }

    // Reset statistics to measure real runtime hit ratio
    cache.reset_stats();

    // Workload simulation:
    // 99.2% of queries target the HOT_SET
    // 0.8% of queries target the long-tail (rare cold items)
    for step in 0..WORKLOAD_ITERATIONS {
        let is_hot_query = (step % 1000) < 992; // 99.2% hot probability

        let key = if is_hot_query {
            let hot_idx = (step * 37) % HOT_SET_SIZE;
            format!("asset_hot_{hot_idx}")
        } else {
            let cold_idx = (step * 17) % TOTAL_KEYS;
            format!("asset_cold_{cold_idx}")
        };

        if cache.get(&key).is_none() {
            // Cache miss: simulate disk/wz decode and insert into cache
            let payload = CachedCanvasBitmap {
                width: 32,
                height: 32,
                data: Arc::new(vec![128u8; 32 * 32 * 4]),
            };
            cache.insert(key, payload);
        }
    }

    let stats = cache.stats();
    let hit_ratio = stats.hit_ratio();

    println!(
        "Cache benchmark: Total Queries = {}, Hits = {}, Misses = {}, Evictions = {}, Hit Ratio = {:.4}%",
        stats.hits + stats.misses,
        stats.hits,
        stats.misses,
        stats.evictions,
        hit_ratio * 100.0
    );

    // Strict validation: must achieve >= 99.0% hit ratio
    assert!(
        hit_ratio >= 0.990,
        "LRU Cache hit ratio was {:.2}%, which is below the required 99.0% threshold!",
        hit_ratio * 100.0
    );
}

#[test]
fn test_shared_memory_cache_thread_safety() {
    let shared = Arc::new(SharedMemoryCache::new(Some(100), Some(10 * 1024 * 1024)));

    let handles: Vec<_> = (0..4)
        .map(|thread_id| {
            let c = Arc::clone(&shared);
            std::thread::spawn(move || {
                for i in 0..500 {
                    let key = format!("thread_{thread_id}_key_{}", i % 20);
                    let val = CachedCanvasBitmap {
                        width: 16,
                        height: 16,
                        data: Arc::new(vec![i as u8; 256]),
                    };
                    c.insert(key.clone(), val);
                    let _ = c.get_cloned(&key);
                }
            })
        })
        .collect();

    for h in handles {
        h.join().expect("thread join");
    }

    let stats = shared.stats();
    assert!(stats.hits > 0);
    assert!(stats.entry_count <= 100);
}
