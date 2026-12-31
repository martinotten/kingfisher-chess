#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests create Tokio runtimes to drive jobs; production runtimes belong to desktop"
)]

use crate::run_engine::EngineId;
use std::panic::{AssertUnwindSafe, catch_unwind};

use futures_util::future::BoxFuture;
use shakmaty::Chess;
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::Instant;

use futures_util::FutureExt;

use super::*;
use crate::analyse_position::judge_searches::Decision;
use crate::analyse_position::publish_analysis::{
    EngineConfig, EngineStatus, PositionPath, SearchSettings,
};
use crate::analyse_position::send_commands::{Command, Event};
use crate::run_engine::{
    EngineBinary, EngineError, EngineLauncher, MultiPv, SearchLimit, SearchRequest,
};
use crate::run_jobs::Cancel;

struct FailingLauncher;

impl EngineLauncher for FailingLauncher {
    fn launch(
        &self,
        _engine: EngineBinary,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn crate::run_engine::EngineSession>, EngineError>> {
        Box::pin(async { Err(EngineError::NotAnEngine) })
    }
}

fn test_shared() -> Arc<Shared> {
    Arc::new(Shared::new(Decision::new(
        PositionPath::new(Chess::default(), Vec::new()).unwrap(),
        Vec::new(),
    )))
}

fn context(shared: Arc<Shared>) -> (DriverContext, UnboundedReceiver<DriverCommand>) {
    let (events, receiver) = unbounded_channel();
    let context = DriverContext {
        shared,
        launcher: Arc::new(FailingLauncher),
        runtime: Handle::current(),
        events,
        start: Instant::now(),
    };
    (context, receiver)
}

fn request() -> SearchRequest {
    SearchRequest {
        position: Chess::default(),
        moves: Vec::new(),
        searchmoves: Vec::new(),
        multipv: MultiPv::default(),
        limit: SearchLimit::Infinite,
    }
}

fn start_effect(engine: &EngineId, token: u64) -> StartSearchEffect {
    StartSearchEffect {
        engine: engine.clone(),
        token: super::super::send_commands::SearchToken(token),
        binary: EngineBinary::new("/missing"),
        request: request(),
        options: Vec::new(),
    }
}

fn insert_handle(shared: &Shared, engine: &EngineId, actor: u64) {
    let (commands, receiver) = unbounded_channel();
    drop(receiver);
    let handle = ActorHandle {
        id: ActorId(actor),
        _slot: JobSlot::new(),
        commands,
        control: Arc::new(ActorControl::new()),
    };
    shared.lock_actors().actors.insert(engine.clone(), handle);
}

#[test]
fn poisoned_decision_and_actor_locks_recover() {
    let shared = test_shared();
    let poisoned = catch_unwind(AssertUnwindSafe(|| {
        let _guard = shared.lock_decision();
        panic!("poison decision");
    }));
    assert!(poisoned.is_err());
    assert!(shared.lock_decision().engines.is_empty());
    let poisoned = catch_unwind(AssertUnwindSafe(|| {
        let _guard = shared.lock_actors();
        panic!("poison actors");
    }));
    assert!(poisoned.is_err());
    assert!(!shared.is_closed());
}

#[test]
fn stale_and_mismatched_actor_operations_are_ignored() {
    let shared = test_shared();
    let engine = EngineId::new("a");
    assert!(!shared.is_current_actor(&engine, ActorId(1)));
    shared.cancel_search(&engine, super::super::send_commands::SearchToken(1));
    shared.remove_actor_if(&engine, ActorId(1));
    insert_handle(&shared, &engine, 1);
    assert!(shared.is_current_actor(&engine, ActorId(1)));
    shared.remove_actor_if(&engine, ActorId(2));
    assert!(shared.is_current_actor(&engine, ActorId(1)));
    shared.remove_actor_if(&engine, ActorId(1));
    assert!(!shared.is_current_actor(&engine, ActorId(1)));
    shared.mark_closed();
    shared.mark_closed();
    assert!(
        shared
            .actor_sender(&engine, super::super::send_commands::SearchToken(1))
            .is_none()
    );
}

#[tokio::test]
async fn closed_context_rejects_actor_and_search_work() {
    let shared = test_shared();
    shared.mark_closed();
    assert!(shared.is_closed());
    let (context, _receiver) = context(Arc::clone(&shared));
    let engine = EngineId::new("a");
    create_actor(
        &context,
        &engine,
        EngineBinary::new("/missing"),
        ActorCommand {
            token: super::super::send_commands::SearchToken(1),
            request: request(),
            options: Vec::new(),
        },
    );
    start_search(&context, start_effect(&engine, 1));
    assert!(!shared.is_current_actor(&engine, ActorId(1)));
}

#[tokio::test]
async fn stale_actor_event_is_dropped_and_shutdown_stops_the_driver() {
    let engine = EngineId::new("a");
    let config = EngineConfig::new(
        engine.clone(),
        EngineBinary::new("/stub"),
        SearchSettings::default(),
    );
    let path = PositionPath::new(Chess::default(), Vec::new()).unwrap();
    let mut decision = Decision::new(path, vec![config]);
    decision.apply(
        Duration::ZERO,
        Event::Command(Command::SetEnabled {
            engine: engine.clone(),
            enabled: true,
        }),
    );
    let shared = Arc::new(Shared::new(decision));
    insert_handle(&shared, &engine, 2);
    let (context, _receiver) = context(Arc::clone(&shared));
    let handled = handle_command(
        &context,
        DriverCommand::Actor {
            engine: engine.clone(),
            actor_id: ActorId(1),
            event: ActorEvent::Failed(EngineError::Silent),
        },
    );
    assert!(handled);
    assert!(shared.is_current_actor(&engine, ActorId(2)));
    assert_eq!(
        shared.lock_decision().engine(&engine).unwrap().status,
        EngineStatus::Starting
    );
    assert!(!handle_command(&context, DriverCommand::Shutdown));
}

#[tokio::test]
async fn failed_send_replaces_a_dead_actor_handle() {
    let shared = test_shared();
    let engine = EngineId::new("a");
    insert_handle(&shared, &engine, 1);
    shared.lock_actors().next_actor = 5;
    let (context, _receiver) = context(Arc::clone(&shared));
    start_search(&context, start_effect(&engine, 1));
    let actor = shared
        .lock_actors()
        .actors
        .get(&engine)
        .map(|handle| handle.id);
    assert!(actor.is_some_and(|id| id != ActorId(1)));
    shared.mark_closed();
    tokio::task::yield_now().await;
}

#[tokio::test]
async fn forwarder_stops_when_the_driver_channel_is_closed() {
    let (events, receiver) = unbounded_channel();
    drop(receiver);
    let mut slot = JobSlot::<ActorEvent>::new();
    let updates = slot.start(&Handle::current(), |_, reporter| async move {
        reporter.report(ActorEvent::Ended {
            token: super::super::send_commands::SearchToken(1),
        });
    });
    forward_events(events, EngineId::new("a"), ActorId(1), updates).await;
}

#[tokio::test(start_paused = true)]
async fn wait_until_waits_for_the_deadline_and_forever_without_one() {
    let start = Instant::now();
    let future = wait_until(start, Some(Duration::from_secs(10)));
    assert!(Box::pin(future).now_or_never().is_none());
    let past = wait_until(start, Some(Duration::from_secs(0)));
    assert!(Box::pin(past).now_or_never().is_some());
    let never = wait_until(start, None);
    assert!(Box::pin(never).now_or_never().is_none());
}
