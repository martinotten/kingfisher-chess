//! Long-lived actor owning one engine process across position changes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;

use crate::run_engine::{
    EngineBinary, EngineError, EngineId, EngineLauncher, EngineSession, LineSink, OptionValue,
    SearchLine, SearchRequest,
};
use crate::run_jobs::{Cancel, Reporter};

use super::apply_options::SentOptions;
use super::record_logs::SessionLogs;
use super::send_commands::{ActorCommand, ActorControl, ActorEvent, SearchToken};

pub(super) const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

/// Everything one engine actor needs for its lifetime.
pub(super) struct EngineJob {
    pub(super) id: EngineId,
    pub(super) binary: EngineBinary,
    pub(super) logs: Arc<SessionLogs>,
    pub(super) launcher: Arc<dyn EngineLauncher>,
    pub(super) cancel: Cancel,
    pub(super) reporter: Arc<Reporter<ActorEvent>>,
    pub(super) commands: UnboundedReceiver<ActorCommand>,
    pub(super) control: Arc<ActorControl>,
}

enum Phase {
    Ready,
    Aborted,
    Failed(EngineError),
}

enum JobStep {
    Continue,
    Exit,
    Failed(EngineError),
}

struct SearchAttempt<'a> {
    job: &'a EngineJob,
    session: &'a mut Option<Box<dyn EngineSession>>,
    options: &'a mut SentOptions,
    token: SearchToken,
    cancel: Cancel,
}

impl SearchAttempt<'_> {
    fn wanted(&self) -> bool {
        self.job.control.is_desired(self.token)
            && !self.cancel.is_cancelled()
            && !self.job.cancel.is_cancelled()
    }

    async fn launch(&mut self) -> Phase {
        if self.session.is_some() {
            return Phase::Ready;
        }
        let result = self
            .job
            .launcher
            .launch(self.job.binary.clone(), self.job.cancel.clone())
            .await;
        if self.job.cancel.is_cancelled() {
            if let Ok(session) = result {
                close_session(Some(session)).await;
            }
            return Phase::Aborted;
        }
        match result {
            Ok(session) => {
                self.job.logs.keep(self.job.id.clone(), session.log());
                *self.session = Some(session);
                Phase::Ready
            }
            Err(error) => Phase::Failed(error),
        }
    }

    async fn configure(&mut self, options: &[OptionValue]) -> Phase {
        let plan = {
            let Some(session) = self.session.as_ref() else {
                return Phase::Aborted;
            };
            self.options.plan(session.description(), options)
        };
        if plan.commands.is_empty() {
            self.options.commit(plan);
            return Phase::Ready;
        }
        let cancel = self.job.cancel.clone();
        let configured = {
            let Some(session) = self.session.as_mut() else {
                return Phase::Aborted;
            };
            let configure = session.configure(&plan.commands);
            tokio::pin!(configure);
            tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                result = &mut configure => Some(result),
            }
        };
        match configured {
            None => {
                close_session(self.session.take()).await;
                Phase::Aborted
            }
            Some(Ok(())) => {
                self.options.commit(plan);
                Phase::Ready
            }
            Some(Err(error)) => Phase::Failed(error),
        }
    }

    async fn search(&mut self, request: SearchRequest) -> JobStep {
        if !self.wanted() {
            return JobStep::Continue;
        }
        self.job.reporter.report(ActorEvent::Started(self.token));
        let sink = self.line_sink();
        let Some(session) = self.session.as_mut() else {
            return JobStep::Continue;
        };
        let result = session.search(request, self.cancel.clone(), sink).await;
        if self.job.cancel.is_cancelled() {
            return JobStep::Exit;
        }
        match result {
            Ok(_) => {
                if self.job.control.is_desired(self.token) {
                    self.job
                        .reporter
                        .report(ActorEvent::Ended { token: self.token });
                }
                JobStep::Continue
            }
            Err(EngineError::Cancelled) => JobStep::Continue,
            Err(error) => JobStep::Failed(error),
        }
    }

    fn line_sink(&self) -> LineSink {
        let reporter = Arc::clone(&self.job.reporter);
        let token = self.token;
        let mut latest: BTreeMap<u16, SearchLine> = BTreeMap::new();
        LineSink::new(move |line| {
            latest.insert(line.multipv.get(), line);
            let lines: Vec<SearchLine> = latest.values().cloned().collect();
            reporter.report_latest(ActorEvent::Lines { token, lines });
        })
    }
}

/// Runs one engine actor until it is cancelled or fails.
pub(super) async fn run_engine_job(mut job: EngineJob) {
    let mut session = None;
    let mut options = SentOptions::default();
    loop {
        let command = tokio::select! {
            biased;
            _ = job.cancel.cancelled() => break,
            command = job.commands.recv() => command,
        };
        let Some(command) = command else {
            break;
        };
        match handle_command(&job, &mut session, &mut options, command).await {
            JobStep::Continue => {}
            JobStep::Exit => break,
            JobStep::Failed(error) => {
                job.reporter.report(ActorEvent::Failed(error));
                break;
            }
        }
    }
    close_session(session).await;
}

async fn handle_command(
    job: &EngineJob,
    session: &mut Option<Box<dyn EngineSession>>,
    options: &mut SentOptions,
    command: ActorCommand,
) -> JobStep {
    let token = command.token;
    let cancel = job.cancel.child();
    let mut attempt = SearchAttempt {
        job,
        session,
        options,
        token,
        cancel,
    };
    let step = match attempt.launch().await {
        Phase::Aborted => JobStep::Continue,
        Phase::Failed(error) => JobStep::Failed(error),
        Phase::Ready => match attempt.configure(&command.options).await {
            Phase::Aborted => JobStep::Continue,
            Phase::Failed(error) => JobStep::Failed(error),
            Phase::Ready => {
                if !job.control.begin(token, attempt.cancel.clone()) {
                    JobStep::Continue
                } else {
                    attempt.search(command.request).await
                }
            }
        },
    };
    job.control.finish(token);
    step
}

async fn close_session(session: Option<Box<dyn EngineSession>>) {
    let Some(session) = session else {
        return;
    };
    drop(tokio::time::timeout(CLOSE_TIMEOUT, session.close()).await);
}

#[cfg(test)]
mod tests;
