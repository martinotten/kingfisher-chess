//! Writing the last puzzle results before a tab closes or the window quits.

use futures_channel::oneshot;
use futures_util::FutureExt as _;
use futures_util::future::BoxFuture;
use gpui::{App, AsyncApp};
use kingfisher_app::solve_puzzles::{
    PuzzleAction, SessionWriteRequest, SessionWriteResult, SolvePuzzlesError,
};

use super::super::JobFailure;
use super::super::describe_activity::ActivityFlushError;
use super::super::report_problems::job_failure_problem;
use super::PuzzleLink;
use crate::solve_puzzles::solve_problem;
use crate::translate_text::Language;

/// Why the last results could not be written.
enum FlushFailure {
    Rejected(SolvePuzzlesError),
    Stopped,
}

impl From<FlushFailure> for ActivityFlushError {
    fn from(failure: FlushFailure) -> Self {
        match failure {
            FlushFailure::Rejected(error) => {
                Self::new(move |language| solve_problem(language, &error).message)
            }
            FlushFailure::Stopped => {
                Self::new(|language| job_failure_problem(language, JobFailure::Cancelled).message)
            }
        }
    }
}

impl PuzzleLink {
    /// Writes everything still unsaved, for a window that wants to quit.
    pub(super) fn flush_session(&self) -> BoxFuture<'static, Result<(), ActivityFlushError>> {
        let link = self.clone();
        async move { link.write_pending().await.map_err(Into::into) }.boxed()
    }

    /// Writes everything still unsaved and lets go of the database.
    pub(super) fn finish_session(&self, cx: &mut App) -> BoxFuture<'static, ()> {
        let link = self.clone();
        cx.spawn(async move |cx| {
            let result = link.write_pending().await;
            link.lock().flow.close_database();
            if let Err(FlushFailure::Rejected(error)) = result {
                link.report_lost_results(&error, cx);
            }
        })
        .boxed()
    }

    fn report_lost_results(&self, error: &SolvePuzzlesError, cx: &mut AsyncApp) {
        drop(self.workspace.update(cx, |workspace, cx| {
            workspace.emit_problem(solve_problem(Language::current(cx), error), cx);
        }));
    }

    async fn write_pending(&self) -> Result<(), FlushFailure> {
        while let Some(request) = self.take_write()? {
            let result = self.run_write(request).await?;
            self.apply_write(result)?;
        }
        Ok(())
    }

    fn take_write(&self) -> Result<Option<SessionWriteRequest>, FlushFailure> {
        self.lock()
            .flow
            .take_flush_request()
            .map_err(FlushFailure::Rejected)
    }

    async fn run_write(
        &self,
        request: SessionWriteRequest,
    ) -> Result<SessionWriteResult, FlushFailure> {
        let (sender, receiver) = oneshot::channel();
        self.jobs.spawn_blocking(Box::new(move || {
            drop(sender.send(request.run()));
        }));
        receiver.await.map_err(|_| FlushFailure::Stopped)
    }

    fn apply_write(&self, result: SessionWriteResult) -> Result<(), FlushFailure> {
        let now = self.now();
        let mut state = self.lock();
        drop(state.flow.apply(PuzzleAction::WriteResult(result), now));
        match state.flow.snapshot().save_error.clone() {
            Some(error) => Err(FlushFailure::Rejected(error)),
            None => Ok(()),
        }
    }
}
