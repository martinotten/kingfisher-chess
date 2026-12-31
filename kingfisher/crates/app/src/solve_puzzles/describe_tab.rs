//! The tab value, actions, effects and immutable snapshots for the puzzle view.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use shakmaty::{Chess, Color, Square};

use super::SessionNotice;
use super::describe_filter::PuzzleFilter;
use super::describe_progress::{PuzzleProgress, PuzzleResultRecord};
use super::describe_puzzle::{PuzzleDatabaseInfo, PuzzleId, Rating};
use super::describe_session::{EndReason, HintStep, PlayedMove, PuzzleOutcome};
use super::error::SolvePuzzlesError;
use super::open_session::{OpenPuzzleRequest, OpenPuzzleResult};
use super::request_delete::{DeletePuzzleRequest, DeletePuzzleResult};
use super::request_next::{NextPuzzleRequest, NextPuzzleResult};
use super::store_settings::PuzzleSettings;
use super::write_session::{SessionWriteRequest, SessionWriteResult};
use super::write_settings::{SettingsSaveRequest, SettingsSaveResult};

/// One user or job action applied to a puzzle tab.
pub enum PuzzleAction {
    /// Start opening a database from this path.
    OpenDatabase(PathBuf),
    /// Feed back a finished open job.
    OpenResult(Box<OpenPuzzleResult>),
    /// Finish the opponent's first-move animation.
    FinishOpponentMove,
    /// Ask for the next puzzle.
    Next,
    /// Feed back a finished next-puzzle job.
    NextResult(Box<NextPuzzleResult>),
    /// Submit a move in UCI or SAN notation.
    SubmitMove(String),
    /// Advance the hint one step.
    Hint,
    /// Show the whole solution.
    RevealSolution,
    /// Restart the current puzzle.
    Replay,
    /// Step one move back in the solved line.
    ReplayBack,
    /// Step one move forward in the solved line.
    ReplayForward,
    /// Go to the start position of the solved line.
    ReplayStart,
    /// Go to the end of the solved line.
    ReplayEnd,
    /// Clear every result and start a fresh order.
    StartOver,
    /// Open a puzzle from the result history.
    OpenHistory(usize),
    /// Apply a new rating and theme filter.
    SetFilter(PuzzleFilter),
    /// Replace the stored settings.
    SetSettings(PuzzleSettings),
    /// Build a game from the current puzzle for analysis.
    Analyse,
    /// Delete the open database and its session.
    DeleteDatabase,
    /// Feed back a finished delete job.
    DeleteResult(DeletePuzzleResult),
    /// Flush pending session bytes immediately.
    SaveNow,
    /// Advance timers: debounced writes and closed-session retries.
    Timer,
    /// Close the open database and hand out its last write.
    Close,
    /// Feed back a finished session write.
    WriteResult(SessionWriteResult),
    /// Clear the visible action error.
    DismissError,
    /// Clear the current session notice.
    DismissNotice,
    /// Clear the visible save error without touching other errors.
    DismissSaveError,
    /// Retry a failed session save now.
    RetrySave,
    /// Feed back a finished settings write.
    SettingsSaveResult(SettingsSaveResult),
    /// Pause solving time while the tab is hidden.
    Pause,
    /// Continue solving time when the tab becomes visible again.
    Resume,
}

/// Work the owner must run outside the UI thread.
pub enum PuzzleEffect {
    /// Open a database and read its session.
    Open(OpenPuzzleRequest),
    /// Fetch the next puzzle.
    Next(NextPuzzleRequest),
    /// Delete the database and its session.
    Delete(DeletePuzzleRequest),
    /// Store the session bytes.
    Write(SessionWriteRequest),
    /// Store the puzzle settings away from the UI thread.
    SaveSettings(SettingsSaveRequest),
    /// Open a game built from the current puzzle.
    OpenGame {
        /// PGN text with the puzzle position and main line.
        pgn: String,
    },
}

/// Where the visible puzzle currently is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PuzzleTabPhase {
    /// No database is open.
    NoDatabase,
    /// A database is being opened.
    Opening,
    /// A database is open and a puzzle is shown or loading.
    Solving,
    /// The database is being deleted.
    Deleting,
    /// No puzzle is active because the session ended for this reason.
    Ended(EndReason),
}

/// How the attempt on the board stands, whatever was counted for the puzzle before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PuzzleVerdict {
    /// The move on the board is wrong.
    WrongMove,
    /// The wrong move was taken back and another one is awaited.
    TryAgain,
    /// Solved without help.
    Solved,
    /// Solved after a hint.
    SolvedWithHelp,
    /// Solved now, but the puzzle already counts as failed.
    SolvedAfterFailure,
    /// The solution was shown.
    SolutionShown,
}

/// What the board currently shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleBoardSnapshot {
    /// Puzzle identifier.
    pub id: PuzzleId,
    /// Position on the board.
    pub position: Chess,
    /// Squares of the last move, when one is shown.
    pub last_move: Option<(Square, Square)>,
    /// Side to move in the shown position.
    pub turn: Color,
    /// Side the solver plays.
    pub solver: Color,
    /// Moves played so far.
    pub played: Vec<PlayedMove>,
    /// Hint step currently shown.
    pub hint: HintStep,
    /// Piece-hint square, for the source of the expected move.
    pub hint_piece: Option<Square>,
    /// Target square of the expected move.
    pub hint_target: Option<Square>,
    /// Result counted for this puzzle, if any. The first one stays.
    pub outcome: Option<PuzzleOutcome>,
    /// How the current attempt stands, when there is something to tell.
    pub verdict: Option<PuzzleVerdict>,
    /// Rating to show, hidden until the result when requested.
    pub rating: Option<Rating>,
    /// Themes to show, hidden until the result when requested.
    pub themes: Vec<String>,
    /// Full solution moves in UCI notation.
    pub solution: Arc<Vec<String>>,
    /// Full solution moves as SAN tokens with move numbers where needed.
    pub solution_san: Arc<Vec<String>>,
    /// Position in the solution line during replay.
    pub replaying: Option<usize>,
}

/// Immutable view state shared as one `Arc` per render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleSnapshot {
    /// Open database, if any.
    pub database: Option<PathBuf>,
    /// Summary of the open database.
    pub info: Option<PuzzleDatabaseInfo>,
    /// Remembered settings.
    pub settings: PuzzleSettings,
    /// Active filter.
    pub filter: PuzzleFilter,
    /// Current tab phase.
    pub phase: PuzzleTabPhase,
    /// Board content, when a puzzle is shown.
    pub board: Option<PuzzleBoardSnapshot>,
    /// Aggregate numbers.
    pub progress: PuzzleProgress,
    /// Recent results, newest first.
    pub history: Arc<Vec<PuzzleResultRecord>>,
    /// Action error currently shown.
    pub error: Option<SolvePuzzlesError>,
    /// Session save error currently shown.
    pub save_error: Option<SolvePuzzlesError>,
    /// File or damaged-puzzle notice.
    pub notice: Option<SessionNotice>,
    /// Whether an open job is running.
    pub loading_open: bool,
    /// Whether a next-puzzle job is running.
    pub loading_next: bool,
    /// Whether a delete job is running.
    pub loading_delete: bool,
    /// Whether the opponent's first move is still being animated.
    pub opponent_moving: bool,
    /// A move received during the opponent animation and queued for later.
    pub queued_move: Option<String>,
    /// Whether a wrong move is still waiting to be taken back.
    pub wrong_move_pending: bool,
    /// Whether moves in the shown position are accepted.
    pub can_move: bool,
    /// Whether a hint can be requested.
    pub can_hint: bool,
    /// Whether the whole solution can be shown.
    pub can_reveal: bool,
    /// Whether the next puzzle can be loaded.
    pub can_next: bool,
    /// Whether the current puzzle can be restarted.
    pub can_replay: bool,
    /// Whether the current puzzle can be handed to analysis.
    pub can_analyse: bool,
    /// Whether a solved or revealed line can be stepped back.
    pub can_step_back: bool,
    /// Whether a solved or revealed line can be stepped forward.
    pub can_step_forward: bool,
    /// Whether the solution line can jump to its start.
    pub can_step_start: bool,
    /// Whether the solution line can jump to its end.
    pub can_step_end: bool,
    /// Whether the solution line can be replayed at all.
    pub can_replay_solution: bool,
    /// Whether the session can start over.
    pub can_start_over: bool,
    /// Whether the filter action can be focused.
    pub can_change_filter: bool,
    /// Whether the filter panel can be toggled.
    pub can_toggle_filter: bool,
    /// Whether the puzzle list import page can be opened.
    pub can_import_list: bool,
    /// Whether a database can be chosen.
    pub can_open_database: bool,
    /// Whether the action error can be dismissed.
    pub can_dismiss_error: bool,
    /// Whether the save error can be dismissed.
    pub can_dismiss_save_error: bool,
    /// Whether the session has unsaved changes.
    pub save_pending: bool,
    /// Whether a failed session save can be retried now.
    pub can_retry_save: bool,
    /// Time spent on the current attempt at the last apply.
    pub elapsed_ms: u64,
    /// Last applied timestamp.
    pub now_ms: u64,
    /// Whether the solving clock is currently running.
    pub clock_running: bool,
    /// The single next deadline the owner should serve.
    pub next_deadline_ms: Option<u64>,
}

/// Milliseconds in a duration, saturating at `u64::MAX`.
pub(super) fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
