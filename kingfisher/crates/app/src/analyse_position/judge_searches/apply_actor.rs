//! Engine events applied to the pure analysis state.

use crate::run_engine::EngineId;
use std::collections::BTreeMap;
use std::time::Duration;

use shakmaty::{Chess, Move, Position};

use crate::run_engine::{EngineError, SearchLine};

use super::super::publish_analysis::{EngineStatus, SearchSettings};
use super::super::send_commands::{Effect, EngineSearch, LineReport};
use super::super::store_results::{CacheEntry, CacheKey};
use super::{Decision, EngineState, Outcome, UPDATE_INTERVAL};

impl Decision {
    pub(super) fn apply_search_started(&mut self, update: &EngineSearch, out: &mut Outcome) {
        let Some(engine) = self.engine_mut(&update.engine) else {
            return;
        };
        let current = engine
            .active
            .as_ref()
            .is_some_and(|active| active.token == update.token);
        if !current {
            return;
        }
        if engine.status != EngineStatus::Running {
            engine.status = EngineStatus::Running;
            out.changed = true;
        }
    }

    pub(super) fn apply_lines(&mut self, at: Duration, report: LineReport, out: &mut Outcome) {
        let Some((position, history, settings)) = self.active_key(&report.engine, report.token)
        else {
            return;
        };
        let accepted = sanitize_lines(&position, settings.lines.get(), report.lines);
        if accepted.is_empty() {
            return;
        }
        let Some(known) = merge_accepted(self.engine_mut(&report.engine), accepted, at, out) else {
            return;
        };
        let key = CacheKey {
            position,
            history,
            engine: report.engine,
            settings,
        };
        self.cache.put(key, CacheEntry::new(known, false));
    }

    fn active_key(
        &self,
        id: &EngineId,
        token: super::super::send_commands::SearchToken,
    ) -> Option<(Chess, Vec<Move>, SearchSettings)> {
        let engine = self.engine(id)?;
        let active = engine.active.as_ref()?;
        let valid = active.token == token
            && active.position == *self.shown.position()
            && active.history == self.shown.history()
            && active.settings == engine.config.settings;
        valid.then(|| {
            (
                active.position.clone(),
                active.history.clone(),
                active.settings.clone(),
            )
        })
    }

    pub(super) fn apply_search_ended(
        &mut self,
        at: Duration,
        update: &EngineSearch,
        out: &mut Outcome,
    ) {
        let id = &update.engine;
        let (active, known) = {
            let Some(engine) = self.engine_mut(id) else {
                return;
            };
            let Some(active) = engine.active.take() else {
                return;
            };
            if active.token != update.token {
                engine.active = Some(active);
                return;
            }
            engine.status = EngineStatus::Finished;
            engine.pending_start = None;
            engine.pending_flush = None;
            engine.lines_dirty = false;
            engine.last_flush = Some(at);
            engine.shown_lines = engine.known.clone();
            (active, engine.known.clone())
        };
        out.changed = true;
        let key = CacheKey {
            position: active.position,
            history: active.history,
            engine: id.clone(),
            settings: active.settings,
        };
        self.cache.put(key, CacheEntry::new(known, true));
    }

    pub(super) fn apply_search_failed(
        &mut self,
        id: &EngineId,
        error: EngineError,
        out: &mut Outcome,
    ) {
        if !self.allowed {
            return;
        }
        let Some(engine) = self.engine_mut(id) else {
            return;
        };
        if !engine.enabled || matches!(engine.status, EngineStatus::Failed(_)) {
            return;
        }
        engine.active = None;
        engine.pending_start = None;
        engine.pending_flush = None;
        engine.lines_dirty = false;
        engine.shown_lines = engine.known.clone();
        engine.status = EngineStatus::Failed(error);
        out.changed = true;
        out.effects.push(Effect::CloseActor { engine: id.clone() });
    }
}

fn merge_accepted(
    engine: Option<&mut EngineState>,
    accepted: Vec<SearchLine>,
    at: Duration,
    out: &mut Outcome,
) -> Option<BTreeMap<u16, SearchLine>> {
    let engine = engine?;
    if !merge_lines(engine, accepted) {
        return None;
    }
    if engine.status != EngineStatus::Running {
        engine.status = EngineStatus::Running;
        out.changed = true;
    }
    engine.lines_dirty = true;
    schedule_update(engine, at, out);
    Some(engine.known.clone())
}

fn merge_lines(engine: &mut EngineState, accepted: Vec<SearchLine>) -> bool {
    let mut changed = false;
    for line in accepted {
        let rank = line.multipv.get();
        let replace = match engine.known.get(&rank) {
            Some(old) if line.depth < old.depth => false,
            Some(old) if *old == line => false,
            _ => true,
        };
        if replace {
            engine.known.insert(rank, line);
            changed = true;
        }
    }
    changed
}

fn sanitize_lines(position: &Chess, max_rank: u16, incoming: Vec<SearchLine>) -> Vec<SearchLine> {
    incoming
        .into_iter()
        .filter(|line| line.multipv.get() <= max_rank && legal_pv(position, &line.pv))
        .collect()
}

fn legal_pv(position: &Chess, moves: &[Move]) -> bool {
    let mut current = position.clone();
    for mv in moves {
        match current.play(*mv) {
            Ok(next) => current = next,
            Err(_) => return false,
        }
    }
    true
}

pub(super) fn commit_lines(engine: &mut EngineState, at: Duration, out: &mut Outcome) {
    engine.shown_lines = engine.known.clone();
    engine.lines_dirty = false;
    engine.pending_flush = None;
    engine.last_flush = Some(at);
    out.changed = true;
}

fn schedule_update(engine: &mut EngineState, at: Duration, out: &mut Outcome) {
    if let Some(due) = engine.pending_flush {
        if at >= due {
            commit_lines(engine, at, out);
        }
        return;
    }
    match engine.last_flush {
        Some(last) if at < last.saturating_add(UPDATE_INTERVAL) => {
            engine.pending_flush = Some(last.saturating_add(UPDATE_INTERVAL));
        }
        _ => commit_lines(engine, at, out),
    }
}
