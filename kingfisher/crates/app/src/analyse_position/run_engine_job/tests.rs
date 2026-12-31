#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests create Tokio runtimes to drive jobs; production runtimes belong to desktop"
)]

use futures_util::future::BoxFuture;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use super::*;
use crate::run_engine::{
    BestMove, EngineBinary, EngineDescription, EngineLog, MultiPv, SearchEnd, SearchLimit,
};
use crate::run_jobs::{JobSlot, Reporter};

struct StubLauncher;

struct StubSession {
    description: EngineDescription,
    cancel_search: bool,
}

impl EngineSession for StubSession {
    fn description(&self) -> &EngineDescription {
        &self.description
    }

    fn configure<'a>(
        &'a mut self,
        _options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>> {
        Box::pin(async { Ok(()) })
    }

    fn search<'a>(
        &'a mut self,
        _request: SearchRequest,
        _cancel: Cancel,
        _on_line: LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
        let result = if self.cancel_search {
            Err(EngineError::Cancelled)
        } else {
            Ok(SearchEnd {
                best_move: BestMove::None,
                ponder: None,
            })
        };
        Box::pin(async move { result })
    }

    fn log(&self) -> EngineLog {
        EngineLog::new(1)
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

impl EngineLauncher for StubLauncher {
    fn launch(
        &self,
        _engine: EngineBinary,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        Box::pin(async {
            Ok(Box::new(StubSession {
                description: EngineDescription::default(),
                cancel_search: false,
            }) as Box<dyn EngineSession>)
        })
    }
}

fn request() -> SearchRequest {
    SearchRequest {
        position: shakmaty::Chess::default(),
        moves: Vec::new(),
        searchmoves: Vec::new(),
        multipv: MultiPv::default(),
        limit: SearchLimit::Infinite,
    }
}

async fn test_job(
    desired: Option<SearchToken>,
) -> (
    EngineJob,
    UnboundedSender<ActorCommand>,
    JobSlot<ActorEvent>,
) {
    let (reporter_tx, mut reporter_rx) = unbounded_channel();
    let mut slot = JobSlot::<ActorEvent>::new();
    let updates = slot.start(&Handle::current(), move |_, reporter| async move {
        drop(reporter_tx.send(reporter));
    });
    tokio::task::yield_now().await;
    let reporter: Reporter<ActorEvent> = reporter_rx.recv().await.unwrap();
    drop(updates);
    let control = Arc::new(ActorControl::new());
    if let Some(token) = desired {
        control.set_desired(token);
    }
    let (commands, receiver) = unbounded_channel();
    let job = EngineJob {
        id: EngineId::new("stub"),
        binary: EngineBinary::new("/stub"),
        logs: Arc::default(),
        launcher: Arc::new(StubLauncher),
        cancel: Cancel::new(),
        reporter: Arc::new(reporter),
        commands: receiver,
        control,
    };
    (job, commands, slot)
}

#[tokio::test]
async fn closed_commands_and_stale_commands_are_ignored() {
    let (job, commands, _slot) = test_job(None).await;
    let mut options = SentOptions::default();
    let step = handle_command(
        &job,
        &mut None,
        &mut options,
        ActorCommand {
            token: SearchToken(1),
            request: request(),
            options: Vec::new(),
        },
    )
    .await;
    assert!(matches!(step, JobStep::Continue));
    drop(commands);
    run_engine_job(job).await;
}

#[tokio::test]
async fn missing_session_and_unwanted_work_abort_cleanly() {
    let (job, _commands, _slot) = test_job(Some(SearchToken(1))).await;
    let mut session = None;
    let mut options = SentOptions::default();
    let mut attempt = SearchAttempt {
        job: &job,
        session: &mut session,
        options: &mut options,
        token: SearchToken(1),
        cancel: Cancel::new(),
    };
    assert!(matches!(attempt.configure(&[]).await, Phase::Aborted));
    assert!(matches!(attempt.search(request()).await, JobStep::Continue));
    let (unwanted, _commands2, _slot2) = test_job(None).await;
    let mut session2 = None;
    let mut options2 = SentOptions::default();
    let mut attempt2 = SearchAttempt {
        job: &unwanted,
        session: &mut session2,
        options: &mut options2,
        token: SearchToken(2),
        cancel: Cancel::new(),
    };
    assert!(matches!(attempt2.launch().await, Phase::Ready));
    assert!(matches!(
        attempt2.search(request()).await,
        JobStep::Continue
    ));
    assert!(session2.is_some());
}

#[tokio::test]
async fn cancelling_outer_work_after_launch_closes_the_new_session() {
    let (job, _commands, _slot) = test_job(Some(SearchToken(1))).await;
    job.cancel.cancel();
    let mut session = None;
    let mut options = SentOptions::default();
    let mut attempt = SearchAttempt {
        job: &job,
        session: &mut session,
        options: &mut options,
        token: SearchToken(1),
        cancel: Cancel::new(),
    };
    assert!(matches!(attempt.launch().await, Phase::Aborted));
    assert!(session.is_none());
}

#[tokio::test]
async fn cancelled_search_result_is_ignored() {
    let (job, _commands, _slot) = test_job(Some(SearchToken(1))).await;
    let mut session = Some(Box::new(StubSession {
        description: EngineDescription::default(),
        cancel_search: true,
    }) as Box<dyn EngineSession>);
    let mut options = SentOptions::default();
    let mut attempt = SearchAttempt {
        job: &job,
        session: &mut session,
        options: &mut options,
        token: SearchToken(1),
        cancel: Cancel::new(),
    };
    assert!(matches!(attempt.search(request()).await, JobStep::Continue));
}

#[tokio::test]
async fn wanted_requires_desired_token_and_neither_cancel() {
    let (job, _commands, _slot) = test_job(Some(SearchToken(1))).await;
    let mut session = None;
    let mut options = SentOptions::default();
    let attempt = SearchAttempt {
        job: &job,
        session: &mut session,
        options: &mut options,
        token: SearchToken(1),
        cancel: Cancel::new(),
    };
    assert!(attempt.wanted());
    let (cancelled_search, _commands2, _slot2) = test_job(Some(SearchToken(2))).await;
    let mut session2 = None;
    let mut options2 = SentOptions::default();
    let cancel = Cancel::new();
    cancel.cancel();
    let attempt2 = SearchAttempt {
        job: &cancelled_search,
        session: &mut session2,
        options: &mut options2,
        token: SearchToken(2),
        cancel,
    };
    assert!(!attempt2.wanted());
    let (unwanted, _commands3, _slot3) = test_job(None).await;
    let mut session3 = None;
    let mut options3 = SentOptions::default();
    let attempt3 = SearchAttempt {
        job: &unwanted,
        session: &mut session3,
        options: &mut options3,
        token: SearchToken(3),
        cancel: Cancel::new(),
    };
    assert!(!attempt3.wanted());
    let (cancelled_job, _commands4, _slot4) = test_job(Some(SearchToken(4))).await;
    cancelled_job.cancel.cancel();
    let mut session4 = None;
    let mut options4 = SentOptions::default();
    let attempt4 = SearchAttempt {
        job: &cancelled_job,
        session: &mut session4,
        options: &mut options4,
        token: SearchToken(4),
        cancel: Cancel::new(),
    };
    assert!(!attempt4.wanted());
}
