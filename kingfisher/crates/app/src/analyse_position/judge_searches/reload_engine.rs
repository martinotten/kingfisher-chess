//! Recomputes one engine's desired work for the currently shown position.

use crate::run_engine::EngineId;
use std::time::Duration;

use super::super::publish_analysis::EngineStatus;
use super::super::send_commands::Effect;
use super::super::store_results::CacheEntry;
use super::{Decision, EngineState, NAVIGATION_DELAY};

struct ReloadMode {
    legal: bool,
    running: bool,
    was_failed: bool,
}

impl Decision {
    /// Cancels old work, loads cached lines for the shown key and schedules a
    /// fresh search when one is needed. A failed engine stays failed.
    pub(crate) fn reload_engine(&mut self, id: &EngineId, at: Duration, effects: &mut Vec<Effect>) {
        let Some(index) = self.engine_index(id) else {
            return;
        };
        let Some((mode, settings)) = self.engines.get(index).map(|engine| {
            let mode = ReloadMode {
                legal: self.has_legal_moves(),
                running: engine.enabled && self.allowed,
                was_failed: matches!(engine.status, EngineStatus::Failed(_)),
            };
            (mode, engine.config.settings.clone())
        }) else {
            return;
        };
        let mut cached = mode
            .legal
            .then(|| self.cache_entry(id, &settings))
            .flatten();
        for engine in &mut self.engines {
            if engine.config.id != *id {
                continue;
            }
            clear_pending(engine, id, effects);
            let (new_status, start) = apply_cached(engine, cached.take(), &mode);
            if start {
                engine.pending_start = Some(at.saturating_add(NAVIGATION_DELAY));
            }
            if let Some(status) = new_status
                && engine.status != status
            {
                engine.status = status;
            }
        }
    }
}

fn clear_pending(engine: &mut EngineState, id: &EngineId, effects: &mut Vec<Effect>) {
    engine.pending_start = None;
    engine.pending_flush = None;
    engine.lines_dirty = false;
    engine.last_flush = None;
    if let Some(active) = engine.active.take() {
        effects.push(Effect::CancelSearch {
            engine: id.clone(),
            token: active.token,
        });
    }
    engine.known.clear();
    engine.shown_lines.clear();
}

fn apply_cached(
    engine: &mut EngineState,
    cached: Option<CacheEntry>,
    mode: &ReloadMode,
) -> (Option<EngineStatus>, bool) {
    if !mode.legal {
        return desired_status(false, mode);
    }
    let Some(entry) = cached else {
        return desired_status(mode.running, mode);
    };
    engine.known = entry.lines.clone();
    engine.shown_lines = entry.lines;
    desired_status(mode.running && !entry.finished, mode)
}

fn desired_status(needs_search: bool, mode: &ReloadMode) -> (Option<EngineStatus>, bool) {
    if mode.was_failed {
        return (None, false);
    }
    if !mode.running {
        return (Some(EngineStatus::Off), false);
    }
    if !mode.legal {
        return (Some(EngineStatus::Finished), false);
    }
    if needs_search {
        (Some(EngineStatus::Starting), true)
    } else {
        (Some(EngineStatus::Finished), false)
    }
}
