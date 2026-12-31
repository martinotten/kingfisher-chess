//! Typed failures of game setup, opening books and game operations.

use std::io;
use std::path::PathBuf;

use super::run_clock::ClockError;
use kingfisher_domain::edit_tree::EditError;
use kingfisher_domain::game_tree::TreeError;
use shakmaty::Color;
use thiserror::Error;

use crate::run_engine::EngineError;

use super::describe_game::SearchToken;

/// The setup field a [`SetupError`] refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupField {
    /// The first side's name, player or strength.
    FirstPlayer,
    /// The second side's name, player or strength.
    SecondPlayer,
    /// The clock of the first side.
    FirstClock,
    /// The clock of the second side.
    SecondClock,
    /// The start position choice.
    StartPosition,
    /// The opening book or its ply limit.
    OpeningBook,
    /// The PGN date.
    Date,
}

impl std::fmt::Display for SetupField {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::FirstPlayer => "first player",
            Self::SecondPlayer => "second player",
            Self::FirstClock => "first clock",
            Self::SecondClock => "second clock",
            Self::StartPosition => "start position",
            Self::OpeningBook => "opening book",
            Self::Date => "date",
        };
        formatter.write_str(text)
    }
}

/// What is wrong with one setup field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum SetupProblem {
    /// The chosen engine binary is no longer in the installed list.
    #[error("the engine is not installed any more")]
    EngineNotInstalled,
    /// A player name is longer than 256 characters.
    #[error("the name is longer than 256 characters")]
    NameTooLong,
    /// A text field contains a control character.
    #[error("the text contains a control character")]
    ControlCharacter,
    /// The engine binary path is empty.
    #[error("the engine path is empty")]
    EmptyEnginePath,
    /// An engine option name or value contains a line break.
    #[error("an engine option contains a line break")]
    InvalidOption,
    /// A fixed depth, node count or move time is zero.
    #[error("the engine strength must be positive")]
    ZeroStrength,
    /// A form field is not a whole or decimal number.
    #[error("the value is not a number")]
    NotANumber,
    /// A form field is too large for its unit.
    #[error("the number is too large")]
    NumberTooLarge,
    /// A clock cannot be used by the clock rules.
    #[error("the clock is invalid: {0}")]
    InvalidClock(ClockError),
    /// A FEN string cannot be played.
    #[error("the FEN is not a playable position")]
    InvalidFen,
    /// A Chess960 number is outside 0 to 959.
    #[error("a Chess960 number must be between 0 and 959")]
    Chess960OutOfRange,
    /// The date is empty.
    #[error("the date is empty")]
    EmptyDate,
    /// The opening book path is empty.
    #[error("the opening book path is empty")]
    EmptyBookPath,
    /// The opening book extension is not `.bin`, `.pgn` or `.epd`.
    #[error("the opening book format is not supported")]
    UnsupportedBookFormat,
    /// `max_plies` is zero.
    #[error("the opening book must allow at least one ply")]
    ZeroMaxPlies,
    /// `StartChoice::OpeningBook` needs a book.
    #[error("starting from a book requires an opening book")]
    MissingOpeningBook,
    /// A Polyglot book has no starting line.
    #[error("a Polyglot book cannot choose a start position")]
    BookDoesNotDefineStart,
    /// A PGN or EPD book is only used to choose the start position.
    #[error("a PGN or EPD book can only be used with StartChoice::OpeningBook")]
    BookIsStartOnly,
    /// An engine strength of `TimeControl` needs clocks on both sides.
    #[error("time-control strength needs a clock on both sides")]
    ClockRequiredForTimeControl,
}

/// A setup error that names the wrong field.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{field}: {problem}")]
pub struct SetupError {
    /// Which field is wrong.
    pub field: SetupField,
    /// What is wrong with it.
    pub problem: SetupProblem,
}

impl SetupError {
    pub(super) fn new(field: SetupField, problem: SetupProblem) -> Self {
        Self { field, problem }
    }
}

impl From<TreeError> for SetupError {
    fn from(_: TreeError) -> Self {
        Self::new(SetupField::StartPosition, SetupProblem::InvalidFen)
    }
}

/// Why one entry of an opening book is broken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum BookEntryProblem {
    /// A FEN or EPD line is not a playable position.
    #[error("the entry is not a playable position")]
    InvalidFen,
    /// A PGN game could not be understood or used.
    #[error("the PGN game is not usable")]
    InvalidGame,
    /// A PGN game has no moves.
    #[error("the PGN game has no moves")]
    EmptyGame,
    /// A book entry has a non-move step.
    #[error("the entry is not a move")]
    NonMoveStep,
    /// A Polyglot record has invalid move bits.
    #[error("the Polyglot record is malformed")]
    InvalidRecord,
    /// A Polyglot record promotes to an unknown piece.
    #[error("the Polyglot promotion is invalid")]
    InvalidPromotion,
}

/// A failure while reading or selecting from an opening book.
#[derive(Debug, Error)]
pub enum BookError {
    /// The book file does not exist.
    #[error("opening book not found: {}", .0.display())]
    NotFound(PathBuf),
    /// The book path is a directory.
    #[error("opening book path is a directory: {}", .0.display())]
    IsDirectory(PathBuf),
    /// The book path is not a regular file.
    #[error("opening book path is not a regular file: {}", .0.display())]
    NotAFile(PathBuf),
    /// Permission to read the book was denied.
    #[error("permission denied: {}", .0.display())]
    PermissionDenied(PathBuf),
    /// Another file system failure.
    #[error("could not read opening book {}: {source}", .path.display())]
    Io {
        /// The path that failed.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: io::Error,
    },
    /// A text book is not valid UTF-8.
    #[error("opening book is not UTF-8 text: {}", .0.display())]
    NotUtf8(PathBuf),
    /// The file extension is not a supported book format.
    #[error("unsupported opening book format: {}", .0.display())]
    UnsupportedFormat(PathBuf),
    /// A text book has no entries.
    #[error("opening book is empty: {}", .0.display())]
    Empty(PathBuf),
    /// A Polyglot book size is not a multiple of the 16-byte record.
    #[error("Polyglot book {} has {size} bytes, not a multiple of 16", .path.display())]
    PolyglotSize {
        /// The book path.
        path: PathBuf,
        /// The file size in bytes.
        size: u64,
    },
    /// One entry could not be parsed or decoded.
    #[error("opening book {} entry {entry} is broken: {problem}", .path.display())]
    BrokenEntry {
        /// The book path.
        path: PathBuf,
        /// One-based entry number: line, game or record.
        entry: usize,
        /// What is wrong with the entry.
        problem: BookEntryProblem,
    },
    /// A book move is not legal in the book position.
    #[error("opening book {} entry {entry} is not a legal move", .path.display())]
    IllegalMove {
        /// The book path.
        path: PathBuf,
        /// One-based entry number.
        entry: usize,
    },
    /// A PGN or EPD book was asked for a mid-game Polyglot move.
    #[error("opening book {} is not a Polyglot book", .0.display())]
    NotPolyglot(PathBuf),
    /// A Polyglot book was asked to choose a start position.
    #[error("opening book {} cannot choose a start position", .0.display())]
    NoStartPosition(PathBuf),
}

/// Why a game operation was refused.
#[derive(Debug, Error)]
pub enum PlayError {
    /// The setup was invalid.
    #[error(transparent)]
    Setup(#[from] SetupError),
    /// The opening book could not be used.
    #[error(transparent)]
    Book(#[from] BookError),
    /// An engine failed while starting the game.
    #[error("{side:?} engine failed to start: {source}")]
    EngineStart {
        /// The side whose engine failed.
        side: Color,
        /// The engine failure.
        #[source]
        source: EngineError,
    },
    /// Starting the game was cancelled before it began.
    #[error("starting the game was cancelled")]
    StartCancelled,
    /// Starting the game failed unexpectedly.
    #[error("the game could not be started")]
    StartFailed,
    /// The game is still setting up.
    #[error("the game has not started yet")]
    NotStarted,
    /// The game was already started.
    #[error("the game has already started")]
    AlreadyStarted,
    /// The game is already over.
    #[error("the game is already over")]
    GameOver,
    /// A person tried to move on the engine's turn.
    #[error("it is not a person's turn")]
    NotPlayersTurn,
    /// The engine is not the side to move.
    #[error("it is not the engine's turn")]
    NotEngineTurn,
    /// The game is paused after an engine failure.
    #[error("the game is paused while the engine failure is resolved")]
    EnginePaused,
    /// The move is not legal in the current position.
    #[error("the move is not legal")]
    IllegalMove,
    /// A premove is not a normal move.
    #[error("the premove is not a normal move")]
    InvalidPremove,
    /// A premove needs a person waiting for an engine's move.
    #[error("a premove is only for a person waiting for an engine move")]
    PremoveNotAllowed,
    /// A draw offer needs two people at the board.
    #[error("an engine cannot answer a draw offer")]
    DrawOfferNotAllowed,
    /// No premove is queued.
    #[error("there is no premove")]
    NoPremove,
    /// There are no moves to take back.
    #[error("there is nothing to take back")]
    NothingToTakeBack,
    /// A takeback target is outside the move history.
    #[error("cannot take back to ply {target}; the game has {moves} plies and starts at {minimum}")]
    TakebackOutOfRange {
        /// Requested remaining plies.
        target: usize,
        /// Current move count.
        moves: usize,
        /// First takebackable ply, including book prefix moves.
        minimum: usize,
    },
    /// A draw claim came from a side that is not to move.
    #[error("{side:?} is not the side to move")]
    NotSideToMove {
        /// The side that tried to claim.
        side: Color,
    },
    /// No repetition or fifty-move claim is available.
    #[error("no draw can be claimed in this position")]
    DrawNotClaimable,
    /// A draw offer is already pending.
    #[error("a draw offer is already pending")]
    DrawOfferPending,
    /// There is no draw offer from the other side to accept.
    #[error("there is no draw offer to accept")]
    NoDrawOffer,
    /// A side tried to accept its own draw offer.
    #[error("a player cannot accept their own draw offer")]
    CannotAcceptOwnDrawOffer,
    /// The game is not paused by an engine failure.
    #[error("no engine failure needs a decision")]
    NoEngineFailure,
    /// A background reply belongs to an older search.
    #[error("the reply belongs to an older search: {token}")]
    StaleBackground {
        /// The stale token.
        token: SearchToken,
    },
    /// The move history could not be rebuilt.
    #[error("the game history is inconsistent")]
    History,
    /// A clock operation was rejected by the clock.
    #[error(transparent)]
    Clock(#[from] ClockError),
    /// A tree edit failed.
    #[error(transparent)]
    Edit(#[from] EditError),
}
