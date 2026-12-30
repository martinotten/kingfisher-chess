//! Puzzle databases and solving sessions.

mod describe_filter;
mod describe_puzzle;
mod describe_session;
mod error;
mod port;
mod run_flow;
mod show_hint;
mod store_session;
mod store_settings;
mod submit_move;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use crate::remember_choice::{ChoiceStore, StoreError};

pub use describe_filter::{PuzzleFilter, RatingRange};
pub use describe_puzzle::{Puzzle, PuzzleDatabaseInfo, PuzzleId, Rating, ThemeCount};
pub use describe_session::{
    Attempt, EndReason, HintStep, MoveResult, PlayedMove, PuzzleOutcome, PuzzleSession, PuzzleState,
};
pub use error::SolvePuzzlesError;
pub use port::{NextPuzzle, NextPuzzleQuery, PuzzleDatabasePort, PuzzleSessionPort};
pub use store_session::SESSION_FORMAT_VERSION;
pub use store_settings::{PuzzleSettings, SETTINGS_KEY, SettingsLoad};

/// Something to show when a session file was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionNotice {
    /// The file could not be read and was moved to this backup.
    UnreadableFile {
        /// Path of the renamed backup file.
        backup: PathBuf,
    },
    /// The file was written by a newer version, which stays untouched.
    NewerFormat {
        /// Format version found in the file.
        version: u64,
    },
}

struct OpenSession {
    database: PathBuf,
    session: PuzzleSession,
    info: PuzzleDatabaseInfo,
    memory_only: bool,
    notice: Option<SessionNotice>,
}

/// Owns settings, the open database and the active solving session.
pub struct SolvePuzzles {
    database: Arc<dyn PuzzleDatabasePort>,
    sessions: Arc<dyn PuzzleSessionPort>,
    settings: PuzzleSettings,
    open: Option<OpenSession>,
}

impl SolvePuzzles {
    /// Creates a flow over the database and session ports.
    pub fn new(
        database: Arc<dyn PuzzleDatabasePort>,
        sessions: Arc<dyn PuzzleSessionPort>,
    ) -> Self {
        Self {
            database,
            sessions,
            settings: PuzzleSettings::default(),
            open: None,
        }
    }

    /// The current settings.
    pub fn settings(&self) -> &PuzzleSettings {
        &self.settings
    }

    /// Reads remembered settings into this flow.
    pub fn load_settings(&mut self, store: &dyn ChoiceStore) -> SettingsLoad {
        let loaded = PuzzleSettings::load(store);
        self.settings = loaded.settings.clone();
        loaded
    }

    /// Stores the current settings.
    ///
    /// # Errors
    ///
    /// Returns the store error when the choice cannot be written.
    pub fn save_settings(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.settings.save(store)
    }
}
