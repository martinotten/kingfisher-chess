//! Observable game state, results, events and background replies.

use std::fmt;
use std::path::PathBuf;

use shakmaty::{Color, Move};
use thiserror::Error;

use crate::run_engine::{EngineError, SearchEnd};

use super::error::BookError;

/// Identifies one engine search so late replies are refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SearchToken(u64);

impl SearchToken {
    pub(super) const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The numeric value, mainly for display and tests.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for SearchToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// The phase of a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameState {
    /// The game was configured but its clock has not started.
    SettingUp,
    /// A person is to move.
    WhoseTurn(Color),
    /// An engine is to move; a failure pauses the game in this phase.
    EngineThinking {
        /// The engine side that is to move.
        side: Color,
        /// Set when the engine failed and the user must restart or end.
        paused: Option<EngineFailure>,
    },
    /// The game ended with a result and its reason.
    Over(GameResult),
}

/// Why a side won.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinReason {
    /// The opponent was checkmated.
    Checkmate,
    /// The opponent's flag fell and this side can still mate.
    Timeout,
    /// The opponent resigned.
    Resignation,
    /// The opponent's engine crashed, stayed silent or could not be started.
    Abandonment,
    /// The opponent's engine gave no move or an illegal move and the user ended the game.
    IllegalMove,
}

/// Why a game was drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawReason {
    /// The side to move has no legal move and is not in check.
    Stalemate,
    /// Neither side can still checkmate with any sequence of legal moves.
    InsufficientMaterial,
    /// The side to move claimed a threefold repetition.
    ThreefoldRepetition,
    /// The same position occurred five times.
    FivefoldRepetition,
    /// The side to move claimed fifty moves without a capture or pawn move.
    FiftyMoveRule,
    /// Seventy-five moves passed without a capture or pawn move.
    SeventyFiveMoveRule,
    /// Both sides agreed to a draw.
    Agreement,
    /// A flag fell but the opponent cannot still checkmate.
    TimeoutCannotMate,
}

/// The result of a finished game, including its reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameResult {
    /// White won for the given reason.
    WhiteWins(WinReason),
    /// Black won for the given reason.
    BlackWins(WinReason),
    /// The game was drawn for the given reason.
    Draw(DrawReason),
    /// The game was aborted before a result was decided.
    Aborted,
}

/// A compact, clonable description of a book failure during play.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum BookFault {
    /// The book file is missing.
    #[error("opening book is missing: {}", .0.display())]
    Missing(PathBuf),
    /// The book has no entries.
    #[error("opening book is empty: {}", .0.display())]
    Empty(PathBuf),
    /// A book entry is malformed.
    #[error("opening book {} entry {entry} is broken", .path.display())]
    Broken {
        /// The book path.
        path: PathBuf,
        /// One-based entry number.
        entry: usize,
    },
    /// A book entry is not a legal move.
    #[error("opening book {} entry {entry} is not a legal move", .path.display())]
    IllegalMove {
        /// The book path.
        path: PathBuf,
        /// One-based entry number.
        entry: usize,
    },
    /// The book could not be read for another reason.
    #[error("opening book {} is unreadable", .0.display())]
    Unreadable(PathBuf),
}

impl From<BookError> for BookFault {
    fn from(error: BookError) -> Self {
        match error {
            BookError::NotFound(path) => Self::Missing(path),
            BookError::Empty(path) => Self::Empty(path),
            BookError::BrokenEntry { path, entry, .. } => Self::Broken { path, entry },
            BookError::IllegalMove { path, entry } => Self::IllegalMove { path, entry },
            BookError::PolyglotSize { path, .. }
            | BookError::NotPolyglot(path)
            | BookError::NoStartPosition(path) => Self::Broken { path, entry: 0 },
            BookError::Io { path, .. }
            | BookError::IsDirectory(path)
            | BookError::NotAFile(path)
            | BookError::PermissionDenied(path)
            | BookError::NotUtf8(path)
            | BookError::UnsupportedFormat(path) => Self::Unreadable(path),
        }
    }
}

/// Why an engine could not provide a move.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum EngineFailure {
    /// The engine reported that the side to move has no move.
    #[error("the engine reported no move")]
    NoMove,
    /// The engine returned a move token that is not legal, with the exact text.
    #[error("the engine returned an illegal move: {text}")]
    IllegalMove {
        /// The token exactly as the engine printed it.
        text: String,
    },
    /// The engine process crashed, stayed silent or rejected an option.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// The opening book for the engine failed during play.
    #[error(transparent)]
    Book(#[from] BookFault),
    /// No engine process is available for the side to move.
    #[error("the engine is not running")]
    Unavailable,
}

/// What the user decided after an engine failure paused the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineFailureChoice {
    /// Start the engine again and search the current position.
    Restart,
    /// End the game with the opponent winning.
    End,
}

/// How many plies a takeback removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takeback {
    /// One move on one board; against an engine back to the person's turn.
    Last,
    /// Leave exactly this many plies, including opening book prefix moves.
    ToPly(usize),
}

/// One observable change of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameEvent {
    /// A move was played and recorded.
    MovePlayed {
        /// The side that moved.
        side: Color,
        /// The move in shakmaty form.
        mv: Move,
        /// The move in standard algebraic notation.
        san: String,
    },
    /// A queued premove was not legal after the opponent's move.
    PremoveRejected {
        /// The discarded premove.
        premove: shakmaty::uci::UciMove,
    },
    /// Moves were taken back.
    MoveTakenBack {
        /// How many plies were removed.
        plies_removed: usize,
    },
    /// A side offered a draw.
    DrawOffered {
        /// The side that offered.
        by: Color,
    },
    /// An engine failed and the game paused for a decision.
    EngineFailed {
        /// The side whose engine failed.
        side: Color,
        /// The failure.
        failure: EngineFailure,
    },
    /// A failed engine was restarted.
    EngineRestarted {
        /// The side whose engine restarted.
        side: Color,
    },
    /// The game reached its result.
    GameOver {
        /// The result and its reason.
        result: GameResult,
    },
}

/// All changes produced by one input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameUpdate {
    /// The events in the order they happened.
    pub events: Vec<GameEvent>,
}

impl GameUpdate {
    /// Builds an update from the events that happened.
    pub fn from_events(events: Vec<GameEvent>) -> Self {
        Self { events }
    }

    pub(super) fn with(events: Vec<GameEvent>) -> Self {
        Self { events }
    }

    pub(super) fn extend(&mut self, other: Self) {
        self.events.extend(other.events);
    }
}

/// One move with its Polyglot weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookMove {
    /// The legal move.
    pub mv: Move,
    /// The weight from the book record.
    pub weight: u16,
}

/// The result of a blocking Polyglot lookup.
#[derive(Debug)]
pub struct BookReply {
    /// The search token the lookup was for.
    pub token: SearchToken,
    /// The legal weighted moves, or why the lookup failed.
    pub result: Result<Vec<BookMove>, BookError>,
}

/// The result of an engine search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineReply {
    /// The engine side that searched.
    pub side: Color,
    /// The search token the search was for.
    pub token: SearchToken,
    /// The search end or failure.
    pub result: Result<SearchEnd, EngineError>,
}

/// Work finished by a background job.
#[derive(Debug)]
pub enum BackgroundEvent {
    /// A Polyglot lookup finished.
    Book(BookReply),
    /// An engine search finished.
    Engine(EngineReply),
}
