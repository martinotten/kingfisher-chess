//! One background worker per engine side, owning its session process.

use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};

use super::describe_game::BackgroundEvent;
use crate::run_engine::{
    EngineBinary, EngineError, EngineLauncher, EngineSession, LineSink, OptionValue, SearchEnd,
    SearchRequest,
};
use crate::run_jobs::{Cancel, JobSlot};
use tokio::sync::mpsc::UnboundedSender;

use super::describe_game::{EngineReply, SearchToken};
use shakmaty::Color;

/// Upper bound for closing one engine session.
pub(super) const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Everything needed to start one engine worker.
pub(super) struct WorkerSetup {
    pub(super) side: Color,
    pub(super) launcher: Arc<dyn EngineLauncher>,
    pub(super) binary: EngineBinary,
    pub(super) options: Vec<OptionValue>,
    pub(super) session: Box<dyn EngineSession>,
    pub(super) events: UnboundedSender<BackgroundEvent>,
}

/// A live engine worker owned by one game.
pub(super) struct EngineWorker {
    commands: mpsc::UnboundedSender<EngineCommand>,
    closed: watch::Receiver<bool>,
    _slot: JobSlot<EngineReply>,
}

struct SearchCommand {
    token: SearchToken,
    request: SearchRequest,
    cancel: Cancel,
}

enum EngineCommand {
    Search(Box<SearchCommand>),
    Shutdown,
}

struct WorkerContext {
    side: Color,
    launcher: Arc<dyn EngineLauncher>,
    binary: EngineBinary,
    options: Vec<OptionValue>,
    events: UnboundedSender<BackgroundEvent>,
}

struct WorkerJob {
    context: WorkerContext,
    session: Option<Box<dyn EngineSession>>,
    commands: mpsc::UnboundedReceiver<EngineCommand>,
    closed: watch::Sender<bool>,
}

struct SearchOutcome {
    reply: Option<EngineReply>,
    stop: bool,
}

impl EngineWorker {
    /// Starts the worker job with an already launched and configured session.
    pub(super) fn spawn(runtime: &Handle, setup: WorkerSetup) -> Self {
        let WorkerSetup {
            side,
            launcher,
            binary,
            options,
            session,
            events,
        } = setup;
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let (closed_tx, closed) = watch::channel(false);
        let context = WorkerContext {
            side,
            launcher,
            binary,
            options,
            events,
        };
        let job = WorkerJob {
            context,
            session: Some(session),
            commands: commands_rx,
            closed: closed_tx,
        };
        let mut slot = JobSlot::new();
        let _updates = slot.start(runtime, move |cancel, _reporter| run_worker(job, cancel));
        Self {
            commands,
            closed,
            _slot: slot,
        }
    }

    /// Sends one search to this side's engine.
    pub(super) fn search(
        &self,
        token: SearchToken,
        request: SearchRequest,
        cancel: Cancel,
    ) -> bool {
        self.commands
            .send(EngineCommand::Search(Box::new(SearchCommand {
                token,
                request,
                cancel,
            })))
            .is_ok()
    }

    /// Stops the worker and waits a bounded time for its session to close.
    pub(super) async fn close(mut self) {
        drop(self.commands.send(EngineCommand::Shutdown));
        if !*self.closed.borrow() {
            drop(tokio::time::timeout(CLOSE_TIMEOUT, wait_closed(&mut self.closed)).await);
        }
    }
}

async fn wait_closed(closed: &mut watch::Receiver<bool>) {
    while closed.changed().await.is_ok() {
        if *closed.borrow() {
            return;
        }
    }
}

async fn run_worker(mut job: WorkerJob, cancel: Cancel) {
    while let Some(command) = next_command(&mut job.commands, &cancel).await {
        let EngineCommand::Search(command) = command else {
            break;
        };
        let outcome = handle_search(&mut job, *command, &cancel).await;
        if let Some(reply) = outcome.reply
            && job
                .context
                .events
                .send(BackgroundEvent::Engine(reply))
                .is_err()
        {
            break;
        }
        if outcome.stop {
            break;
        }
    }
    close_slot_session(&mut job.session).await;
    job.closed.send_replace(true);
}

async fn next_command(
    commands: &mut mpsc::UnboundedReceiver<EngineCommand>,
    cancel: &Cancel,
) -> Option<EngineCommand> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        command = commands.recv() => command,
    }
}

struct SearchOutcomeData {
    token: SearchToken,
    cancelled: bool,
    result: Result<SearchEnd, EngineError>,
}

async fn handle_search(
    job: &mut WorkerJob,
    command: SearchCommand,
    job_cancel: &Cancel,
) -> SearchOutcome {
    let side = job.context.side;
    let mut session = match job.session.take() {
        Some(session) => session,
        None => match launch_session(job, job_cancel).await {
            Ok(session) => session,
            Err(error) => {
                return SearchOutcome {
                    reply: Some(EngineReply {
                        side,
                        token: command.token,
                        result: Err(error),
                    }),
                    stop: false,
                };
            }
        },
    };
    let result = run_one_search(
        &mut session,
        command.request,
        command.cancel.clone(),
        job_cancel,
    )
    .await;
    let Some(result) = result else {
        close_session_bounded(session).await;
        return SearchOutcome {
            reply: None,
            stop: true,
        };
    };
    let data = SearchOutcomeData {
        token: command.token,
        cancelled: command.cancel.is_cancelled(),
        result,
    };
    finish_search(job, session, data).await
}

async fn finish_search(
    job: &mut WorkerJob,
    session: Box<dyn EngineSession>,
    data: SearchOutcomeData,
) -> SearchOutcome {
    let side = job.context.side;
    if data.cancelled {
        if data.result.is_err() {
            close_session_bounded(session).await;
        } else {
            job.session = Some(session);
        }
        return SearchOutcome {
            reply: None,
            stop: false,
        };
    }
    match data.result {
        Ok(end) => {
            job.session = Some(session);
            SearchOutcome {
                reply: Some(EngineReply {
                    side,
                    token: data.token,
                    result: Ok(end),
                }),
                stop: false,
            }
        }
        Err(error) => {
            close_session_bounded(session).await;
            SearchOutcome {
                reply: Some(EngineReply {
                    side,
                    token: data.token,
                    result: Err(error),
                }),
                stop: false,
            }
        }
    }
}

async fn launch_session(
    job: &mut WorkerJob,
    cancel: &Cancel,
) -> Result<Box<dyn EngineSession>, EngineError> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(EngineError::Cancelled),
        result = launch_configured(
            &*job.context.launcher,
            &job.context.binary,
            &job.context.options,
            cancel,
        ) => result,
    }
}

async fn run_one_search(
    session: &mut Box<dyn EngineSession>,
    request: SearchRequest,
    search_cancel: Cancel,
    job_cancel: &Cancel,
) -> Option<Result<SearchEnd, EngineError>> {
    let future = session.search(request, search_cancel.clone(), LineSink::new(|_| {}));
    tokio::pin!(future);
    let mut stopping = false;
    let result = loop {
        if stopping {
            break future.await;
        }
        tokio::select! {
            biased;
            _ = job_cancel.cancelled() => {
                search_cancel.cancel();
                stopping = true;
            }
            result = &mut future => break result,
        }
    };
    if stopping { None } else { Some(result) }
}

/// Launches an engine session with cancel support and applies its options.
pub(super) async fn launch_configured(
    launcher: &dyn EngineLauncher,
    binary: &EngineBinary,
    options: &[OptionValue],
    cancel: &Cancel,
) -> Result<Box<dyn EngineSession>, EngineError> {
    let mut session = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(EngineError::Cancelled),
        result = launcher.launch(binary.clone(), cancel.clone()) => result?,
    };
    let configured = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(EngineError::Cancelled),
        result = session.configure(options) => result,
    };
    match configured {
        Ok(()) => Ok(session),
        Err(error) => {
            close_session_bounded(session).await;
            Err(error)
        }
    }
}

/// Closes a session, never waiting longer than [`CLOSE_TIMEOUT`].
pub(super) async fn close_session_bounded(session: Box<dyn EngineSession>) {
    drop(tokio::time::timeout(CLOSE_TIMEOUT, session.close()).await);
}

async fn close_slot_session(session: &mut Option<Box<dyn EngineSession>>) {
    if let Some(open) = session.take() {
        close_session_bounded(open).await;
    }
}
