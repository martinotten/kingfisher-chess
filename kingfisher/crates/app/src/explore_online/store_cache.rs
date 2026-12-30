//! Bounded in-memory cache for explorer responses.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use super::parse_position::Position;

/// Default number of cached explorer responses.
pub const DEFAULT_CACHE_CAPACITY: usize = 128;

/// Default time a cached explorer response stays valid.
pub const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(10_800);

struct CacheEntry {
    value: Position,
    expires_at: Duration,
}

/// An LRU cache whose entries expire after a fixed time.
pub struct ExplorerCache {
    capacity: usize,
    ttl: Duration,
    entries: HashMap<String, CacheEntry>,
    order: VecDeque<String>,
}

impl ExplorerCache {
    /// Creates a cache with the given capacity and lifetime.
    pub fn new(capacity: usize, ttl: Duration) -> Self {
        Self {
            capacity,
            ttl,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Returns a cached response when it exists and has not expired.
    pub fn get(&mut self, key: &str, now: Duration) -> Option<Position> {
        let entry = self.entries.get(key)?;
        if now >= entry.expires_at {
            self.entries.remove(key);
            self.order.retain(|item| item.as_str().ne(key));
            return None;
        }
        let value = entry.value.clone();
        self.order.retain(|item| item.as_str().ne(key));
        self.order.push_back(key.to_owned());
        Some(value)
    }

    /// Stores a response and evicts the least recently used entry if needed.
    pub fn insert(&mut self, key: String, value: Position, now: Duration) {
        if self.capacity == 0 {
            return;
        }
        self.entries.remove(&key);
        self.order.retain(|item| item != &key);
        while self.entries.len() >= self.capacity {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        let expires_at = now.checked_add(self.ttl).unwrap_or(Duration::MAX);
        self.entries
            .insert(key.clone(), CacheEntry { value, expires_at });
        self.order.push_back(key);
    }

    /// Returns the maximum number of entries.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns how long an entry stays valid.
    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    /// Returns how many entries are currently stored.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns whether the cache holds no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Removes all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}

impl Default for ExplorerCache {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_CAPACITY, DEFAULT_CACHE_TTL)
    }
}
