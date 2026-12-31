//! Puzzle databases and solving sessions.

mod apply_action;
mod apply_session;
mod calculate_range;
mod describe_filter;
mod describe_progress;
mod describe_puzzle;
mod describe_session;
mod describe_snapshot;
mod describe_tab;
mod error;
mod open_session;
mod port;
mod request_delete;
mod request_next;
mod run_flow;
mod run_solving;
mod show_hint;
mod store_session;
mod store_settings;
mod submit_move;
mod write_puzzle_pgn;
mod write_session;
mod write_settings;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::remember_choice::{ChoiceStore, SaveInOrder};

pub use describe_filter::{PuzzleFilter, RatingRange};
pub use describe_progress::{HISTORY_LIMIT, PuzzleProgress, PuzzleResultRecord};
pub use describe_puzzle::{Puzzle, PuzzleDatabaseInfo, PuzzleId, Rating, ThemeCount};
pub use describe_session::{
    Attempt, EndReason, HintStep, MoveResult, PlayedMove, PuzzleOutcome, PuzzleSession, PuzzleState,
};
pub use describe_tab::{
    PuzzleAction, PuzzleBoardSnapshot, PuzzleEffect, PuzzleSnapshot, PuzzleTabPhase, PuzzleVerdict,
};
pub use error::SolvePuzzlesError;
pub use open_session::{OpenPuzzleRequest, OpenPuzzleResult};
pub use port::{
    NextPuzzle, NextPuzzleAnswer, NextPuzzleQuery, OpenedPuzzleDatabase, PuzzleDatabaseHandle,
    PuzzleDatabasePort, PuzzleSessionPort,
};
pub use request_delete::{DeletePuzzleRequest, DeletePuzzleResult};
pub use request_next::{NextPuzzleApplication, NextPuzzleRequest, NextPuzzleResult};
pub use store_session::{SESSION_FORMAT_VERSION, encode_session};
pub use store_settings::{PuzzleSettings, SETTINGS_KEY, SettingsLoad};
pub use write_session::{
    SESSION_DEBOUNCE_MS, SessionSnapshot, SessionWriteRequest, SessionWriteResult, SessionWriter,
};
pub use write_settings::{SettingsSaveRequest, SettingsSaveResult};

/// How long the opponent's first move stays visibly animated.
pub const OPPONENT_MOVE_MS: Duration = Duration::from_millis(220);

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
    /// The database contained unplayable puzzles that were skipped.
    DamagedPuzzles {
        /// Number of damaged puzzles skipped by one next-puzzle job.
        count: u64,
    },
}

use write_session::WriteGate;

pub(super) struct ClosedSession {
    pub(super) database: PathBuf,
    pub(super) bytes: Option<Vec<u8>>,
    pub(super) writer: SessionWriter,
    pub(super) retry_at: Option<Duration>,
    pub(super) attempted_at: Option<Duration>,
    pub(super) backoff: Duration,
}

pub(super) struct OpenSession {
    pub(super) database: PathBuf,
    pub(super) session: PuzzleSession,
    pub(super) info: PuzzleDatabaseInfo,
    pub(super) handle: Arc<dyn PuzzleDatabaseHandle>,
    pub(super) memory_only: bool,
    pub(super) notice: Option<SessionNotice>,
}

/// Owns settings, the open database and the active solving session.
pub struct SolvePuzzles {
    pub(super) databases: Arc<dyn PuzzleDatabasePort>,
    pub(super) sessions: Arc<dyn PuzzleSessionPort>,
    pub(super) settings: PuzzleSettings,
    pub(super) open: Option<OpenSession>,
    pub(super) writer: SessionWriter,
    pub(super) closed_sessions: Vec<ClosedSession>,
    pub(super) write_gates: BTreeMap<PathBuf, WriteGate>,
    pub(super) open_job: u64,
    pub(super) next_job: u64,
    pub(super) delete_job: u64,
    pub(super) database_epoch: u64,
    pub(super) filter_epoch: u64,
    pub(super) store: Option<Arc<dyn ChoiceStore>>,
    pub(super) tab_error: Option<SolvePuzzlesError>,
    pub(super) save_error: Option<SolvePuzzlesError>,
    pub(super) loading_open: bool,
    pub(super) loading_next: bool,
    pub(super) loading_delete: bool,
    pub(super) started_at: Option<Duration>,
    pub(super) elapsed_base: Duration,
    pub(super) last_now: Duration,
    pub(super) last_attempt: Option<Attempt>,
    pub(super) solution_cursor: Option<usize>,
    pub(super) opponent_moving: bool,
    pub(super) opponent_move_at: Option<Duration>,
    pub(super) queued_move: Option<String>,
    pub(super) last_elapsed_ms: u64,
    pub(super) save_retry_at: Option<Duration>,
    pub(super) next_seed: u64,
    pub(super) wrong_move_at: Option<Duration>,
    pub(super) settings_saves: SaveInOrder<PuzzleSettings>,
    pub(super) settings_job: u64,
}

impl SolvePuzzles {
    /// Creates a flow over the database and session ports.
    pub fn new(
        databases: Arc<dyn PuzzleDatabasePort>,
        sessions: Arc<dyn PuzzleSessionPort>,
    ) -> Self {
        Self {
            databases,
            sessions,
            settings: PuzzleSettings::default(),
            open: None,
            writer: SessionWriter::new(),
            closed_sessions: Vec::new(),
            write_gates: BTreeMap::new(),
            open_job: 0,
            next_job: 0,
            delete_job: 0,
            database_epoch: 0,
            filter_epoch: 0,
            store: None,
            tab_error: None,
            save_error: None,
            loading_open: false,
            loading_next: false,
            loading_delete: false,
            started_at: None,
            elapsed_base: Duration::ZERO,
            last_now: Duration::ZERO,
            last_attempt: None,
            solution_cursor: None,
            opponent_moving: false,
            opponent_move_at: None,
            queued_move: None,
            last_elapsed_ms: 0,
            save_retry_at: None,
            next_seed: 1,
            wrong_move_at: None,
            settings_saves: SaveInOrder::new(),
            settings_job: 0,
        }
    }

    /// The current settings.
    pub fn settings(&self) -> &PuzzleSettings {
        &self.settings
    }
}
