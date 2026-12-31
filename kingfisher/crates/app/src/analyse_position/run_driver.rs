//! Asynchronous driver: applies events, schedules timers and runs actor work.

use crate::run_engine::EngineId;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;

use crate::run_engine::{EngineBinary, EngineError, EngineLauncher};
use crate::run_jobs::{JobEnd, JobSlot, Updates};

use super::run_engine_job::{EngineJob, run_engine_job};
use super::send_commands::{
    ActorCommand, ActorControl, ActorEvent, Command, Effect, EngineSearch, Event, LineReport,
    StartSearchEffect,
};
use super::store_actors::{ActorHandle, ActorId, Shared};

pub(super) enum DriverCommand {
    Command(Command),
    Actor {
        engine: EngineId,
        actor_id: ActorId,
        event: ActorEvent,
    },
    Shutdown,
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
    let (id, logs) = (engine.clone(), Arc::clone(&context.shared.logs));
    let updates = slot.start(&context.runtime, move |cancel, reporter| {
        let job = EngineJob {
            id,
            binary,
            logs,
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
