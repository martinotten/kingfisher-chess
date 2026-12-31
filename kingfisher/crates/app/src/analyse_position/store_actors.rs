//! The running engine actors of one analysis and what they share with it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use super::judge_searches::Decision;
use super::record_logs::SessionLogs;
use super::send_commands::{ActorCommand, ActorControl, ActorEvent, Notifier, SearchToken};
use crate::run_engine::EngineId;
use crate::run_jobs::JobSlot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ActorId(pub(super) u64);

pub(super) struct ActorHandle {
    pub(super) id: ActorId,
    pub(super) _slot: JobSlot<ActorEvent>,
    pub(super) commands: UnboundedSender<ActorCommand>,
    pub(super) control: Arc<ActorControl>,
}

pub(super) struct ActorRegistry {
    pub(super) closed: bool,
    pub(super) next_actor: u64,
    pub(super) live_actors: usize,
    pub(super) actors: BTreeMap<EngineId, ActorHandle>,
}

pub(super) struct Shared {
    decision: Mutex<Decision>,
    pub(super) changes: Notifier,
    actors: Mutex<ActorRegistry>,
    pub(super) actors_done: watch::Sender<usize>,
    pub(super) logs: Arc<SessionLogs>,
}

impl Shared {
    pub(super) fn new(decision: Decision) -> Self {
        Self {
            decision: Mutex::new(decision),
            changes: Notifier::new(),
            actors: Mutex::new(ActorRegistry {
                closed: false,
                next_actor: 0,
                live_actors: 0,
                actors: BTreeMap::new(),
            }),
            actors_done: watch::channel(0).0,
            logs: Arc::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn actor_count(&self) -> usize {
        self.lock_actors().actors.len()
    }

    pub(super) fn lock_decision(&self) -> MutexGuard<'_, Decision> {
        self.decision
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn lock_actors(&self) -> MutexGuard<'_, ActorRegistry> {
        self.actors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn is_closed(&self) -> bool {
        self.lock_actors().closed
    }

    pub(super) fn mark_closed(&self) {
        let actors = {
            let mut registry = self.lock_actors();
            if registry.closed {
                return;
            }
            registry.closed = true;
            std::mem::take(&mut registry.actors)
        };
        // Drop the handles after releasing the actor map lock so cancelling
        // their job slots never runs while the map is locked.
        drop(actors);
    }

    pub(super) fn subscribe_actors(&self) -> watch::Receiver<usize> {
        self.actors_done.subscribe()
    }

    pub(super) fn actor_finished(&self) {
        let mut registry = self.lock_actors();
        registry.live_actors = registry.live_actors.saturating_sub(1);
        let live = registry.live_actors;
        self.actors_done.send_replace(live);
    }

    pub(super) fn remove_actor(&self, id: &EngineId) {
        let removed = self.lock_actors().actors.remove(id);
        // Cancel the job slot outside the actor map lock for the same reason.
        drop(removed);
    }

    pub(super) fn remove_actor_if(&self, id: &EngineId, actor: ActorId) {
        let removed = {
            let mut registry = self.lock_actors();
            let matches = registry
                .actors
                .get(id)
                .is_some_and(|handle| handle.id == actor);
            if matches {
                registry.actors.remove(id)
            } else {
                None
            }
        };
        // Cancelling the job slot must not run while the actor map is locked.
        drop(removed);
    }

    pub(super) fn is_current_actor(&self, id: &EngineId, actor: ActorId) -> bool {
        let registry = self.lock_actors();
        registry
            .actors
            .get(id)
            .is_some_and(|handle| handle.id == actor)
    }

    pub(super) fn actor_sender(
        &self,
        id: &EngineId,
        token: SearchToken,
    ) -> Option<(ActorId, UnboundedSender<ActorCommand>)> {
        let registry = self.lock_actors();
        if registry.closed {
            return None;
        }
        let handle = registry.actors.get(id)?;
        handle.control.set_desired(token);
        Some((handle.id, handle.commands.clone()))
    }

    pub(super) fn cancel_search(&self, id: &EngineId, token: SearchToken) {
        let registry = self.lock_actors();
        if let Some(handle) = registry.actors.get(id) {
            handle.control.cancel(token);
        }
    }
}
