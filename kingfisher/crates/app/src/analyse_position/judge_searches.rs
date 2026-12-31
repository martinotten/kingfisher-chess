//! Pure decision state: engines, shown position, cache and pending timers.

mod apply_actor;
mod apply_command;
mod read_snapshot;
mod reload_engine;
mod run_timers;

use crate::run_engine::EngineId;
use std::collections::BTreeMap;
use std::time::Duration;

use shakmaty::{Chess, Move, Position};

use crate::run_engine::SearchLine;

use super::publish_analysis::{EngineConfig, EngineStatus, PositionPath, SearchSettings};
use super::send_commands::{Effect, Event, SearchToken};
use super::store_results::{CacheEntry, CacheKey, ResultCache};

pub(super) const NAVIGATION_DELAY: Duration = Duration::from_millis(100);
pub(super) const UPDATE_INTERVAL: Duration = Duration::from_millis(100);

pub(super) struct ActiveSearch {
    pub(super) token: SearchToken,
    pub(super) position: Chess,
    pub(super) history: Vec<Move>,
    pub(super) settings: SearchSettings,
}

pub(super) struct EngineState {
    pub(super) config: EngineConfig,
    pub(super) enabled: bool,
    pub(super) status: EngineStatus,
    pub(super) active: Option<ActiveSearch>,
    pub(super) pending_start: Option<Duration>,
    pub(super) pending_flush: Option<Duration>,
    pub(super) last_flush: Option<Duration>,
    pub(super) known: BTreeMap<u16, SearchLine>,
    pub(super) shown_lines: BTreeMap<u16, SearchLine>,
    pub(super) lines_dirty: bool,
}

impl EngineState {
    fn new(config: EngineConfig) -> Self {
        Self {
            config,
            enabled: false,
            status: EngineStatus::Off,
            active: None,
            pending_start: None,
            pending_flush: None,
            last_flush: None,
            known: BTreeMap::new(),
            shown_lines: BTreeMap::new(),
            lines_dirty: false,
        }
    }
}

#[derive(Default)]
pub(super) struct Outcome {
    pub(super) effects: Vec<Effect>,
    pub(super) changed: bool,
}

pub(super) struct Decision {
    pub(super) engines: Vec<EngineState>,
    pub(super) shown: PositionPath,
    pub(super) allowed: bool,
    pub(super) cache: ResultCache,
    pub(super) next_token: u64,
}

impl Decision {
    pub(super) fn new(position: PositionPath, configs: Vec<EngineConfig>) -> Self {
        Self {
            engines: configs.into_iter().map(EngineState::new).collect(),
            shown: position,
            allowed: true,
            cache: ResultCache::new(),
            next_token: 0,
        }
    }

    pub(super) fn apply(&mut self, at: Duration, event: Event) -> Outcome {
        let mut outcome = Outcome::default();
        match event {
            Event::Command(command) => self.apply_command(at, command, &mut outcome),
            Event::SearchStarted(update) => {
                self.apply_search_started(&update, &mut outcome);
            }
            Event::Lines(report) => self.apply_lines(at, report, &mut outcome),
            Event::SearchEnded(update) => {
                self.apply_search_ended(at, &update, &mut outcome);
            }
            Event::SearchFailed { engine, error } => {
                self.apply_search_failed(&engine, error, &mut outcome);
            }
            Event::Tick => self.tick(at, &mut outcome),
        }
        outcome
    }

    pub(super) fn engine_index(&self, id: &EngineId) -> Option<usize> {
        self.engines
            .iter()
            .position(|engine| &engine.config.id == id)
    }

    pub(super) fn engine(&self, id: &EngineId) -> Option<&EngineState> {
        self.engines.iter().find(|engine| &engine.config.id == id)
    }

    pub(super) fn engine_mut(&mut self, id: &EngineId) -> Option<&mut EngineState> {
        self.engines
            .iter_mut()
            .find(|engine| &engine.config.id == id)
    }

    pub(super) fn engine_ids(&self) -> Vec<EngineId> {
        self.engines
            .iter()
            .map(|engine| engine.config.id.clone())
            .collect()
    }

    pub(super) fn next_token(&mut self) -> SearchToken {
        self.next_token = self.next_token.wrapping_add(1);
        SearchToken(self.next_token)
    }

    pub(super) fn has_legal_moves(&self) -> bool {
        !self.shown.position().legal_moves().is_empty()
    }

    pub(super) fn cache_key(&self, id: &EngineId, settings: &SearchSettings) -> CacheKey {
        CacheKey {
            position: self.shown.position().clone(),
            history: self.shown.history().to_vec(),
            engine: id.clone(),
            settings: settings.clone(),
        }
    }

    pub(super) fn cache_entry(
        &mut self,
        id: &EngineId,
        settings: &SearchSettings,
    ) -> Option<CacheEntry> {
        let key = self.cache_key(id, settings);
        self.cache.get(&key)
    }
}
