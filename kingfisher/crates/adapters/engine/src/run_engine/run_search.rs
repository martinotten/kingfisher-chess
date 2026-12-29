//! Runs one search: options, barrier, position, go, lines and bestmove.

use std::sync::Arc;

use kingfisher_app::run_engine::{EngineError, LineSink, SearchEnd, SearchRequest};
use kingfisher_app::run_jobs::Cancel;
use shakmaty::Chess;
use tokio::task::JoinHandle;
use tokio::time::timeout_at;

use super::encode_command::{SearchPlan, plan_search};
use super::parse_bestmove::{parse_bestmove, split_word};
use super::parse_info::parse_info_line;
use super::publish_lines::{LineFeed, spawn_line_consumer};
use super::read_output::LineRead;
use super::run_session::UciEngineSession;
use super::spawn_engine::{Deadline, ProcessControl};
use super::wait_ready::wait_ready;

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
        self.send_search_header(&plan).await?;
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

    async fn send_search_header(&mut self, plan: &SearchPlan) -> Result<(), EngineError> {
        for command in &plan.options {
            self.write_or_crash(command).await?;
        }
        self.write_or_crash("isready").await?;
        let deadline = Deadline::after(self.timeouts.handshake);
        match wait_ready(self, None, deadline).await {
            Ok(()) => Ok(()),
            Err(failure) => Err(self.fail_wait(failure).await),
        }
    }

    async fn send_position_and_go(&mut self, plan: &SearchPlan) -> Result<(), EngineError> {
        self.write_or_crash(&plan.position).await?;
        self.write_or_crash(&plan.go).await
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
            if deadline.expired() {
                return None;
            }
            let read = match timeout_at(deadline.at(), self.read_output_line()).await {
                Err(_) => return None,
                Ok(Ok(read)) => read,
                Ok(Err(_)) => return None,
            };
            let line = match read {
                LineRead::Line(line) => line,
                LineRead::TooLong | LineRead::Eof => return None,
            };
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
