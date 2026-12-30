//! Recomputes one engine's desired work for the currently shown position.

use std::time::Duration;

use super::super::analyse_control::Effect;
use super::super::describe_analysis::{EngineId, EngineStatus};
use super::super::store_cache::CacheEntry;
use super::{Decision, EngineState, NAVIGATION_DELAY};

struct ReloadMode {
    legal: bool,
    running: bool,
    was_failed: bool,
}

impl Decision {
    /// Cancels old work, loads cached lines for the shown key and schedules a
    /// fresh search when one is needed. A failed engine stays failed.
    pub(crate) fn reload_engine(
        &mut self,
        id: &EngineId,
        at: Duration,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let Some(index) = self.engine_index(id) else {
            return false;
        };
        let Some((mode, settings)) = self.engines.get(index).map(|engine| {
            let mode = ReloadMode {
                legal: self.has_legal_moves(),
                running: engine.enabled && self.allowed,
                was_failed: matches!(engine.status, EngineStatus::Failed(_)),
            };
            (mode, engine.config.settings.clone())
        }) else {
            return false;
        };
        let mut cached = mode
            .legal
            .then(|| self.cache_entry(id, &settings))
            .flatten();
        let mut changed = false;
        for engine in &mut self.engines {
            if engine.config.id != *id {
                continue;
            }
            let old_shown = std::mem::take(&mut engine.shown_lines);
            clear_pending(engine, id, effects);
            let (new_status, start) = apply_cached(engine, cached.take(), &mode);
            if start {
                engine.pending_start = Some(at.saturating_add(NAVIGATION_DELAY));
            }
            changed |= engine.shown_lines != old_shown;
            if let Some(status) = new_status
                && engine.status != status
            {
                engine.status = status;
                changed = true;
            }
        }
        changed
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
