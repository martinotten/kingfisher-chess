//! Bounded per-tab cache of analysis results by position, engine and settings.

use crate::run_engine::EngineId;
use std::collections::{BTreeMap, HashMap};

use shakmaty::{Chess, Move};

use crate::run_engine::SearchLine;

use super::publish_analysis::SearchSettings;

pub(super) const CACHE_CAPACITY: usize = 32;

/// Identifies one result by position, engine and the settings it was made for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct CacheKey {
    pub(super) position: Chess,
    pub(super) history: Vec<Move>,
    pub(super) engine: EngineId,
    pub(super) settings: SearchSettings,
}

/// The deepest lines known for one key and whether the search finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CacheEntry {
    pub(super) lines: BTreeMap<u16, SearchLine>,
    pub(super) finished: bool,
    last_used: u64,
}

impl CacheEntry {
    pub(super) fn new(lines: BTreeMap<u16, SearchLine>, finished: bool) -> Self {
        Self {
            lines,
            finished,
            last_used: 0,
        }
    }
}

/// A cache that evicts the least recently used entry when it is full.
pub(super) struct ResultCache {
    entries: HashMap<CacheKey, CacheEntry>,
    limit: usize,
    tick: u64,
}

impl ResultCache {
    pub(super) fn new() -> Self {
        Self::with_limit(CACHE_CAPACITY)
    }

    pub(super) fn with_limit(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            limit: limit.max(1),
            tick: 0,
        }
    }

    pub(super) fn get(&mut self, key: &CacheKey) -> Option<CacheEntry> {
        let used = self.next_tick();
        let entry = self.entries.get_mut(key)?;
        entry.last_used = used;
        Some(entry.clone())
    }

    pub(super) fn put(&mut self, key: CacheKey, entry: CacheEntry) {
        let used = self.next_tick();
        if let Some(existing) = self.entries.get_mut(&key) {
            existing.lines = entry.lines;
            existing.finished = entry.finished;
            existing.last_used = used;
            return;
        }
        if self.entries.len() >= self.limit
            && let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(key, entry)| (entry.last_used, key.engine.clone()))
                .map(|(key, _)| key.clone())
        {
            self.entries.remove(&oldest);
        }
        let mut entry = entry;
        entry.last_used = used;
        self.entries.insert(key, entry);
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }
}
