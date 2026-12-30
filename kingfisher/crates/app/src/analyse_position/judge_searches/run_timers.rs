//! Deadlines for delayed search starts and throttled line updates.

use crate::run_engine::EngineId;
use std::collections::BTreeMap;
use std::time::Duration;

use super::super::publish_analysis::{EngineStatus, PositionPath, SearchSettings};
use super::super::send_commands::{Effect, StartSearchEffect};
use super::{ActiveSearch, Decision, EngineState, Outcome};
use crate::run_engine::EngineBinary;

struct TickContext {
    at: Duration,
    legal: bool,
    allowed: bool,
    position: PositionPath,
}

struct PlannedStart {
    index: usize,
    engine: EngineId,
    settings: SearchSettings,
    binary: EngineBinary,
}

impl Decision {
    pub(super) fn tick(&mut self, at: Duration, out: &mut Outcome) {
        let context = TickContext {
            at,
            legal: self.has_legal_moves(),
            allowed: self.allowed,
            position: self.shown.clone(),
        };
        for engine in &mut self.engines {
            flush_due(engine, at, out);
        }
        let starts = self.planned_starts(&context);
        self.activate_starts(&context, starts, out);
    }

    fn planned_starts(&self, context: &TickContext) -> Vec<PlannedStart> {
        let mut starts = Vec::new();
        for (index, engine) in self.engines.iter().enumerate() {
            let Some(deadline) = engine.pending_start else {
                continue;
            };
            if context.at < deadline || !can_start(engine, context) {
                continue;
            }
            starts.push(PlannedStart {
                index,
                engine: engine.config.id.clone(),
                settings: engine.config.settings.clone(),
                binary: engine.config.binary.clone(),
            });
        }
        starts
    }

    fn activate_starts(
        &mut self,
        context: &TickContext,
        starts: Vec<PlannedStart>,
        out: &mut Outcome,
    ) {
        let mut active = BTreeMap::new();
        for start in starts {
            let token = self.next_token();
            let request = context.position.search_request(&start.settings);
            let options = start.settings.options.clone();
            active.insert(
                start.index,
                ActiveSearch {
                    token,
                    position: context.position.position().clone(),
                    history: context.position.history().to_vec(),
                    settings: start.settings,
                },
            );
            out.effects
                .push(Effect::StartSearch(Box::new(StartSearchEffect {
                    engine: start.engine,
                    token,
                    binary: start.binary,
                    request,
                    options,
                })));
        }
        for (index, engine) in self.engines.iter_mut().enumerate() {
            if engine
                .pending_start
                .is_some_and(|deadline| context.at >= deadline)
            {
                engine.pending_start = None;
            }
            if let Some(search) = active.remove(&index) {
                engine.active = Some(search);
            }
        }
    }

    pub(crate) fn next_deadline(&self) -> Option<Duration> {
        let mut deadline: Option<Duration> = None;
        for engine in &self.engines {
            for candidate in [engine.pending_start, engine.pending_flush]
                .into_iter()
                .flatten()
            {
                deadline = Some(match deadline {
                    Some(current) => current.min(candidate),
                    None => candidate,
                });
            }
        }
        deadline
    }
}

fn can_start(engine: &EngineState, context: &TickContext) -> bool {
    engine.enabled
        && context.allowed
        && context.legal
        && !matches!(engine.status, EngineStatus::Failed(_))
        && engine.active.is_none()
}

fn flush_due(engine: &mut EngineState, at: Duration, out: &mut Outcome) {
    if engine.pending_flush.is_some_and(|due| at >= due) {
        if engine.lines_dirty {
            super::apply_actor::commit_lines(engine, at, out);
        } else {
            engine.pending_flush = None;
        }
    }
}
