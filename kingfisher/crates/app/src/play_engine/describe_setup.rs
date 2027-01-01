//! Setup values for a new game: sides, colours, start position and book.

use std::path::{Path, PathBuf};

use super::error::{SetupError, SetupField};
use super::run_clock::{Millis, TimeControl};
use serde::{Deserialize, Serialize};

/// How the two configured sides are assigned to White and Black.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColourChoice {
    /// The first side plays White.
    #[default]
    FirstWhite,
    /// The first side plays Black.
    FirstBlack,
    /// The passed-in randomness chooses who plays White.
    Random,
}

/// Everything needed to start one game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSetup {
    /// The first configured side; its colour follows [`ColourChoice`].
    pub first: SideSetup,
    /// The second configured side.
    pub second: SideSetup,
    /// How the sides get their colours.
    pub colours: ColourChoice,
    /// Where the game starts and which moves were already played.
    pub start: StartChoice,
    /// The optional opening book.
    pub book: Option<BookSetup>,
    /// The date written into the PGN Date tag, exactly as passed in.
    pub date: String,
    /// Whether the board turns to the side to move when two people play.
    pub turns_board: bool,
}

impl GameSetup {
    /// Checks every field before a game starts.
    ///
    /// # Errors
    ///
    /// Returns a [`SetupError`] naming the first field that is invalid.
    pub fn validate(&self) -> Result<(), SetupError> {
        crate::play_engine::validate_setup::validate_setup(self)
    }

    /// Checks only one field of the setup.
    ///
    /// # Errors
    ///
    /// Returns the [`SetupError`] for `field`, without looking at other fields.
    pub fn validate_field(&self, field: SetupField) -> Result<(), SetupError> {
        crate::play_engine::validate_setup::validate_setup_field(self, field)
    }
}

/// One side of a game: its name, who moves, and its clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideSetup {
    /// The name shown in the White or Black tag.
    pub name: String,
    /// A person or an engine.
    pub player: SidePlayer,
    /// The clock of this side, including its increment.
    pub clock: TimeControl,
}

/// Who plays a side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidePlayer {
    /// A person moving on the board.
    Person,
    /// An engine with its binary, options and search strength.
    Engine(EnginePlayer),
}

/// The configuration of an engine side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnginePlayer {
    /// The engine binary and its arguments.
    pub binary: crate::run_engine::EngineBinary,
    /// UCI options set before the game starts.
    pub options: Vec<crate::run_engine::OptionValue>,
    /// How long or how deeply the engine searches each move.
    pub strength: Strength,
}

/// How an engine decides to stop searching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    /// Use the clocks of the game.
    TimeControl,
    /// Search to a fixed depth in plies.
    Depth(u32),
    /// Search until a fixed number of nodes was visited.
    Nodes(u64),
    /// Search for at most this much time per move.
    MoveTime(Millis),
}

/// Where a game starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum StartChoice {
    /// The standard starting position.
    #[default]
    Standard,
    /// A FEN passed by the user.
    Fen(String),
    /// A Chess960 position numbered from 0 to 959.
    Chess960(u16),
    /// A line selected from the configured PGN or EPD opening book.
    OpeningBook,
}

/// An opening book file and the longest prefix of moves it may play.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookSetup {
    /// The path of the book file.
    pub path: PathBuf,
    /// The maximum number of plies a Polyglot book may play.
    pub max_plies: u32,
}

impl BookSetup {
    /// The format selected by the file extension.
    pub fn format(&self) -> Option<BookFormat> {
        BookFormat::from_path(&self.path)
    }
}

/// The three supported opening book formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookFormat {
    /// A Polyglot binary book, read with binary search.
    Polyglot,
    /// A PGN collection of opening lines.
    Pgn,
    /// An EPD list of starting positions.
    Epd,
}

impl BookFormat {
    /// Detects the format from a file extension.
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "bin" => Some(Self::Polyglot),
            "pgn" => Some(Self::Pgn),
            "epd" => Some(Self::Epd),
            _ => None,
        }
    }
}
