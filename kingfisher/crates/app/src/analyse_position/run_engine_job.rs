//! Long-lived actor owning one engine process across position changes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;

use crate::run_engine::{
    EngineError, EngineLauncher, EngineSession, LineSink, OptionValue, SearchLine, SearchRequest,
};
use crate::run_jobs::{Cancel, Reporter};

use super::analyse_control::{ActorCommand, ActorControl, ActorEvent, SearchToken};
use super::describe_analysis::EngineProgram;

pub(super) const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

/// Everything one engine actor needs for its lifetime.
pub(super) struct EngineJob {
    pub(super) program: EngineProgram,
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
            .launch(self.job.program.binary(), self.cancel.clone())
            .await;
        if self.job.cancel.is_cancelled() {
            if let Ok(session) = result {
                close_session(Some(session)).await;
            }
            return Phase::Aborted;
        }
        if !self.wanted() {
            if let Ok(session) = result {
                close_session(Some(session)).await;
            }
            return Phase::Aborted;
        }
        match result {
            Ok(session) => {
                *self.session = Some(session);
                Phase::Ready
            }
            Err(error) => Phase::Failed(error),
        }
    }

    async fn configure(&mut self, options: &[OptionValue]) -> Phase {
        let cancel = self.cancel.clone();
        let configured = {
            let Some(session) = self.session.as_mut() else {
                return Phase::Aborted;
            };
            let configure = session.configure(options);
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
            Some(Ok(())) => Phase::Ready,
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
    loop {
        let command = tokio::select! {
            biased;
            _ = job.cancel.cancelled() => break,
            command = job.commands.recv() => command,
        };
        let Some(command) = command else {
            break;
        };
        match handle_command(&job, &mut session, command).await {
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
    command: ActorCommand,
) -> JobStep {
    let token = command.token;
    let cancel = job.cancel.child();
    if !job.control.begin(token, cancel.clone()) {
        return JobStep::Continue;
    }
    let mut attempt = SearchAttempt {
        job,
        session,
        token,
        cancel,
    };
    let step = match attempt.launch().await {
        Phase::Aborted => JobStep::Continue,
        Phase::Failed(error) => JobStep::Failed(error),
        Phase::Ready => match attempt.configure(&command.options).await {
            Phase::Aborted => JobStep::Continue,
            Phase::Failed(error) => JobStep::Failed(error),
            Phase::Ready => attempt.search(command.request).await,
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
