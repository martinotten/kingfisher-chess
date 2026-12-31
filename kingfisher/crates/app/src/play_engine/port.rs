//! Ports and the running-game contract of the play engine flow.

use std::path::Path;

use futures_util::future::BoxFuture;
use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::game_tree::GameTree;
use shakmaty::Move;
use shakmaty::uci::UciMove;

use super::collect_events::GameEvents;
use super::describe_game::{BackgroundEvent, EngineFailureChoice, GameState, GameUpdate, Takeback};
use super::describe_setup::GameSetup;
use super::describe_snapshot::{GameContent, GameSnapshot};
use super::error::{BookError, PlayError};
use super::play_game::PlayGame;
use super::run_clock::Timestamp;

/// Reads opening book files requested by a play session.
pub trait OpeningBookFiles: Send + Sync {
    /// Reads a PGN or EPD book as text.
    ///
    /// # Errors
    ///
    /// Returns a typed book error when the file cannot be read.
    fn read_text(&self, path: &Path) -> Result<String, BookError>;

    /// Returns the length of a Polyglot book in bytes.
    ///
    /// # Errors
    ///
    /// Returns a typed book error when the file cannot be read.
    fn polyglot_len(&self, path: &Path) -> Result<u64, BookError>;

    /// Reads a slice of a Polyglot book.
    ///
    /// # Errors
    ///
    /// Returns a typed book error when the slice cannot be read.
    fn read_polyglot_chunk(
        &self,
        path: &Path,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, BookError>;
}

/// One running game driven by a play tab.
pub trait PlaySession: Send {
    /// Static content of the current game.
    fn content(&self) -> GameContent;

    /// Content revision of the game tree.
    fn revision(&self) -> Revision;

    /// The current phase of the game.
    fn state(&self) -> &GameState;

    /// The current game as an editable tree.
    fn tree(&self) -> GameTree;

    /// Describes the current game with cached static content.
    fn snapshot_with(&self, now: Timestamp, flipped: bool, content: &GameContent) -> GameSnapshot;

    /// Starts the clock at `now` before the first turn.
    fn begin(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Plays a person's move at `now`.
    fn make_move(&mut self, mv: Move, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Queues a premove for the side not to move.
    fn set_premove(&mut self, premove: UciMove) -> Result<GameUpdate, PlayError>;

    /// Removes the queued premove.
    fn cancel_premove(&mut self) -> Result<GameUpdate, PlayError>;

    /// Takes moves back and restores clocks to before the removed moves.
    fn take_back(&mut self, amount: Takeback, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Resigns for the side that would resign from the board.
    fn resign_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Aborts the game before a result is decided.
    fn abort(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Offers a draw for the side to move.
    fn offer_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Accepts the pending draw offer for the other side.
    fn accept_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Claims a threefold repetition or fifty-move draw.
    fn claim_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Restarts or ends after an engine failure.
    fn resolve_engine_failure(
        &mut self,
        choice: EngineFailureChoice,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError>;

    /// Lets the clock reach `now`.
    fn tick(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError>;

    /// Applies a background reply with the timestamp it arrived at.
    fn apply_background(
        &mut self,
        event: BackgroundEvent,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError>;

    /// The setup for a rematch with the passed-in date.
    fn rematch_setup(&self, date: String) -> GameSetup;

    /// Stops every process and resolves when all have exited.
    fn close(self: Box<Self>) -> BoxFuture<'static, ()>;
}

/// Background replies of one running game.
pub trait PlayEventStream: Send {
    /// Waits for the next background reply or the end of the stream.
    fn next_event(&mut self) -> BoxFuture<'_, Option<BackgroundEvent>>;
}

impl PlaySession for PlayGame {
    fn content(&self) -> GameContent {
        PlayGame::content(self)
    }

    fn revision(&self) -> Revision {
        PlayGame::revision(self)
    }

    fn state(&self) -> &GameState {
        PlayGame::state(self)
    }

    fn tree(&self) -> GameTree {
        PlayGame::tree(self)
    }

    fn snapshot_with(&self, now: Timestamp, flipped: bool, content: &GameContent) -> GameSnapshot {
        PlayGame::snapshot_with(self, now, flipped, content)
    }

    fn begin(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::begin(self, now)
    }

    fn make_move(&mut self, mv: Move, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::make_move(self, mv, now)
    }

    fn set_premove(&mut self, premove: UciMove) -> Result<GameUpdate, PlayError> {
        PlayGame::set_premove(self, premove)
    }

    fn cancel_premove(&mut self) -> Result<GameUpdate, PlayError> {
        PlayGame::cancel_premove(self)
    }

    fn take_back(&mut self, amount: Takeback, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::take_back(self, amount, now)
    }

    fn resign_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::resign_now(self, now)
    }

    fn abort(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::abort(self, now)
    }

    fn offer_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::offer_draw_now(self, now)
    }

    fn accept_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::accept_draw_now(self, now)
    }

    fn claim_draw_now(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::claim_draw_now(self, now)
    }

    fn resolve_engine_failure(
        &mut self,
        choice: EngineFailureChoice,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        PlayGame::resolve_engine_failure(self, choice, now)
    }

    fn tick(&mut self, now: Timestamp) -> Result<GameUpdate, PlayError> {
        PlayGame::tick(self, now)
    }

    fn apply_background(
        &mut self,
        event: BackgroundEvent,
        now: Timestamp,
    ) -> Result<GameUpdate, PlayError> {
        PlayGame::apply_background(self, event, now)
    }

    fn rematch_setup(&self, date: String) -> GameSetup {
        PlayGame::rematch_setup(self, date)
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin((*self).close())
    }
}

impl PlayEventStream for GameEvents {
    fn next_event(&mut self) -> BoxFuture<'_, Option<BackgroundEvent>> {
        Box::pin(GameEvents::next(self))
    }
}

impl PlayEventStream for Box<dyn PlayEventStream> {
    fn next_event(&mut self) -> BoxFuture<'_, Option<BackgroundEvent>> {
        (**self).next_event()
    }
}
