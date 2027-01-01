//! User commands applied to the pure analysis state.

use crate::run_engine::EngineId;
use std::time::Duration;

use super::super::publish_analysis::{EngineStatus, PositionPath};
use super::super::send_commands::{Command, Effect};
use super::{Decision, Outcome};

impl Decision {
    pub(super) fn apply_command(&mut self, at: Duration, command: Command, out: &mut Outcome) {
        match command {
            Command::Navigate(position) => self.navigate(at, *position, out),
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
        }
    }

    fn navigate(&mut self, at: Duration, position: PositionPath, out: &mut Outcome) {
        if self.shown == position {
            return;
        }
        self.shown = position;
        out.changed = true;
        for id in self.engine_ids() {
            self.reload_engine(&id, at, &mut out.effects);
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
        self.reload_engine(id, at, &mut out.effects);
        out.effects.push(Effect::CloseActor { engine: id.clone() });
    }

    fn disable(&mut self, at: Duration, change: EnableChange<'_>, out: &mut Outcome) {
        let id = change.id;
        {
            let Some(engine) = self.engine_mut(id) else {
                return;
            };
            let was_enabled = engine.enabled;
            let was_off = matches!(engine.status, EngineStatus::Off);
            if !was_enabled && was_off {
                return;
            }
            out.changed = true;
            engine.enabled = false;
            engine.status = EngineStatus::Off;
        }
        self.reload_engine(id, at, &mut out.effects);
        out.effects.push(Effect::CloseActor { engine: id.clone() });
    }
}

#[derive(Clone, Copy)]
struct EnableChange<'a> {
    id: &'a EngineId,
    enabled: bool,
}
