//! Writing practice progress in order, also before a tab closes or the window quits.

use std::sync::Arc;

use futures_channel::oneshot;
use futures_util::FutureExt as _;
use futures_util::future::BoxFuture;
use gpui::{App, AsyncApp};
use kingfisher_app::practice_openings::{PracticeError, PracticeSaveRequest, PracticeSaveResult};

use super::super::describe_activity::ActivityFlushError;
use super::PracticeLink;
use crate::practice_openings::practice_error_problem;
use crate::translate_text::Language;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attempt {
    /// Writes new answers; a failed write waits for the user.
    Due,
    /// Tries everything unsaved once more before it is lost.
    Last,
}

impl PracticeLink {
    /// Writes answers that were given since the last write.
    pub(super) async fn write_due_progress(&self) {
        drop(self.write_progress(Attempt::Due).await);
    }

    /// Writes everything still unsaved, for a window that wants to quit.
    pub(super) fn flush_progress(&self) -> BoxFuture<'static, Result<(), ActivityFlushError>> {
        let link = self.clone();
        async move {
            let written = link.write_progress(Attempt::Last).await;
            written.map_err(explain_lost_answers)
        }
        .boxed()
    }

    /// Writes everything still unsaved for a closed tab and reports a loss.
    pub(super) fn finish_progress(&self, cx: &mut App) -> BoxFuture<'static, ()> {
        let link = self.clone();
        cx.spawn(async move |cx| {
            if let Err(error) = link.write_progress(Attempt::Last).await {
                link.report_lost_answers(&error, cx);
            }
        })
        .boxed()
    }

    fn report_lost_answers(&self, error: &PracticeError, cx: &mut AsyncApp) {
        drop(self.workspace.update(cx, |workspace, cx| {
            workspace.emit_problem(practice_error_problem(Language::current(cx), error), cx);
        }));
    }

    async fn write_progress(&self, attempt: Attempt) -> Result<(), Arc<PracticeError>> {
        let _turn = self.writing.lock().await;
        while let Some(request) = self.take_request(attempt) {
            let result = self.run_write(request).await;
            self.finish_write(result)?;
        }
        Ok(())
    }

    fn take_request(&self, attempt: Attempt) -> Option<PracticeSaveRequest> {
        let mut state = self.lock();
        let flow = state.tab.flow_mut()?;
        match attempt {
            Attempt::Due => flow.take_save_request(),
            Attempt::Last => flow.take_closing_save_request(),
        }
    }

    /// The outcome of the write, `None` when its background work was lost.
    async fn run_write(&self, request: PracticeSaveRequest) -> Option<PracticeSaveResult> {
        let (sender, receiver) = oneshot::channel();
        let store = Arc::clone(&self.store);
        self.jobs.spawn_blocking(Box::new(move || {
            drop(sender.send(request.run(store.as_ref())));
        }));
        receiver.await.ok()
    }

    fn finish_write(&self, result: Option<PracticeSaveResult>) -> Result<(), Arc<PracticeError>> {
        let mut state = self.lock();
        let Some(flow) = state.tab.flow_mut() else {
            return Ok(());
        };
        match result {
            Some(result) => flow.take_save_result(result),
            None => flow.save_stopped(),
        }
        flow.save_error().cloned().map_or(Ok(()), Err)
    }
}

fn explain_lost_answers(error: Arc<PracticeError>) -> ActivityFlushError {
    ActivityFlushError::new(move |language| practice_error_problem(language, &error).message)
}
