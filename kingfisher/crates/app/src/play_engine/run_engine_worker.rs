//! One background worker per engine side, owning its session process.

use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};

use crate::run_engine::{
    EngineBinary, EngineError, EngineLauncher, EngineSession, LineSink, OptionValue, SearchEnd,
    SearchRequest,
};
use crate::run_jobs::{Cancel, JobSlot, Reporter, Updates};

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
}

/// A live engine worker owned by one game.
pub(super) struct EngineWorker {
    pub(super) updates: Updates<EngineReply>,
    commands: mpsc::UnboundedSender<EngineCommand>,
    closed: watch::Receiver<bool>,
    _slot: JobSlot<EngineReply>,
}

enum EngineCommand {
    Search {
        token: SearchToken,
        request: SearchRequest,
        cancel: Cancel,
    },
    Shutdown,
}

struct WorkerContext {
    side: Color,
    launcher: Arc<dyn EngineLauncher>,
    binary: EngineBinary,
    options: Vec<OptionValue>,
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

struct SearchTask {
    token: SearchToken,
    request: SearchRequest,
    cancel: Cancel,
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
        } = setup;
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let (closed_tx, closed) = watch::channel(false);
        let context = WorkerContext {
            side,
            launcher,
            binary,
            options,
        };
        let job = WorkerJob {
            context,
            session: Some(session),
            commands: commands_rx,
            closed: closed_tx,
        };
        let mut slot = JobSlot::new();
        let updates = slot.start(runtime, move |cancel, reporter| {
            run_worker(job, reporter, cancel)
        });
        Self {
            updates,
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
            .send(EngineCommand::Search {
                token,
                request,
                cancel,
            })
            .is_ok()
    }

    /// Stops the worker and waits a bounded time for its session to close.
    pub(super) async fn close(mut self) {
        drop(self.commands.send(EngineCommand::Shutdown));
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
            if *self.closed.borrow() {
                return;
            }
            loop {
                if self.closed.changed().await.is_err() || *self.closed.borrow() {
                    return;
                }
            }
        })
        .await;
    }
}

async fn run_worker(mut job: WorkerJob, reporter: Reporter<EngineReply>, cancel: Cancel) {
    while let Some(command) = next_command(&mut job.commands, &cancel).await {
        let EngineCommand::Search {
            token,
            request,
            cancel: search_cancel,
        } = command
        else {
            break;
        };
        let task = SearchTask {
            token,
            request,
            cancel: search_cancel,
        };
        let outcome = handle_search(&mut job, task, &cancel).await;
        if let Some(reply) = outcome.reply {
            reporter.report(reply);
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

async fn handle_search(job: &mut WorkerJob, task: SearchTask, job_cancel: &Cancel) -> SearchOutcome {
    let side = job.context.side;
    if job.session.is_none() {
        match ensure_session(job, job_cancel).await {
            SessionState::Ready => {}
            SessionState::Stopped => {
                return SearchOutcome {
                    reply: None,
                    stop: true,
                };
            }
            SessionState::Failed(error) => {
                return SearchOutcome {
                    reply: Some(EngineReply {
                        side,
                        token: task.token,
                        result: Err(error),
                    }),
                    stop: false,
                };
            }
        }
    }
    let Some(session) = job.session.as_mut() else {
        return SearchOutcome {
            reply: None,
            stop: true,
        };
    };
    let Some(result) = run_one_search(session, task.request, task.cancel.clone(), job_cancel).await
    else {
        return SearchOutcome {
            reply: None,
            stop: true,
        };
    };
    if task.cancel.is_cancelled() {
        if result.is_err() {
            close_slot_session(&mut job.session).await;
        }
        return SearchOutcome {
            reply: None,
            stop: false,
        };
    }
    match result {
        Ok(end) => SearchOutcome {
            reply: Some(EngineReply {
                side,
                token: task.token,
                result: Ok(end),
            }),
            stop: false,
        },
        Err(error) => {
            close_slot_session(&mut job.session).await;
            SearchOutcome {
                reply: Some(EngineReply {
                    side,
                    token: task.token,
                    result: Err(error),
                }),
                stop: false,
            }
        }
    }
}

enum SessionState {
    Ready,
    Stopped,
    Failed(EngineError),
}

async fn ensure_session(job: &mut WorkerJob, cancel: &Cancel) -> SessionState {
    let launched = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        result = launch_configured(
            &*job.context.launcher,
            &job.context.binary,
            &job.context.options,
            cancel,
        ) => Some(result),
    };
    match launched {
        None => SessionState::Stopped,
        Some(Err(error)) => SessionState::Failed(error),
        Some(Ok(session)) => {
            job.session = Some(session);
            SessionState::Ready
        }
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
    if stopping {
        None
    } else {
        Some(result)
    }
}

/// Launches an engine session with cancel support and applies its options.
pub(super) async fn launch_configured(
    launcher: &dyn EngineLauncher,
    binary: &EngineBinary,
    options: &[OptionValue],
    cancel: &Cancel,
) -> Result<Box<dyn EngineSession>, EngineError> {
    let mut session = launcher.launch(binary.clone(), cancel.clone()).await?;
    match session.configure(options).await {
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

