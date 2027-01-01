//! Plain values of the editable setup form.

use super::describe_setup::ColourChoice;
use super::edit_setup::default_timed_form;
use crate::run_engine::{EngineBinary, OptionValue};
use kingfisher_domain::name_opening::OpeningSuggestion;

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
    /// Fixed time per move in seconds.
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

/// One of the common clock presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockPreset {
    /// 1 minute, no increment.
    OneZero,
    /// 3 minutes, 2 seconds increment.
    ThreeTwo,
    /// 5 minutes, no increment.
    FiveZero,
    /// 10 minutes, 5 seconds increment.
    TenFive,
    /// 15 minutes, 10 seconds increment.
    FifteenTen,
}

impl ClockPreset {
    /// Base time in whole minutes.
    pub const fn minutes(self) -> u64 {
        match self {
            Self::OneZero => 1,
            Self::ThreeTwo => 3,
            Self::FiveZero => 5,
            Self::TenFive => 10,
            Self::FifteenTen => 15,
        }
    }

    /// Increment in whole seconds.
    pub const fn increment_seconds(self) -> u64 {
        match self {
            Self::OneZero | Self::FiveZero => 0,
            Self::ThreeTwo => 2,
            Self::TenFive => 5,
            Self::FifteenTen => 10,
        }
    }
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
    /// Player name; empty names are allowed.
    pub name: String,
    /// Person or engine.
    pub player: PlayerForm,
    /// Clock of this side.
    pub clock: ClockForm,
}

impl Default for SideForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            player: PlayerForm::Person,
            clock: default_timed_form(),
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
    /// Value text for depth, nodes or seconds per move.
    pub value: String,
}

impl StrengthForm {
    /// The default strength for a side with the given clock.
    pub fn for_clock(clock: &ClockForm) -> Self {
        match clock {
            ClockForm::Timed { .. } => Self {
                kind: StrengthKind::TimeControl,
                value: String::new(),
            },
            ClockForm::Unlimited => Self {
                kind: StrengthKind::MoveTime,
                value: "1".into(),
            },
        }
    }
}

impl Default for StrengthForm {
    fn default() -> Self {
        Self::for_clock(&default_timed_form())
    }
}

/// Editable clock of one side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClockForm {
    /// No clock.
    Unlimited,
    /// Timed clock with minutes and increment seconds as text.
    Timed {
        /// Base time in minutes.
        initial_minutes: String,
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
    /// Whether the two sides have different clocks.
    pub different_clocks: bool,
    /// Whether the board turns to the side to move between two people.
    pub turns_board: bool,
}

/// One change of a setup form field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupEdit {
    /// Choose how colours are assigned.
    SetColours(ColourChoice),
    /// Swap the two sides or their colours.
    SwapSides,
    /// Choose whether the board turns to the side to move.
    SetTurnsBoard(bool),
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
    /// Apply a preset clock, or remove the clock with `None`.
    SetClockPreset {
        /// Which side changes; both sides when clocks are shared.
        side: SideSlot,
        /// The preset to use.
        preset: Option<ClockPreset>,
    },
    /// Choose whether the sides have separate clocks.
    SetDifferentClocks(bool),
    /// Change the base time text in minutes.
    SetClockInitial(SideSlot, String),
    /// Change the increment text in seconds.
    SetClockIncrement(SideSlot, String),
    /// Change the kind of starting position.
    SetStartKind(StartKind),
    /// Change the FEN text.
    SetFen(String),
    /// Use an opening position as the starting position.
    UseOpening(OpeningSuggestion),
    /// Switch the opening book on or off.
    SetBookEnabled(bool),
    /// Change the opening book path.
    SetBookPath(String),
    /// Change the maximum number of book plies.
    SetBookMaxPlies(String),
}
