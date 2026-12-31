//! Bounded in-memory cache for explorer responses.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use super::parse_position::OnlinePosition;

/// Default number of cached explorer responses.
const DEFAULT_CACHE_CAPACITY: usize = 128;

/// Default time a cached explorer response stays valid.
const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(10_800);

struct CacheEntry {
    value: OnlinePosition,
    expires_at: Duration,
}

/// An LRU cache whose entries expire after a fixed time.
pub(super) struct ExplorerCache {
    capacity: usize,
    ttl: Duration,
    entries: HashMap<String, CacheEntry>,
    order: VecDeque<String>,
}

impl ExplorerCache {
    /// Creates a cache with the given capacity and lifetime.
    pub(super) fn new(capacity: usize, ttl: Duration) -> Self {
        Self {
            capacity,
            ttl,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Returns a cached response when it exists and has not expired.
    pub(super) fn get(&mut self, key: &str, now: Duration) -> Option<OnlinePosition> {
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
    pub(super) fn insert(&mut self, key: String, value: OnlinePosition, now: Duration) {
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
}

impl Default for ExplorerCache {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_CAPACITY, DEFAULT_CACHE_TTL)
    }
}
