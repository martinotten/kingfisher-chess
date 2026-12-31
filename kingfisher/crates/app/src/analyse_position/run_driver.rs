//! Asynchronous driver: applies events, schedules timers and runs actor work.

use crate::run_engine::EngineId;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::run_engine::{EngineBinary, EngineError, EngineLauncher};
use crate::run_jobs::{JobEnd, JobSlot, Updates};

use super::judge_searches::Decision;
use super::run_engine_job::{EngineJob, run_engine_job};
use super::send_commands::{
    ActorCommand, ActorControl, ActorEvent, Command, Effect, EngineSearch, Event, LineReport,
    Notifier, StartSearchEffect,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ActorId(pub(super) u64);

pub(super) enum DriverCommand {
    Command(Command),
    Actor {
        engine: EngineId,
        actor_id: ActorId,
        event: ActorEvent,
    },
    Shutdown,
}

struct ActorHandle {
    id: ActorId,
    _slot: JobSlot<ActorEvent>,
    commands: UnboundedSender<ActorCommand>,
    control: Arc<ActorControl>,
}

struct ActorRegistry {
    closed: bool,
    next_actor: u64,
    live_actors: usize,
    actors: BTreeMap<EngineId, ActorHandle>,
}

pub(super) struct Shared {
    decision: Mutex<Decision>,
    pub(super) changes: Notifier,
    actors: Mutex<ActorRegistry>,
    actors_done: watch::Sender<usize>,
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

    fn lock_actors(&self) -> MutexGuard<'_, ActorRegistry> {
        self.actors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn is_closed(&self) -> bool {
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

    fn actor_finished(&self) {
        let mut registry = self.lock_actors();
        registry.live_actors = registry.live_actors.saturating_sub(1);
        let live = registry.live_actors;
        self.actors_done.send_replace(live);
    }

    fn remove_actor(&self, id: &EngineId) {
        let removed = self.lock_actors().actors.remove(id);
        // Cancel the job slot outside the actor map lock for the same reason.
        drop(removed);
    }

    fn remove_actor_if(&self, id: &EngineId, actor: ActorId) {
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

    fn is_current_actor(&self, id: &EngineId, actor: ActorId) -> bool {
        let registry = self.lock_actors();
        registry
            .actors
            .get(id)
            .is_some_and(|handle| handle.id == actor)
    }

    fn actor_sender(
        &self,
        id: &EngineId,
        token: super::send_commands::SearchToken,
    ) -> Option<(ActorId, UnboundedSender<ActorCommand>)> {
        let registry = self.lock_actors();
        if registry.closed {
            return None;
        }
        let handle = registry.actors.get(id)?;
        handle.control.set_desired(token);
        Some((handle.id, handle.commands.clone()))
    }

    fn cancel_search(&self, id: &EngineId, token: super::send_commands::SearchToken) {
        let registry = self.lock_actors();
        if let Some(handle) = registry.actors.get(id) {
            handle.control.cancel(token);
        }
    }
}

pub(super) struct DriverContext {
    shared: Arc<Shared>,
    launcher: Arc<dyn EngineLauncher>,
    runtime: Handle,
    events: UnboundedSender<DriverCommand>,
    start: Instant,
}

impl DriverContext {
    fn apply_event(&self, at: Duration, event: Event) -> Vec<Effect> {
        let outcome = self.shared.lock_decision().apply(at, event);
        if outcome.changed {
            self.shared.changes.notify();
        }
        outcome.effects
    }
}

pub(super) fn spawn_driver(
    shared: Arc<Shared>,
    launcher: Arc<dyn EngineLauncher>,
    runtime: &Handle,
    start: Instant,
) -> UnboundedSender<DriverCommand> {
    let (events, receiver) = unbounded_channel();
    let context = DriverContext {
        shared,
        launcher,
        runtime: runtime.clone(),
        events: events.clone(),
        start,
    };
    drop(runtime.spawn(run_driver(context, receiver)));
    events
}

async fn run_driver(context: DriverContext, mut commands: UnboundedReceiver<DriverCommand>) {
    loop {
        let deadline = context.shared.lock_decision().next_deadline();
        let timer = wait_until(context.start, deadline);
        tokio::pin!(timer);
        tokio::select! {
            biased;
            command = commands.recv() => {
                let Some(command) = command else { break; };
                if !handle_command(&context, command) {
                    break;
                }
            }
            _ = &mut timer => {
                let effects = context.apply_event(context.start.elapsed(), Event::Tick);
                execute_effects(&context, effects);
                tokio::task::yield_now().await;
            }
        }
    }
    context.shared.mark_closed();
}

async fn wait_until(start: Instant, deadline: Option<Duration>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(start + at).await,
        None => std::future::pending::<()>().await,
    }
}

fn handle_command(context: &DriverContext, command: DriverCommand) -> bool {
    match command {
        DriverCommand::Shutdown => return false,
        DriverCommand::Command(command) => {
            let at = context.start.elapsed();
            let effects = context.apply_event(at, Event::Command(command));
            execute_effects(context, effects);
        }
        DriverCommand::Actor {
            engine,
            actor_id,
            event,
        } => {
            if !context.shared.is_current_actor(&engine, actor_id) {
                return true;
            }
            let failed = matches!(event, ActorEvent::Failed(_));
            let at = context.start.elapsed();
            let effects = context.apply_event(at, map_actor_event(engine.clone(), event));
            execute_effects(context, effects);
            if failed {
                context.shared.remove_actor_if(&engine, actor_id);
            }
        }
    }
    true
}

fn map_actor_event(engine: EngineId, event: ActorEvent) -> Event {
    match event {
        ActorEvent::Started(token) => Event::SearchStarted(EngineSearch { engine, token }),
        ActorEvent::Lines { token, lines } => Event::Lines(LineReport {
            engine,
            token,
            lines,
        }),
        ActorEvent::Ended { token } => Event::SearchEnded(EngineSearch { engine, token }),
        ActorEvent::Failed(error) => Event::SearchFailed { engine, error },
    }
}

fn execute_effects(context: &DriverContext, effects: Vec<Effect>) {
    for effect in effects {
        match effect {
            Effect::StartSearch(effect) => start_search(context, *effect),
            Effect::CancelSearch { engine, token } => context.shared.cancel_search(&engine, token),
            Effect::CloseActor { engine } => context.shared.remove_actor(&engine),
        }
    }
}

fn start_search(context: &DriverContext, effect: StartSearchEffect) {
    if context.shared.is_closed() {
        return;
    }
    let command = ActorCommand {
        token: effect.token,
        request: effect.request,
        options: effect.options,
    };
    if let Some((actor_id, sender)) = context.shared.actor_sender(&effect.engine, effect.token) {
        if sender.send(command.clone()).is_ok() {
            return;
        }
        context.shared.remove_actor_if(&effect.engine, actor_id);
    }
    create_actor(context, &effect.engine, effect.binary, command);
}

/// Decrements the live actor count even when its task panics or is dropped.
struct ActorDone(Arc<Shared>);

impl Drop for ActorDone {
    fn drop(&mut self) {
        self.0.actor_finished();
    }
}

fn create_actor(
    context: &DriverContext,
    engine: &EngineId,
    binary: EngineBinary,
    command: ActorCommand,
) {
    let mut registry = context.shared.lock_actors();
    if registry.closed {
        return;
    }
    registry.next_actor = registry.next_actor.wrapping_add(1);
    registry.live_actors = registry.live_actors.saturating_add(1);
    context
        .shared
        .actors_done
        .send_replace(registry.live_actors);
    let actor_id = ActorId(registry.next_actor);
    let control = Arc::new(ActorControl::new());
    control.set_desired(command.token);
    let (commands, receiver) = unbounded_channel();
    let mut slot = JobSlot::new();
    let launcher = Arc::clone(&context.launcher);
    let actor_control = Arc::clone(&control);
    let shared = Arc::clone(&context.shared);
    let updates = slot.start(&context.runtime, move |cancel, reporter| {
        let job = EngineJob {
            binary,
            launcher,
            cancel,
            reporter: Arc::new(reporter),
            commands: receiver,
            control: actor_control,
        };
        let done = ActorDone(shared);
        async move {
            let _done = done;
            run_engine_job(job).await;
        }
    });
    registry.actors.insert(
        engine.clone(),
        ActorHandle {
            id: actor_id,
            _slot: slot,
            commands: commands.clone(),
            control,
        },
    );
    drop(registry);
    drop(commands.send(command));
    let events = context.events.clone();
    let forwarder = forward_events(events, engine.clone(), actor_id, updates);
    drop(context.runtime.spawn(forwarder));
}

async fn forward_events(
    events: UnboundedSender<DriverCommand>,
    engine: EngineId,
    actor_id: ActorId,
    mut updates: Updates<ActorEvent>,
) {
    while let Some(event) = updates.next().await {
        let command = DriverCommand::Actor {
            engine: engine.clone(),
            actor_id,
            event,
        };
        if events.send(command).is_err() {
            return;
        }
    }
    if matches!(updates.end(), Some(JobEnd::Failed)) {
        let event = ActorEvent::Failed(EngineError::Crashed {
            stderr: Vec::new(),
            stdout: Vec::new(),
        });
        let command = DriverCommand::Actor {
            engine,
            actor_id,
            event,
        };
        drop(events.send(command));
    }
}

pub(super) fn send_command(events: &UnboundedSender<DriverCommand>, command: Command) {
    drop(events.send(DriverCommand::Command(command)));
}

#[cfg(test)]
mod tests;
