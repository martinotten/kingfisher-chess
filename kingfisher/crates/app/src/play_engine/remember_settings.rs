//! Remembered play settings, stored one value per choice key.

use std::path::PathBuf;

use super::run_clock::{Millis, Period, TimeControl};
use kingfisher_domain::game_tree::StartPosition;
use serde::{Deserialize, Serialize};

use crate::remember_choice::{Choice, ChoiceStore, StoreError};
use crate::run_engine::{EngineBinary, OptionValue};

use super::create_start;
use super::describe_setup::{
    BookFormat, BookSetup, ColourChoice, EnginePlayer, GameSetup, SidePlayer, SideSetup,
    StartChoice, Strength,
};
use super::validate_setup::{option_value_safe, validate_control};

/// Key of the colour choice in the choice store.
pub const COLOURS_KEY: &str = "play_engine.colours";
/// Key of the first side's settings.
pub const FIRST_PLAYER_KEY: &str = "play_engine.first_player";
/// Key of the second side's settings.
pub const SECOND_PLAYER_KEY: &str = "play_engine.second_player";
/// Key of the start position choice.
pub const START_KEY: &str = "play_engine.start";
/// Key of the opening book choice.
pub const BOOK_KEY: &str = "play_engine.opening_book";

/// A clock value in the stored settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClockSetting {
    /// The side never runs out of time.
    Unlimited,
    /// One base time and one increment per move, in whole milliseconds.
    Timed {
        /// The starting time.
        initial_millis: u64,
        /// The increment added after each move.
        increment_millis: u64,
    },
}

impl Default for ClockSetting {
    fn default() -> Self {
        Self::Timed {
            initial_millis: 180_000,
            increment_millis: 2_000,
        }
    }
}

impl ClockSetting {
    fn to_time_control(self) -> TimeControl {
        match self {
            Self::Unlimited => TimeControl::Unlimited,
            Self::Timed {
                initial_millis,
                increment_millis,
            } => TimeControl::Timed(vec![Period {
                moves: None,
                time: Millis(initial_millis),
                increment: Millis(increment_millis),
            }]),
        }
    }

    fn is_valid(self) -> bool {
        validate_control(&self.to_time_control()).is_ok()
    }
}

/// The stored strength of an engine side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum StrengthSetting {
    /// Use the clocks of the game.
    TimeControl,
    /// Search to a fixed depth.
    Depth(u32),
    /// Search until a fixed number of nodes.
    Nodes(u64),
    /// Search for a time per move in milliseconds.
    MoveTimeMillis(u64),
}

impl Default for StrengthSetting {
    fn default() -> Self {
        Self::Depth(24)
    }
}

/// The stored choice of player for one side.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlayerSetting {
    /// A person moving on the board.
    #[default]
    Human,
    /// An engine with its binary, options and strength.
    Engine {
        /// The engine binary and its arguments.
        binary: EngineBinary,
        /// UCI options sent before the game starts.
        options: Vec<OptionValue>,
        /// How deeply or how long the engine searches.
        strength: StrengthSetting,
    },
}

/// The remembered settings of one side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideSettings {
    /// The player name.
    pub name: String,
    /// Person or engine.
    pub player: PlayerSetting,
    /// The clock of this side.
    pub clock: ClockSetting,
}

impl Default for SideSettings {
    fn default() -> Self {
        Self {
            name: String::new(),
            player: PlayerSetting::Human,
            clock: ClockSetting::default(),
        }
    }
}

/// The remembered opening book choice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BookSettings {
    /// No opening book.
    #[default]
    Disabled,
    /// A book file and its ply limit.
    Enabled {
        /// The path of the book file.
        path: PathBuf,
        /// The maximum number of plies the book plays.
        max_plies: u32,
    },
}

/// All remembered play settings, split by meaning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaySettings {
    /// How colours are assigned.
    pub colours: ColourChoice,
    /// The first side.
    pub first: SideSettings,
    /// The second side.
    pub second: SideSettings,
    /// Where a game starts.
    pub start: StartChoice,
    /// The opening book.
    pub book: BookSettings,
}

impl Default for PlaySettings {
    fn default() -> Self {
        Self {
            colours: ColourChoice::default(),
            first: SideSettings::default(),
            second: SideSettings::default(),
            start: StartChoice::Standard,
            book: BookSettings::Disabled,
        }
    }
}

/// The name of a remembered setting whose stored value was replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingName {
    /// The colour choice.
    Colours,
    /// The first side.
    FirstPlayer,
    /// The second side.
    SecondPlayer,
    /// The start position choice.
    StartPosition,
    /// The opening book.
    OpeningBook,
}

/// The result of loading remembered settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsLoad {
    /// The loaded settings, with invalid values replaced by defaults.
    pub settings: PlaySettings,
    /// The settings that were replaced, each reported once.
    pub replaced: Vec<SettingName>,
    /// Whether any play setting was stored before.
    pub stored: bool,
}

impl PlaySettings {
    /// Reads each setting from its own key in `store`.
    pub fn load(store: &dyn ChoiceStore) -> SettingsLoad {
        let stored = [
            COLOURS_KEY,
            FIRST_PLAYER_KEY,
            SECOND_PLAYER_KEY,
            START_KEY,
            BOOK_KEY,
        ]
        .iter()
        .any(|key| store.read(key).is_some());
        let mut replaced = Vec::new();
        let (colours, colour_replaced) = colour_choice().read(store);
        record(&mut replaced, SettingName::Colours, colour_replaced);
        let (first, first_replaced) = first_choice().read(store);
        record(&mut replaced, SettingName::FirstPlayer, first_replaced);
        let (second, second_replaced) = second_choice().read(store);
        record(&mut replaced, SettingName::SecondPlayer, second_replaced);
        let (start, start_replaced) = start_choice().read(store);
        record(&mut replaced, SettingName::StartPosition, start_replaced);
        let (book, book_replaced) = book_choice().read(store);
        record(&mut replaced, SettingName::OpeningBook, book_replaced);
        SettingsLoad {
            settings: Self {
                colours,
                first,
                second,
                start,
                book,
            },
            replaced,
            stored,
        }
    }

    /// Stores every setting under its own key.
    ///
    /// # Errors
    ///
    /// Returns the first error reported by the store or a validator.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        colour_choice().write(store, &self.colours)?;
        first_choice().write(store, &self.first)?;
        second_choice().write(store, &self.second)?;
        start_choice().write(store, &self.start)?;
        book_choice().write(store, &self.book)?;
        Ok(())
    }

    /// Builds the game setup with the passed-in date.
    pub fn to_setup(&self, date: String) -> GameSetup {
        GameSetup {
            first: side_setup(&self.first),
            second: side_setup(&self.second),
            colours: self.colours,
            start: self.start.clone(),
            book: match &self.book {
                BookSettings::Disabled => None,
                BookSettings::Enabled { path, max_plies } => Some(BookSetup {
                    path: path.clone(),
                    max_plies: *max_plies,
                }),
            },
            date,
        }
    }
}

fn record(replaced: &mut Vec<SettingName>, name: SettingName, was_replaced: bool) {
    if was_replaced {
        replaced.push(name);
    }
}

fn side_setup(settings: &SideSettings) -> SideSetup {
    let player = match &settings.player {
        PlayerSetting::Human => SidePlayer::Person,
        PlayerSetting::Engine {
            binary,
            options,
            strength,
        } => SidePlayer::Engine(EnginePlayer {
            binary: binary.clone(),
            options: options.clone(),
            strength: match *strength {
                StrengthSetting::TimeControl => Strength::TimeControl,
                StrengthSetting::Depth(depth) => Strength::Depth(depth),
                StrengthSetting::Nodes(nodes) => Strength::Nodes(nodes),
                StrengthSetting::MoveTimeMillis(millis) => Strength::MoveTime(Millis(millis)),
            },
        }),
    };
    SideSetup {
        name: settings.name.clone(),
        player,
        clock: settings.clock.to_time_control(),
    }
}

fn colour_choice() -> Choice<ColourChoice> {
    Choice::new(COLOURS_KEY, |_: &ColourChoice| true)
}

fn first_choice() -> Choice<SideSettings> {
    Choice::new(FIRST_PLAYER_KEY, side_settings_valid)
}

fn second_choice() -> Choice<SideSettings> {
    Choice::new(SECOND_PLAYER_KEY, side_settings_valid)
}

fn start_choice() -> Choice<StartChoice> {
    Choice::new(START_KEY, start_choice_valid)
}

fn book_choice() -> Choice<BookSettings> {
    Choice::new(BOOK_KEY, book_settings_valid)
}

fn side_settings_valid(settings: &SideSettings) -> bool {
    name_valid(&settings.name)
        && settings.clock.is_valid()
        && player_setting_valid(&settings.player)
}

fn name_valid(name: &str) -> bool {
    name.chars().count() <= 256 && !name.chars().any(char::is_control)
}

fn player_setting_valid(player: &PlayerSetting) -> bool {
    match player {
        PlayerSetting::Human => true,
        PlayerSetting::Engine {
            binary,
            options,
            strength,
        } => {
            !binary.path.as_os_str().is_empty()
                && options.iter().all(option_value_safe)
                && strength_setting_valid(*strength)
        }
    }
}

fn strength_setting_valid(strength: StrengthSetting) -> bool {
    match strength {
        StrengthSetting::TimeControl => true,
        StrengthSetting::Depth(depth) => depth > 0,
        StrengthSetting::Nodes(nodes) => nodes > 0,
        StrengthSetting::MoveTimeMillis(millis) => millis > 0,
    }
}

fn start_choice_valid(start: &StartChoice) -> bool {
    match start {
        StartChoice::Standard | StartChoice::OpeningBook => true,
        StartChoice::Fen(text) => StartPosition::from_fen(text).is_ok(),
        StartChoice::Chess960(number) => create_start::chess960_fen(*number).is_ok(),
    }
}

fn book_settings_valid(book: &BookSettings) -> bool {
    match book {
        BookSettings::Disabled => true,
        BookSettings::Enabled { path, max_plies } => {
            !path.as_os_str().is_empty()
                && *max_plies > 0
                && matches!(
                    BookFormat::from_path(path),
                    Some(BookFormat::Polyglot | BookFormat::Pgn | BookFormat::Epd)
                )
        }
    }
}
