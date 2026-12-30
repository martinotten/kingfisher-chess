//! Playing a game against an engine, between two engines or on one board,
//! with clocks, premoves, takeback, draw handling and opening books.
//!
//! # Public API sketch
//!
//! ```ignore
//! let deps = PlayDeps::new(launcher, books, runtime, RandomSource::seeded(7));
//! let setup = settings.to_setup("2026.12.30".into());
//! let mut game = PlayGame::start(setup, deps, Timestamp(0)).await?;
//! game.make_move(mv, Timestamp(1_000))?;
//! while let Some(event) = game.next_background().await {
//!     game.apply_background(event, Timestamp(2_000))?;
//! }
//! game.take_back(Takeback::Last, Timestamp(3_000))?;
//! let tree = game.tree();
//! game.close().await;
//! ```
//!
//! Inputs are checked against the state of one enum, [`GameState`]. All
//! operations that touch a clock take the reading of the clock as a
//! [`Timestamp`] parameter, so the same sequence of inputs always produces the
//! same clock values and results.
//!
//! Blocking book reads and engine work run as jobs. Their replies are applied
//! with an explicit timestamp through [`PlayGame::next_background`] and
//! [`PlayGame::apply_background`]. Old engine replies carry a stale
//! [`SearchToken`] and never change the game.
//!
//! Settings are plain structs with [`PlaySettings::load`] and
//! [`PlaySettings::save`], stored one value per choice through
//! [`remember_choice`](crate::remember_choice).

mod apply_effects;
mod build_search;
mod check_game_end;
mod choose_book_move;
mod choose_book_start;
mod choose_random;
mod compute_book_hash;
mod create_game;
mod create_start;
mod describe_game;
mod describe_setup;
mod edit_move_tree;
mod error;
mod play_game;
mod play_move;
mod port;
mod remember_settings;
mod resolve_setup;
mod run_engine_worker;
mod run_game;
mod undo_moves;
mod validate_setup;

pub use choose_book_move::{choose_book_move, polyglot_book_moves};
pub use choose_book_start::{BookStart, choose_book_start, list_book_starts};
pub use choose_random::RandomSource;
pub use compute_book_hash::polyglot_hash;
pub use describe_game::{
    BackgroundEvent, BookFault, BookMove, BookReply, DrawReason, EngineFailure,
    EngineFailureChoice, EngineReply, GameEvent, GameResult, GameState, GameUpdate, SearchToken,
    Takeback, WinReason,
};
pub use describe_setup::{
    BookFormat, BookSetup, ColourChoice, EnginePlayer, GameSetup, SidePlayer, SideSetup,
    StartChoice, Strength,
};
pub use error::{BookEntryProblem, BookError, PlayError, SetupError, SetupField, SetupProblem};
pub use play_game::{PlayDeps, PlayGame};
pub use port::OpeningBookFiles;
pub use remember_settings::{
    BOOK_KEY, BookSettings, COLOURS_KEY, ClockSetting, FIRST_PLAYER_KEY, PlaySettings,
    PlayerSetting, SECOND_PLAYER_KEY, START_KEY, SettingName, SettingsLoad, SideSettings,
    StrengthSetting,
};
pub use validate_setup::validate;

#[cfg(test)]
mod tests;
