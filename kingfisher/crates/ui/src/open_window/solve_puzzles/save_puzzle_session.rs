//! Flushing pending puzzle sessions before quitting or closing a tab.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_channel::oneshot;
use futures_util::future::BoxFuture;
use kingfisher_app::solve_puzzles::{PuzzleAction, PuzzleSnapshot};

use super::super::describe_activity::ActivityFlushError;
use super::super::start_environment::SpawnJobs;
use super::{PuzzleState, lock};

#[derive(Clone)]
pub(super) struct PuzzleFlusher {
    pub(super) state: Arc<Mutex<PuzzleState>>,
    pub(super) solve_slot: Arc<Mutex<Option<Arc<PuzzleSnapshot>>>>,
    pub(super) jobs: Arc<dyn SpawnJobs>,
    pub(super) clock: Arc<dyn Fn() -> Duration + Send + Sync>,
}

impl PuzzleFlusher {
    pub(super) fn flush_all(&self) -> BoxFuture<'static, Result<(), ActivityFlushError>> {
        let flusher = self.clone();
        Box::pin(async move { flusher.flush_loop().await })
    }

    async fn flush_loop(&self) -> Result<(), ActivityFlushError> {
        loop {
            let Some(request) = self.take_request()? else {
                return Ok(());
            };
            let result = self.run_request(request).await?;
            self.apply_result(result)?;
        }
    }

    fn take_request(&self) -> Result<Option<kingfisher_app::solve_puzzles::SessionWriteRequest>, ActivityFlushError> {
        let mut state = lock(&self.state);
        state
            .flow
            .take_flush_request()
            .map_err(|error| ActivityFlushError::new(error.to_string()))
    }

    async fn run_request(
        &self,
        request: kingfisher_app::solve_puzzles::SessionWriteRequest,
    ) -> Result<kingfisher_app::solve_puzzles::SessionWriteResult, ActivityFlushError> {
        let (sender, receiver) = oneshot::channel();
        self.jobs.spawn_blocking(Box::new(move || {
            drop(sender.send(request.run()));
        }));
        receiver
            .await
            .map_err(|_| ActivityFlushError::new("the puzzle session write stopped"))
    }

    fn apply_result(
        &self,
        result: kingfisher_app::solve_puzzles::SessionWriteResult,
    ) -> Result<(), ActivityFlushError> {
        let mut state = lock(&self.state);
        let now = (self.clock)();
        let _ = state.flow.apply(PuzzleAction::WriteResult(result), now);
        let snapshot = state.flow.snapshot();
        let error = snapshot.save_error.clone();
        *lock(&self.solve_slot) = Some(snapshot);
        match error {
            Some(error) => Err(ActivityFlushError::new(error.to_string())),
            None => Ok(()),
        }
    }

    pub(super) fn close_database(&self) {
        let mut state = lock(&self.state);
        state.flow.close_database();
        let snapshot = state.flow.snapshot();
        *lock(&self.solve_slot) = Some(snapshot);
    }
}
