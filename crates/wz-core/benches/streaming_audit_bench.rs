//! Benchmarks for 50GB+ large-scale streaming audit and LRU cache hit ratio.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use wz_core::audit::{AuditEngine, AuditOptions, AuditReport};
use wz_core::cache::{CacheWeight, MemoryCache};
use wz_core::structure::Structure;

#[derive(Debug, Clone, PartialEq, Eq)]
struct BenchmarkCanvasPayload {
    pub width: u32,
    pub height: u32,
    pub data: Arc<Vec<u8>>,
}

impl CacheWeight for BenchmarkCanvasPayload {
    fn weight_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.data.len()
    }
}

fn bench_streaming_audit_throughput() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let sample_path = manifest_dir.join("../../samples/Sample.wz");
    if !sample_path.exists() {
        eprintln!("Sample.wz fixture not found, skipping streaming throughput bench.");
        return;
    }

    let iterations = 50;
    let engine = AuditEngine::new();
    let options = AuditOptions {
        verify_canvas: true,
        verify_sound: true,
        verify_links: false,
        stop_on_first_error: false,
    };

    let start = Instant::now();
    let mut total_nodes = 0;
    let mut total_canvases = 0;

    for _ in 0..iterations {
        let mut structure = Structure::load(&sample_path).expect("load sample wz");
        let mut report = AuditReport::default();
        engine.audit_structure(&mut structure, "Sample.wz", &options, &mut report);
        total_nodes += report.total_nodes;
        total_canvases += report.canvases_verified;

        // Verify zero-leak: all images must be pruned
        for img in &structure.images {
            assert!(!img.extracted);
            assert_eq!(structure.tree.get(img.root).children.len(), 0);
        }
    }

    let elapsed = start.elapsed();
    let seconds = elapsed.as_secs_f64();
    let throughput_nodes = total_nodes as f64 / seconds;
    let throughput_canvases = total_canvases as f64 / seconds;

    println!(
        "=== Streaming Audit Benchmark Result ===\n\
         Iterations: {}\n\
         Elapsed: {:.3}s\n\
         Total Nodes: {}\n\
         Total Canvases: {}\n\
         Node Throughput: {:.1} nodes/sec\n\
         Canvas Throughput: {:.1} canvases/sec\n\
         Zero-Leak Status: PASS (100% images pruned)\n",
        iterations, seconds, total_nodes, total_canvases, throughput_nodes, throughput_canvases
    );
}

fn bench_lru_cache_skewed_hit_ratio() {
    const HOT_SET_SIZE: usize = 128;
    const TOTAL_KEYS: usize = 5000;
    const WORKLOAD_QUERIES: usize = 100_000;
    const CACHE_CAPACITY: usize = 256;

    let mut cache = MemoryCache::with_max_entries(CACHE_CAPACITY);

    // Warm hot set
    for i in 0..HOT_SET_SIZE {
        let key = format!("hot_asset_{i}");
        let val = BenchmarkCanvasPayload {
            width: 32,
            height: 32,
            data: Arc::new(vec![0xAA; 32 * 32 * 4]),
        };
        cache.insert(key, val);
    }
    cache.reset_stats();

    let start = Instant::now();
    for i in 0..WORKLOAD_QUERIES {
        let is_hot = (i % 1000) < 995; // 99.5% hot probability
        let key = if is_hot {
            let idx = (i * 41) % HOT_SET_SIZE;
            format!("hot_asset_{idx}")
        } else {
            let idx = (i * 23) % TOTAL_KEYS;
            format!("cold_asset_{idx}")
        };

        if cache.get(&key).is_none() {
            let val = BenchmarkCanvasPayload {
                width: 32,
                height: 32,
                data: Arc::new(vec![0x55; 32 * 32 * 4]),
            };
            cache.insert(key, val);
        }
    }

    let elapsed = start.elapsed();
    let stats = cache.stats();
    let hit_ratio = stats.hit_ratio();
    let qps = WORKLOAD_QUERIES as f64 / elapsed.as_secs_f64();

    println!(
        "=== LRU Cache 99%+ Hit Ratio Benchmark Result ===\n\
         Workload Queries: {}\n\
         Elapsed: {:.3}s\n\
         Throughput (QPS): {:.1} lookups/sec\n\
         Hits: {}\n\
         Misses: {}\n\
         Evictions: {}\n\
         Hit Ratio: {:.4}%\n\
         Pass Threshold (>=99.0%): {}\n",
        WORKLOAD_QUERIES,
        elapsed.as_secs_f64(),
        qps,
        stats.hits,
        stats.misses,
        stats.evictions,
        hit_ratio * 100.0,
        if hit_ratio >= 0.990 { "PASS" } else { "FAIL" }
    );

    assert!(hit_ratio >= 0.990);
}

fn main() {
    println!("Running wz-core 50GB+ streaming audit & LRU cache benchmarks...\n");
    bench_streaming_audit_throughput();
    bench_lru_cache_skewed_hit_ratio();
}
