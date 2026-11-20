use std::sync::Arc;
use std::thread;
use wz_core::cache::{CacheWeight, MemoryCache, SharedMemoryCache};

#[derive(Clone, Debug, PartialEq, Eq)]
struct DummyBitmap {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl CacheWeight for DummyBitmap {
    fn weight_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.data.len()
    }
}

#[test]
fn test_lru_order_and_promotion() {
    let mut cache = MemoryCache::with_max_entries(3);
    cache.insert(
        "node1",
        DummyBitmap {
            width: 10,
            height: 10,
            data: vec![0; 100],
        },
    );
    cache.insert(
        "node2",
        DummyBitmap {
            width: 20,
            height: 20,
            data: vec![0; 400],
        },
    );
    cache.insert(
        "node3",
        DummyBitmap {
            width: 30,
            height: 30,
            data: vec![0; 900],
        },
    );

    assert_eq!(cache.len(), 3);

    // Access node1 -> node1 becomes MRU, node2 is now LRU
    assert!(cache.get(&"node1").is_some());

    // Insert node4 -> node2 must be evicted
    cache.insert(
        "node4",
        DummyBitmap {
            width: 40,
            height: 40,
            data: vec![0; 1600],
        },
    );

    assert!(cache.contains_key("node1"));
    assert!(!cache.contains_key("node2"));
    assert!(cache.contains_key("node3"));
    assert!(cache.contains_key("node4"));

    let stats = cache.stats();
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.misses, 0);
    assert_eq!(stats.evictions, 1);
}

#[test]
fn test_thread_safe_shared_cache() {
    let cache = Arc::new(SharedMemoryCache::new(Some(100), Some(1_000_000)));
    let mut handles = Vec::new();

    for t in 0..8 {
        let c = Arc::clone(&cache);
        handles.push(thread::spawn(move || {
            for i in 0..50 {
                let key = format!("thread_{t}_item_{i}");
                let bmp = DummyBitmap {
                    width: 4,
                    height: 4,
                    data: vec![t as u8; 16],
                };
                c.insert(key.clone(), bmp);
                let _ = c.get_cloned(&key);
            }
        }));
    }

    for h in handles {
        h.join().expect("thread join");
    }

    let stats = cache.stats();
    assert!(stats.hits > 0);
    assert!(stats.entry_count <= 100);
}
