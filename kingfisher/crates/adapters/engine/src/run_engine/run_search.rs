//! Runs one search: options, barrier, position, go, lines and bestmove.

use std::sync::Arc;

use kingfisher_app::run_engine::{BestMove, EngineError, LineSink, SearchEnd, SearchRequest};
use kingfisher_app::run_jobs::Cancel;
use shakmaty::Chess;
use tokio::task::JoinHandle;

use super::encode_command::{SearchPlan, plan_search};
use super::parse_bestmove::{parse_bestmove, split_word};
use super::parse_info::parse_info_line;
use super::publish_lines::{LineFeed, spawn_line_consumer};
use super::read_output::LineRead;
use super::run_session::UciEngineSession;
use super::spawn_engine::{Deadline, ProcessControl};
use super::wait_ready::{WaitFailure, wait_ready};

struct SearchGuard {
    control: Arc<ProcessControl>,
    consumer: Option<JoinHandle<()>>,
    armed: bool,
}

impl SearchGuard {
    fn new(control: Arc<ProcessControl>) -> Self {
        Self {
            control,
            consumer: None,
            armed: true,
        }
    }

    fn set_consumer(&mut self, consumer: JoinHandle<()>) {
        self.consumer = Some(consumer);
    }

    async fn finish_consumer(&mut self) {
        if let Some(task) = self.consumer.take() {
            drop(task.await);
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for SearchGuard {
    fn drop(&mut self) {
        if let Some(task) = self.consumer.take() {
            task.abort();
        }
        if self.armed {
            self.control.kill_and_reap_background();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarrierOutcome {
    Ready,
    Cancelled,
}

impl UciEngineSession {
    /// Validates and runs one search request until `bestmove` arrives.
    pub(super) async fn run_search(
        &mut self,
        request: SearchRequest,
        cancel: Cancel,
        on_line: LineSink,
    ) -> Result<SearchEnd, EngineError> {
        let plan = plan_search(&self.description, &request)?;
        self.ensure_alive()?;
        let mut guard = SearchGuard::new(self.control.clone());
        if self.send_search_header(&plan, &cancel).await? == BarrierOutcome::Cancelled {
            guard.disarm();
            return Ok(SearchEnd {
                best_move: BestMove::None,
                ponder: None,
            });
        }
        self.send_position_and_go(&plan).await?;
        let feed = LineFeed::new();
        guard.set_consumer(spawn_line_consumer(feed.clone(), on_line));
        let outcome = self.read_search_loop(&plan.current, &feed, cancel).await;
        match outcome {
            Ok(end) => {
                feed.close();
                guard.finish_consumer().await;
                guard.disarm();
                Ok(end)
            }
            Err(error) => Err(error),
        }
    }

    async fn send_search_header(
        &mut self,
        plan: &SearchPlan,
        cancel: &Cancel,
    ) -> Result<BarrierOutcome, EngineError> {
        for command in &plan.options {
            self.write_checked(command).await?;
        }
        self.write_checked("isready").await?;
        let deadline = Deadline::after(self.timeouts.ready);
        match wait_ready(self, Some(cancel), deadline).await {
            Ok(()) => Ok(BarrierOutcome::Ready),
            Err(WaitFailure::Cancelled) => self.finish_cancelled_barrier().await,
            Err(failure) => Err(self.fail_wait(failure).await),
        }
    }

    async fn finish_cancelled_barrier(&mut self) -> Result<BarrierOutcome, EngineError> {
        let deadline = Deadline::after(self.timeouts.stop);
        match wait_ready(self, None, deadline).await {
            Ok(()) => Ok(BarrierOutcome::Cancelled),
            Err(_) => {
                self.terminate().await;
                Err(EngineError::Silent)
            }
        }
    }

    async fn send_position_and_go(&mut self, plan: &SearchPlan) -> Result<(), EngineError> {
        self.write_checked(&plan.position).await?;
        self.write_checked(&plan.go).await
    }

    async fn read_search_loop(
        &mut self,
        current: &Chess,
        feed: &LineFeed,
        cancel: Cancel,
    ) -> Result<SearchEnd, EngineError> {
        let cancelled = cancel.cancelled();
        tokio::pin!(cancelled);
        loop {
            tokio::select! {
                biased;
                () = &mut cancelled => return self.stop_search(current, feed).await,
                read = self.read_output_line() => {
                    match read {
                        Ok(LineRead::Line(line)) => {
                            if let Some(end) = handle_search_line(&line, current, feed) {
                                return Ok(end);
                            }
                        }
                        Ok(LineRead::TooLong) | Ok(LineRead::Eof) | Err(_) => {
                            return Err(self.fail_crash().await);
                        }
                    }
                }
            }
        }
    }

    async fn stop_search(
        &mut self,
        current: &Chess,
        feed: &LineFeed,
    ) -> Result<SearchEnd, EngineError> {
        if self.write_line("stop").await.is_err() {
            self.terminate().await;
            return Err(EngineError::Silent);
        }
        let deadline = Deadline::after(self.timeouts.stop);
        match self.read_until_bestmove(current, feed, deadline).await {
            Some(end) => Ok(end),
            None => {
                self.terminate().await;
                Err(EngineError::Silent)
            }
        }
    }

    async fn read_until_bestmove(
        &mut self,
        current: &Chess,
        feed: &LineFeed,
        deadline: Deadline,
    ) -> Option<SearchEnd> {
        loop {
            let line = self.next_line(deadline, None).await.ok()?;
            if let Some(end) = handle_search_line(&line, current, feed) {
                return Some(end);
            }
        }
    }
}

fn handle_search_line(line: &str, current: &Chess, feed: &LineFeed) -> Option<SearchEnd> {
    let (word, rest) = split_word(line.trim());
    match word {
        "info" => {
            if let Some(parsed) = parse_info_line(rest, current) {
                feed.push(parsed);
            }
            None
        }
        "bestmove" => Some(parse_bestmove(rest, current)),
        _ => None,
    }
}
