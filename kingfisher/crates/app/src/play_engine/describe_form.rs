//! Plain values of the editable setup form.

use super::describe_setup::ColourChoice;
use crate::run_engine::{EngineBinary, OptionValue};

/// Which of the two configured sides an edit means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideSlot {
    /// The first side.
    First,
    /// The second side.
    Second,
}

/// The kind of search strength edited for an engine side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrengthKind {
    /// Use the game clocks.
    TimeControl,
    /// Fixed search depth in plies.
    Depth,
    /// Fixed number of visited nodes.
    Nodes,
    /// Fixed time per move in milliseconds.
    MoveTime,
}

/// The clock choice edited for a side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockMode {
    /// The side never runs out of time.
    Unlimited,
    /// A base time and an increment.
    Timed,
}

/// The starting position choice edited in the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartKind {
    /// The standard starting position.
    Standard,
    /// A position typed as FEN.
    Fen,
    /// A start line from an opening book.
    OpeningBook,
}

/// Editable values of one side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideForm {
    /// Player name.
    pub name: String,
    /// Person or engine.
    pub player: PlayerForm,
    /// Clock of this side.
    pub clock: ClockForm,
}

impl Default for SideForm {
    fn default() -> Self {
        Self {
            name: "Player".into(),
            player: PlayerForm::Person,
            clock: super::edit_setup::default_timed_form(),
        }
    }
}

/// Person or engine of one side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerForm {
    /// A person moving on the board.
    Person,
    /// An installed engine with its strength setting.
    Engine {
        /// The chosen binary, or `None` when no engine is chosen.
        binary: Option<EngineBinary>,
        /// Preserved UCI options; not edited in the form.
        options: Vec<OptionValue>,
        /// How the engine decides to stop searching.
        strength: StrengthForm,
    },
}

/// Editable strength of an engine side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrengthForm {
    /// Search limit kind.
    pub kind: StrengthKind,
    /// Value text for depth, nodes or milliseconds.
    pub value: String,
}

impl Default for StrengthForm {
    fn default() -> Self {
        Self {
            kind: StrengthKind::Depth,
            value: "24".into(),
        }
    }
}

/// Editable clock of one side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClockForm {
    /// No clock.
    Unlimited,
    /// Timed clock with decimal seconds as text.
    Timed {
        /// Base time in seconds.
        initial_seconds: String,
        /// Increment in seconds.
        increment_seconds: String,
    },
}

/// Editable starting position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartForm {
    /// Standard position.
    Standard,
    /// FEN text.
    Fen(String),
    /// A line from the opening book.
    OpeningBook,
}

/// Editable opening book choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookForm {
    /// No opening book.
    Disabled,
    /// A book file with its ply limit.
    Enabled {
        /// Book path text.
        path: String,
        /// Maximum plies text.
        max_plies: String,
    },
}

/// Everything the setup form edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupForm {
    /// How colours are assigned.
    pub colours: ColourChoice,
    /// First side.
    pub first: SideForm,
    /// Second side.
    pub second: SideForm,
    /// Starting position.
    pub start: StartForm,
    /// Opening book.
    pub book: BookForm,
}

/// One change of a setup form field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupEdit {
    /// Choose how colours are assigned.
    SetColours(ColourChoice),
    /// Change a side's name.
    SetSideName(SideSlot, String),
    /// Make a side a person.
    UsePerson(SideSlot),
    /// Make a side an engine with the chosen binary.
    UseEngine {
        /// Which side changes.
        side: SideSlot,
        /// The engine binary, or `None` when none is installed.
        binary: Option<EngineBinary>,
    },
    /// Change how an engine side searches.
    SetStrengthKind(SideSlot, StrengthKind),
    /// Change the value text of an engine side.
    SetStrengthValue(SideSlot, String),
    /// Switch a side's clock on or off.
    SetClockMode(SideSlot, ClockMode),
    /// Change the base time text in seconds.
    SetClockInitial(SideSlot, String),
    /// Change the increment text in seconds.
    SetClockIncrement(SideSlot, String),
    /// Change the kind of starting position.
    SetStartKind(StartKind),
    /// Change the FEN text.
    SetFen(String),
    /// Switch the opening book on or off.
    SetBookEnabled(bool),
    /// Change the opening book path.
    SetBookPath(String),
    /// Change the maximum number of book plies.
    SetBookMaxPlies(String),
}
