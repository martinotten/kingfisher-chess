//! Routing core effects to book jobs and engine workers, and applying replies.

use std::collections::VecDeque;
use std::sync::Arc;

use kingfisher_domain::run_clock::Timestamp;
use shakmaty::Color;

use crate::run_engine::SearchEnd;
use crate::run_jobs::Cancel;

use super::choose_book_move::{polyglot_book_moves, select_weighted};
use super::describe_game::{
    BackgroundEvent, BookFault, BookReply, EngineFailure, EngineReply, GameState, GameUpdate,
    SearchToken,
};
use super::error::PlayError;
use super::play_game::{PendingBook, PlayGame};
use super::run_engine_worker::EngineWorker;
use super::run_game::{BookQuery, CoreResult, Effect, StartSearch};

impl PlayGame {
    pub(super) fn process_core_result(
        &mut self,
        result: CoreResult,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        let CoreResult { events, effects } = result;
        let mut queue: VecDeque<Effect> = effects.into_iter().collect();
        let mut update = GameUpdate::with(events);
        while let Some(effect) = queue.pop_front() {
            self.handle_effect(effect, now, &mut update)?;
        }
        Ok(update)
    }

    fn handle_effect(
        &mut self,
        effect: Effect,
        now: Timestamp,
        update: &mut GameUpdate,
    ) -> Result<(), PlayError> {
        match effect {
            Effect::CancelSearch { token } => {
                self.cancel_search(token);
            }
            Effect::StartSearch(start) => {
                let failed = self.dispatch_start_search(*start, now)?;
                if let Some(failed) = failed {
                    update.extend(self.process_core_result(failed, now)?);
                }
            }
        }
        Ok(())
    }

    fn dispatch_start_search(
        &mut self,
        mut start: StartSearch,
        now: Timestamp,
    ) -> Result<Option<CoreResult>, PlayError> {
        match start.book.take() {
            Some(query) => {
                self.start_book_query(start, query);
                Ok(None)
            }
            None => Ok(self.send_engine(start, now)),
        }
    }

    fn start_book_query(&mut self, start: StartSearch, query: BookQuery) {
        let books = Arc::clone(&self.books);
        let path = query.book.path;
        let position = query.position;
        let runtime = self.runtime.clone();
        let token = start.token;
        let updates = self
            .book_slot
            .start_blocking(&runtime, move |cancel, reporter| {
                let result = polyglot_book_moves(&path, &position, &*books);
                if !cancel.is_cancelled() {
                    reporter.report(BookReply { token, result });
                }
            });
        self.book_updates = Some(updates);
        self.book_pending = Some(PendingBook {
            token,
            side: start.side,
            request: start.request,
        });
    }

    fn cancel_search(&mut self, token: SearchToken) {
        let matches_active = self
            .active_cancel
            .as_ref()
            .is_some_and(|(active, _)| *active == token);
        if matches_active && let Some((_, cancel)) = self.active_cancel.take() {
            cancel.cancel();
        }
        let matches_book = self
            .book_pending
            .as_ref()
            .is_some_and(|pending| pending.token == token);
        if matches_book {
            self.book_slot.cancel();
            self.book_updates = None;
            self.book_pending = None;
        }
    }

    fn send_engine(&mut self, start: StartSearch, now: Timestamp) -> Option<CoreResult> {
        let cancel = Cancel::new();
        let worker = match start.side {
            Color::White => self.white_worker.as_ref(),
            Color::Black => self.black_worker.as_ref(),
        };
        let sent =
            worker.is_some_and(|worker| worker.search(start.token, start.request, cancel.clone()));
        if sent {
            self.active_cancel = Some((start.token, cancel));
            return None;
        }
        Some(
            self.core
                .fail_engine(start.side, EngineFailure::Unavailable, now),
        )
    }

    pub(super) async fn next_background_impl(&mut self) -> Option<BackgroundEvent> {
        let active = matches!(
            self.core.state(),
            GameState::EngineThinking { paused: None, .. }
        );
        if !active && self.book_updates.is_none() {
            return None;
        }
        let Self {
            book_updates,
            white_worker,
            black_worker,
            ..
        } = self;
        tokio::select! {
            reply = next_book(book_updates) => Some(BackgroundEvent::Book(reply)),
            reply = next_worker(white_worker) => Some(BackgroundEvent::Engine(reply)),
            reply = next_worker(black_worker) => Some(BackgroundEvent::Engine(reply)),
        }
    }

    pub(super) fn apply_background_impl(
        &mut self,
        event: BackgroundEvent,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        match event {
            BackgroundEvent::Book(reply) => self.apply_book_reply(reply, now),
            BackgroundEvent::Engine(reply) => self.apply_engine_reply(reply, now),
        }
    }

    fn apply_book_reply(
        &mut self,
        reply: BookReply,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        self.book_updates = None;
        let Some(pending) = self
            .book_pending
            .take()
            .filter(|pending| pending.token == reply.token)
        else {
            return Err(PlayError::StaleBackground { token: reply.token });
        };
        match reply.result {
            Err(error) => {
                let fault = BookFault::from(error);
                let result = self.core.fail_engine_book(reply.token, fault, now)?;
                self.process_core_result(result, now)
            }
            Ok(moves) if moves.is_empty() => {
                let start = StartSearch {
                    token: pending.token,
                    side: pending.side,
                    request: pending.request,
                    book: None,
                };
                match self.send_engine(start, now) {
                    Some(result) => self.process_core_result(result, now),
                    None => Ok(GameUpdate::default()),
                }
            }
            Ok(moves) => self.apply_book_move(&pending, &moves, now),
        }
    }

    fn apply_book_move(
        &mut self,
        pending: &PendingBook,
        moves: &[super::describe_game::BookMove],
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        let Some(mv) = select_weighted(moves, &mut self.random) else {
            return Err(PlayError::History);
        };
        self.apply_engine_reply(
            EngineReply {
                side: pending.side,
                token: pending.token,
                result: Ok(SearchEnd {
                    best_move: Some(mv),
                    ponder: None,
                }),
            },
            now,
        )
    }

    fn apply_engine_reply(
        &mut self,
        reply: EngineReply,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        if self
            .active_cancel
            .as_ref()
            .is_some_and(|(active, _)| *active == reply.token)
        {
            self.active_cancel = None;
        }
        let result = self.core.engine_reply(reply, now)?;
        self.process_core_result(result, now)
    }
}

async fn next_book(updates: &mut Option<crate::run_jobs::Updates<BookReply>>) -> BookReply {
    match updates {
        Some(updates) => match updates.next().await {
            Some(reply) => reply,
            None => std::future::pending().await,
        },
        None => std::future::pending().await,
    }
}

async fn next_worker(worker: &mut Option<EngineWorker>) -> EngineReply {
    match worker {
        Some(worker) => match worker.updates.next().await {
            Some(reply) => reply,
            None => std::future::pending().await,
        },
        None => std::future::pending().await,
    }
}
