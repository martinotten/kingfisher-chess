//! User commands applied to the pure analysis state.

use std::time::Duration;

use shakmaty::Chess;

use super::super::analyse_control::{Command, Effect};
use super::super::describe_analysis::{EngineId, EngineStatus, SearchSettings};
use super::{Decision, EngineState, Outcome};

impl Decision {
    pub(super) fn apply_command(&mut self, at: Duration, command: Command, out: &mut Outcome) {
        match command {
            Command::Navigate(position) => self.navigate(at, position, out),
            Command::SetEnabled { engine, enabled } => {
                self.set_enabled(
                    at,
                    EnableChange {
                        id: &engine,
                        enabled,
                    },
                    out,
                );
            }
            Command::Toggle { engine } => self.toggle(at, &engine, out),
            Command::SetAllEnabled(enabled) => self.set_all_enabled(at, enabled, out),
            Command::ToggleAll => self.toggle_all(at, out),
            Command::SetSettings { engine, settings } => {
                self.set_settings(
                    at,
                    SettingsChange {
                        id: &engine,
                        settings,
                    },
                    out,
                );
            }
            Command::SetPermission(allowed) => self.set_permission(at, allowed, out),
        }
    }

    fn navigate(&mut self, at: Duration, position: Chess, out: &mut Outcome) {
        if self.shown == position {
            return;
        }
        self.shown = position;
        out.changed = true;
        for id in self.engine_ids() {
            out.changed |= self.reload_engine(&id, at, &mut out.effects);
        }
    }

    fn set_enabled(&mut self, at: Duration, change: EnableChange<'_>, out: &mut Outcome) {
        if change.enabled {
            self.enable(at, change, out);
        } else {
            self.disable(at, change, out);
        }
    }

    fn enable(&mut self, at: Duration, change: EnableChange<'_>, out: &mut Outcome) {
        let id = change.id;
        {
            let Some(engine) = self.engine_mut(id) else {
                return;
            };
            let was_enabled = engine.enabled;
            let was_failed = matches!(engine.status, EngineStatus::Failed(_));
            if was_enabled && !was_failed {
                return;
            }
            if !was_enabled {
                engine.enabled = true;
                out.changed = true;
            }
            if was_failed {
                engine.status = EngineStatus::Off;
                out.changed = true;
            }
        }
        out.changed |= self.reload_engine(id, at, &mut out.effects);
        out.effects.push(Effect::CloseActor { engine: id.clone() });
    }

    fn disable(&mut self, at: Duration, change: EnableChange<'_>, out: &mut Outcome) {
        let id = change.id;
        {
            let Some(engine) = self.engine_mut(id) else {
                return;
            };
            let was_enabled = engine.enabled;
            let was_failed = matches!(engine.status, EngineStatus::Failed(_));
            let was_off = matches!(engine.status, EngineStatus::Off);
            if !was_enabled && was_off && !was_failed {
                return;
            }
            out.changed = true;
            engine.enabled = false;
            engine.status = EngineStatus::Off;
        }
        out.changed |= self.reload_engine(id, at, &mut out.effects);
        out.effects.push(Effect::CloseActor { engine: id.clone() });
    }

    fn toggle(&mut self, at: Duration, id: &EngineId, out: &mut Outcome) {
        let Some(engine) = self.engine(id) else {
            return;
        };
        let enabled = !engine.enabled;
        self.set_enabled(at, EnableChange { id, enabled }, out);
    }

    fn set_all_enabled(&mut self, at: Duration, enabled: bool, out: &mut Outcome) {
        for id in self.engine_ids() {
            self.set_enabled(at, EnableChange { id: &id, enabled }, out);
        }
    }

    fn toggle_all(&mut self, at: Duration, out: &mut Outcome) {
        let all_enabled = self.engines.iter().all(|engine| engine.enabled);
        self.set_all_enabled(at, !all_enabled, out);
    }

    fn set_settings(&mut self, at: Duration, change: SettingsChange, out: &mut Outcome) {
        let id = change.id;
        {
            let Some(engine) = self.engine_mut(id) else {
                return;
            };
            if engine.config.settings == change.settings {
                return;
            }
            engine.config.settings = change.settings;
        }
        out.changed = true;
        out.changed |= self.reload_engine(id, at, &mut out.effects);
    }

    fn set_permission(&mut self, at: Duration, allowed: bool, out: &mut Outcome) {
        if self.allowed == allowed {
            return;
        }
        self.allowed = allowed;
        out.changed = true;
        if allowed {
            for id in self.engine_ids() {
                out.changed |= self.reload_engine(&id, at, &mut out.effects);
            }
        } else {
            for engine in &mut self.engines {
                stop_for_permission(engine, out);
            }
        }
    }
}

fn stop_for_permission(engine: &mut EngineState, out: &mut Outcome) {
    let id = engine.config.id.clone();
    engine.pending_start = None;
    engine.pending_flush = None;
    engine.lines_dirty = false;
    engine.last_flush = None;
    if let Some(active) = engine.active.take() {
        out.effects.push(Effect::CancelSearch {
            engine: id,
            token: active.token,
        });
    }
    engine.shown_lines = engine.known.clone();
    if !matches!(engine.status, EngineStatus::Off) {
        engine.status = EngineStatus::Off;
    }
    out.effects.push(Effect::CloseActor {
        engine: engine.config.id.clone(),
    });
}

#[derive(Clone, Copy)]
struct EnableChange<'a> {
    id: &'a EngineId,
    enabled: bool,
}

struct SettingsChange<'a> {
    id: &'a EngineId,
    settings: SearchSettings,
}
