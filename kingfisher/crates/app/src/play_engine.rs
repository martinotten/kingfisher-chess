//! Playing a game against an engine, between two engines or on one board,
//! with clocks, premoves, takeback, draw handling and opening books.
//!
//! A game is prepared with [`PlayGame::prepare`] or started with
//! [`PlayGame::start`]. Both validate the [`GameSetup`], read the opening book
//! if needed, launch the engine sides, and return the [`PlayGame`] together
//! with its owned [`GameEvents`] stream. A view can await
//! [`GameEvents::next`] in a task while it still calls the game's methods for
//! clicks, premoves, takeback and resignation; it hands each reply to
//! [`PlayGame::apply_background`] with the timestamp it arrived at.
//!
//! Inputs are checked against the state of one enum, [`GameState`]. All
//! operations that touch a clock take the reading of the clock as a
//! [`Timestamp`] parameter, so the same sequence of inputs always produces the
//! same clock values and results. A finished game keeps the clock values it
//! ended with. See [`PlaySettings`] for remembered setup values and
//! [`choose_book_move`] / [`choose_book_start`] for opening books.
//!
//! Settings are plain structs with [`PlaySettings::load`] and
//! [`PlaySettings::save`], stored one value per choice through
//! [`remember_choice`](crate::remember_choice).

mod apply_effects;
mod apply_pgn_tags;
mod build_search;
mod check_game_end;
mod choose_book_move;
mod choose_book_start;
mod choose_random;
mod close_play_game;
mod collect_events;
mod compute_book_hash;
mod create_game;
mod create_start;
mod describe_clock;
mod describe_form;
mod describe_game;
mod describe_setup;
mod describe_snapshot;
mod describe_tab_actions;
mod edit_move_tree;
mod edit_setup;
mod error;
mod format_date;
mod locate_failure_field;
mod play_draw;
mod play_game;
mod play_move;
mod port;
mod remember_settings;
mod resolve_setup;
mod run_clock;
mod run_engine_worker;
mod run_game;
mod run_tab;
mod undo_moves;
mod validate_form;
mod validate_setup;

pub use choose_book_move::{choose_book_move, polyglot_book_moves};
pub use choose_book_start::{BookStart, choose_book_start, list_book_starts};
pub use choose_random::RandomSource;
pub use collect_events::GameEvents;
pub use compute_book_hash::polyglot_hash;
pub use describe_clock::ClockFace;
pub use describe_form::{
    BookForm, ClockForm, ClockMode, ClockPreset, PlayerForm, SetupEdit, SetupForm, SideForm,
    SideSlot, StartForm, StartKind, StrengthForm, StrengthKind,
};
pub use describe_game::{
    BackgroundEvent, BookFault, BookMove, BookReply, DrawReason, EngineFailure,
    EngineFailureChoice, EngineReply, GameEvent, GameResult, GameState, GameUpdate, SearchToken,
    Takeback, WinReason,
};
pub use describe_setup::{
    BookFormat, BookSetup, ColourChoice, EnginePlayer, GameSetup, SidePlayer, SideSetup,
    StartChoice, Strength,
};
pub use describe_snapshot::{
    EngineChoice, GameContent, GameSnapshot, MoveSnapshot, PlayScreen, PlaySessionId, PlaySnapshot,
    PlayerSnapshot, SetupView, StartFailure, StartFailureReason, StartFailureReason as StartReason,
};
pub use describe_tab_actions::{
    PlayAction, PlayClosing, PlayEffects, PlayFinished, PlayStart, StartedGame,
};
pub use error::{BookEntryProblem, BookError, PlayError, SetupError, SetupField, SetupProblem};
pub use format_date::local_today;
pub use play_game::{PlayDeps, PlayGame};
pub use port::{OpeningBookFiles, PlayEventStream, PlaySession};
pub use remember_settings::{
    BOOK_KEY, BookSettings, COLOURS_KEY, ClockSetting, FIRST_PLAYER_KEY, PlaySettings,
    PlayerSetting, SECOND_PLAYER_KEY, START_KEY, SettingName, SettingsLoad, SideSettings,
    StrengthSetting,
};
pub use run_clock::{ChessClock, ClockError, ClockTimes, Millis, Period, TimeControl, Timestamp};
pub use run_tab::PlayTab;

#[cfg(test)]
mod tests;
