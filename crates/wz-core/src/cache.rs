//! Bounded in-memory LRU cache with byte-budget and count-budget eviction.
//!
//! Designed for MapleStory WZ decoding, texture caches, and property tree nodes
//! where decoding is expensive and memory footprints must be strictly controlled
//! to avoid out-of-memory (OOM) crashes across large archives (50GB+ client trees).

use std::borrow::Borrow;
use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::sync::{Arc, Mutex};

/// Trait for measuring the in-memory weight (in bytes) of a cached value.
pub trait CacheWeight {
    /// Return the approximate size in bytes consumed by this value.
    fn weight_bytes(&self) -> usize {
        std::mem::size_of_val(self)
    }
}

impl<T> CacheWeight for Vec<T> {
    fn weight_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.capacity() * std::mem::size_of::<T>()
    }
}

impl CacheWeight for String {
    fn weight_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.capacity()
    }
}

impl CacheWeight for &[u8] {
    fn weight_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.len()
    }
}

impl<T: CacheWeight> CacheWeight for Arc<T> {
    fn weight_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + (**self).weight_bytes()
    }
}

impl CacheWeight for () {
    fn weight_bytes(&self) -> usize {
        0
    }
}

/// Statistics for a [`MemoryCache`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CacheStats {
    /// Number of successful cache lookups.
    pub hits: u64,
    /// Number of failed cache lookups.
    pub misses: u64,
    /// Total number of entries evicted to satisfy budget constraints.
    pub evictions: u64,
    /// Current number of entries stored.
    pub entry_count: usize,
    /// Current estimated memory consumed by values in bytes.
    pub total_bytes: usize,
}

impl CacheStats {
    /// Calculate the hit ratio as a fraction in `0.0..=1.0`.
    pub fn hit_ratio(&self) -> f64 {
        let total = self.hits + self.misses;
        if total == 0 {
            0.0
        } else {
            self.hits as f64 / total as f64
        }
    }
}

struct Node<K, V> {
    key: K,
    value: V,
    weight: usize,
    prev: Option<usize>,
    next: Option<usize>,
}

/// A fast, bounded Least-Recently-Used (LRU) cache supporting both count-based
/// and byte-weight-based capacity limits.
pub struct MemoryCache<K, V> {
    entries: Vec<Option<Node<K, V>>>,
    free_indices: Vec<usize>,
    map: HashMap<K, usize>,
    head: Option<usize>, // Most recently used
    tail: Option<usize>, // Least recently used
    max_entries: Option<usize>,
    max_bytes: Option<usize>,
    current_bytes: usize,
    stats: CacheStats,
}

impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for MemoryCache<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryCache")
            .field("len", &self.len())
            .field("current_bytes", &self.current_bytes)
            .field("max_entries", &self.max_entries)
            .field("max_bytes", &self.max_bytes)
            .field("stats", &self.stats)
            .finish()
    }
}

impl<K, V> MemoryCache<K, V> {
    /// Return the number of items stored.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Return whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Current approximate memory consumed by cached items in bytes.
    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    /// Maximum entries allowed, if set.
    pub fn max_entries(&self) -> Option<usize> {
        self.max_entries
    }

    /// Maximum bytes allowed, if set.
    pub fn max_bytes(&self) -> Option<usize> {
        self.max_bytes
    }
}

impl<K, V> MemoryCache<K, V>
where
    K: Eq + Hash + Clone,
    V: CacheWeight,
{
    /// Create a new cache with optional count and byte capacity limits.
    pub fn new(max_entries: Option<usize>, max_bytes: Option<usize>) -> Self {
        Self {
            entries: Vec::new(),
            free_indices: Vec::new(),
            map: HashMap::new(),
            head: None,
            tail: None,
            max_entries,
            max_bytes,
            current_bytes: 0,
            stats: CacheStats::default(),
        }
    }

    /// Create a cache with only an entry count limit.
    pub fn with_max_entries(max_entries: usize) -> Self {
        Self::new(Some(max_entries), None)
    }

    /// Create a cache with only a byte capacity limit (e.g. 128 MB).
    pub fn with_max_bytes(max_bytes: usize) -> Self {
        Self::new(None, Some(max_bytes))
    }

    /// Snapshot of cache statistics.
    pub fn stats(&self) -> CacheStats {
        let mut s = self.stats;
        s.entry_count = self.len();
        s.total_bytes = self.current_bytes;
        s
    }

    /// Reset cache hit/miss statistics.
    pub fn reset_stats(&mut self) {
        self.stats = CacheStats {
            entry_count: self.len(),
            total_bytes: self.current_bytes,
            ..Default::default()
        };
    }

    /// Check if a key exists without updating LRU order or recording hit/miss.
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.map.contains_key(key)
    }

    /// Look up a reference without altering its LRU order.
    pub fn peek<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let &idx = self.map.get(key)?;
        self.entries[idx].as_ref().map(|n| &n.value)
    }

    /// Get a mutable reference without altering its LRU order.
    pub fn peek_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let &idx = self.map.get(key)?;
        self.entries[idx].as_mut().map(|n| &mut n.value)
    }

    /// Retrieve a reference to a cached item, promoting it to Most Recently Used (MRU).
    pub fn get<Q>(&mut self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        if let Some(&idx) = self.map.get(key) {
            self.stats.hits += 1;
            self.promote(idx);
            self.entries[idx].as_ref().map(|n| &n.value)
        } else {
            self.stats.misses += 1;
            None
        }
    }

    /// Retrieve a cloned item, promoting it to Most Recently Used (MRU).
    pub fn get_cloned<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Clone,
    {
        self.get(key).cloned()
    }

    /// Insert a key-value pair, promoting it to MRU and evicting older items if necessary.
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let weight = value.weight_bytes();

        if let Some(&idx) = self.map.get(&key) {
            // Existing key: update value and weight
            let old_val;
            {
                let node = self.entries[idx].as_mut().expect("valid index");
                self.current_bytes = self.current_bytes.saturating_sub(node.weight);
                old_val = std::mem::replace(&mut node.value, value);
                node.weight = weight;
                self.current_bytes += weight;
            }
            self.promote(idx);
            self.enforce_budget();
            return Some(old_val);
        }

        // New entry
        let idx = if let Some(free_idx) = self.free_indices.pop() {
            self.entries[free_idx] = Some(Node {
                key: key.clone(),
                value,
                weight,
                prev: None,
                next: None,
            });
            free_idx
        } else {
            let new_idx = self.entries.len();
            self.entries.push(Some(Node {
                key: key.clone(),
                value,
                weight,
                prev: None,
                next: None,
            }));
            new_idx
        };

        self.attach_head(idx);
        self.map.insert(key, idx);
        self.current_bytes += weight;

        self.enforce_budget();
        None
    }

    /// Remove a key, returning its value if present.
    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let idx = self.map.remove(key)?;
        self.detach(idx);
        let node = self.entries[idx].take().expect("valid node");
        self.free_indices.push(idx);
        self.current_bytes = self.current_bytes.saturating_sub(node.weight);
        Some(node.value)
    }

    /// Evict all items from the cache.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.free_indices.clear();
        self.map.clear();
        self.head = None;
        self.tail = None;
        self.current_bytes = 0;
    }

    /// Enforce configured limits by evicting items from the tail (LRU).
    fn enforce_budget(&mut self) {
        loop {
            let exceeds_entries = self.max_entries.is_some_and(|limit| self.map.len() > limit);
            let exceeds_bytes = self
                .max_bytes
                .is_some_and(|limit| self.current_bytes > limit && self.map.len() > 1);

            if !exceeds_entries && !exceeds_bytes {
                break;
            }

            if let Some(tail_idx) = self.tail {
                self.detach(tail_idx);
                let node = self.entries[tail_idx].take().expect("valid tail node");
                self.map.remove(&node.key);
                self.free_indices.push(tail_idx);
                self.current_bytes = self.current_bytes.saturating_sub(node.weight);
                self.stats.evictions += 1;
            } else {
                break;
            }
        }
    }

    fn promote(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        self.detach(idx);
        self.attach_head(idx);
    }

    fn attach_head(&mut self, idx: usize) {
        let old_head = self.head;
        if let Some(h) = old_head {
            if let Some(Some(node)) = self.entries.get_mut(h) {
                node.prev = Some(idx);
            }
        }
        if let Some(Some(node)) = self.entries.get_mut(idx) {
            node.prev = None;
            node.next = old_head;
        }
        self.head = Some(idx);
        if self.tail.is_none() {
            self.tail = Some(idx);
        }
    }

    fn detach(&mut self, idx: usize) {
        let (prev, next) = match self.entries.get(idx) {
            Some(Some(node)) => (node.prev, node.next),
            _ => return,
        };

        if let Some(p) = prev {
            if let Some(Some(node)) = self.entries.get_mut(p) {
                node.next = next;
            }
        } else {
            self.head = next;
        }

        if let Some(n) = next {
            if let Some(Some(node)) = self.entries.get_mut(n) {
                node.prev = prev;
            }
        } else {
            self.tail = prev;
        }

        if let Some(Some(node)) = self.entries.get_mut(idx) {
            node.prev = None;
            node.next = None;
        }
    }
}

/// A thread-safe, mutex-protected wrapper around [`MemoryCache`].
#[derive(Debug)]
pub struct SharedMemoryCache<K, V> {
    inner: Mutex<MemoryCache<K, V>>,
}

impl<K, V> SharedMemoryCache<K, V>
where
    K: Eq + Hash + Clone,
    V: CacheWeight,
{
    /// Create a new thread-safe cache.
    pub fn new(max_entries: Option<usize>, max_bytes: Option<usize>) -> Self {
        Self {
            inner: Mutex::new(MemoryCache::new(max_entries, max_bytes)),
        }
    }

    /// Retrieve a cloned item if present.
    pub fn get_cloned<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Clone,
    {
        self.inner.lock().ok()?.get_cloned(key)
    }

    /// Insert or replace an item.
    pub fn insert(&self, key: K, value: V) -> Option<V> {
        self.inner.lock().ok()?.insert(key, value)
    }

    /// Remove an item.
    pub fn remove<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.inner.lock().ok()?.remove(key)
    }

    /// Clear all items.
    pub fn clear(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.clear();
        }
    }

    /// Get current stats snapshot.
    pub fn stats(&self) -> CacheStats {
        self.inner.lock().map(|g| g.stats()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_count_based_eviction() {
        let mut cache = MemoryCache::with_max_entries(3);
        cache.insert("a", vec![1, 2, 3]);
        cache.insert("b", vec![4, 5, 6]);
        cache.insert("c", vec![7, 8, 9]);

        assert_eq!(cache.len(), 3);
        assert_eq!(cache.get(&"a"), Some(&vec![1, 2, 3]));

        // Insert "d": since "a" was accessed, "b" is now the LRU and should be evicted.
        cache.insert("d", vec![10]);
        assert_eq!(cache.len(), 3);
        assert!(cache.contains_key("a"));
        assert!(!cache.contains_key("b"));
        assert!(cache.contains_key("c"));
        assert!(cache.contains_key("d"));

        let stats = cache.stats();
        assert_eq!(stats.hits, 1);
        assert_eq!(stats.evictions, 1);
    }

    #[test]
    fn test_byte_budget_eviction() {
        // Vec<u8> of len 40 weighs 24 (struct) + 40 (heap) = 64 bytes.
        // Budget of 150 bytes allows two items (128 bytes) but evicts on the third item (192 bytes).
        let mut cache = MemoryCache::with_max_bytes(150);
        let bytes1 = vec![0u8; 40];
        let bytes2 = vec![0u8; 40];
        let bytes3 = vec![0u8; 40];

        cache.insert("k1", bytes1);
        cache.insert("k2", bytes2);
        assert_eq!(cache.len(), 2);

        // Inserting k3 will push total bytes above 150, evicting k1
        cache.insert("k3", bytes3);
        assert!(!cache.contains_key("k1"));
        assert!(cache.contains_key("k2"));
        assert!(cache.contains_key("k3"));
        assert!(cache.current_bytes() <= 150);
    }
}
