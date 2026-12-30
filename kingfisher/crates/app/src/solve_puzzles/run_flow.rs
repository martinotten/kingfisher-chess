//! Operations that combine the session state machine with its ports.

use std::path::Path;

use super::describe_filter::{PuzzleFilter, RatingRange};
use super::describe_puzzle::{Puzzle, PuzzleDatabaseInfo, Rating};
use super::describe_session::{
    EndReason, HintStep, MoveResult, PuzzleOutcome, PuzzleSession, PuzzleState,
};
use super::error::SolvePuzzlesError;
use super::port::NextPuzzleQuery;
use super::show_hint;
use super::store_session::{ParsedSession, encode_session, parse_session};
use super::store_settings::PuzzleSettings;
use super::submit_move;
use super::{OpenSession, SessionNotice, SolvePuzzles};

impl SolvePuzzles {
    /// Opens a database and restores its stored session if it is readable.
    ///
    /// # Errors
    ///
    /// Returns a typed database or session storage error. A missing database
    /// is checked first so a stored session never hides it.
    pub fn open_database(&mut self, database: &Path, seed: u64) -> Result<(), SolvePuzzlesError> {
        let info = self.database.info(database)?;
        let opened = self.load_session(database, seed)?;
        self.open = Some(OpenSession {
            database: database.to_path_buf(),
            session: opened.session,
            info,
            memory_only: opened.memory_only,
            notice: opened.notice,
        });
        Ok(())
    }

    fn load_session(&self, database: &Path, seed: u64) -> Result<LoadedSession, SolvePuzzlesError> {
        let Some(bytes) = self.sessions.read_session(database)? else {
            return Ok(LoadedSession::fresh(&self.settings, seed));
        };
        match parse_session(&bytes) {
            ParsedSession::Valid(session) => Ok(LoadedSession {
                session,
                memory_only: false,
                notice: None,
            }),
            ParsedSession::Newer(version) => Ok(LoadedSession {
                session: PuzzleSession::new(self.settings.filter(), seed),
                memory_only: true,
                notice: Some(SessionNotice::NewerFormat { version }),
            }),
            ParsedSession::Unreadable => {
                let backup = self.sessions.quarantine_session(database)?;
                Ok(LoadedSession {
                    session: PuzzleSession::new(self.settings.filter(), seed),
                    memory_only: false,
                    notice: Some(SessionNotice::UnreadableFile { backup }),
                })
            }
        }
    }

    /// Closes the open database without changing its stored session.
    pub fn close_database(&mut self) {
        self.open = None;
    }

    /// The open database path, if any.
    pub fn database(&self) -> Option<&Path> {
        self.open.as_ref().map(|open| open.database.as_path())
    }

    /// Summary of the open database, if any.
    pub fn database_info(&self) -> Option<&PuzzleDatabaseInfo> {
        self.open.as_ref().map(|open| &open.info)
    }

    /// What to tell the user after opening the session file.
    pub fn notice(&self) -> Option<&SessionNotice> {
        self.open.as_ref().and_then(|open| open.notice.as_ref())
    }

    /// The active session, if a database is open.
    pub fn session(&self) -> Option<&PuzzleSession> {
        self.open.as_ref().map(|open| &open.session)
    }

    /// The current puzzle state, if a database is open.
    pub fn state(&self) -> Option<&PuzzleState> {
        self.session().map(PuzzleSession::state)
    }

    /// The current or last puzzle, if any.
    pub fn current(&self) -> Option<&Puzzle> {
        self.session().and_then(PuzzleSession::current)
    }

    /// The recorded result of a puzzle in the active session.
    pub fn outcome_for(&self, puzzle_id: &super::PuzzleId) -> Option<PuzzleOutcome> {
        self.session()
            .and_then(|session| session.outcome_for(puzzle_id))
    }

    /// Validates and applies settings, resetting an active filter when its
    /// range or themes changed while keeping recorded results.
    ///
    /// # Errors
    ///
    /// Returns [`SolvePuzzlesError::InvalidSettings`] for an unusable range or
    /// theme list, or a session storage error when the reset cannot be saved.
    pub fn set_settings(&mut self, settings: PuzzleSettings) -> Result<(), SolvePuzzlesError> {
        if !settings.is_valid() {
            return Err(SolvePuzzlesError::InvalidSettings);
        }
        let old_filter = self.settings.filter();
        let new_filter = settings.filter();
        if old_filter != new_filter {
            if let Some(open) = &self.open {
                let mut candidate = open.session.clone();
                candidate.apply_filter(new_filter);
                self.persist(&candidate)?;
                if let Some(open) = &mut self.open {
                    open.session = candidate;
                }
            }
        }
        self.settings = settings;
        Ok(())
    }

    /// Applies only a new filter, updating the matching settings fields.
    ///
    /// # Errors
    ///
    /// Returns [`SolvePuzzlesError::InvalidSettings`] for an invalid filter or
    /// a session storage error when the reset cannot be saved.
    pub fn apply_filter(&mut self, filter: PuzzleFilter) -> Result<(), SolvePuzzlesError> {
        if !filter.is_valid() {
            return Err(SolvePuzzlesError::InvalidSettings);
        }
        let mut candidate = self.open.as_ref().map(|open| open.session.clone());
        if let Some(session) = &mut candidate {
            session.apply_filter(filter.clone());
            self.persist(session)?;
        }
        self.settings.range = filter.range;
        self.settings.themes = filter.themes;
        if let Some(session) = candidate {
            if let Some(open) = &mut self.open {
                open.session = session;
            }
        }
        Ok(())
    }

    /// Fetches the next matching puzzle in the session's random order.
    ///
    /// # Errors
    ///
    /// Returns a typed database, session or puzzle data error. On error the
    /// previous state stays unchanged.
    pub fn next_puzzle(&mut self) -> Result<Option<&Puzzle>, SolvePuzzlesError> {
        let open = self.open.as_ref().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        let mut raised_range = None;
        if self.settings.progressive {
            if let Some(range) = next_progressive_range(&candidate) {
                candidate.filter.range = range;
                raised_range = Some(range);
            }
        }
        let query = NextPuzzleQuery {
            database: &open.database,
            filter: &candidate.filter,
            seed: candidate.seed,
            cursor: candidate.cursor,
        };
        let result = self.database.next_puzzle(query)?;
        match result {
            Some(next) => {
                let line = kingfisher_domain::solve_puzzles::PuzzleLine::parse(
                    &next.puzzle.fen,
                    &next.puzzle.moves,
                )
                .map_err(|_| SolvePuzzlesError::InvalidPuzzle)?;
                candidate.begin(next.puzzle, line, next.next_cursor)?;
            }
            None => {
                let reason = if candidate.cursor == 0 {
                    EndReason::NoMatchingPuzzles
                } else {
                    EndReason::AllShown
                };
                candidate.end(reason);
            }
        }
        self.persist(&candidate)?;
        let has_puzzle = result_is_some(&candidate);
        if let Some(range) = raised_range {
            self.settings.range = range;
        }
        if let Some(open) = &mut self.open {
            open.session = candidate;
        }
        Ok(has_puzzle.then(|| self.current()).flatten())
    }

    /// Submits one move for the current puzzle.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no puzzle is waiting, the move is illegal or
    /// the session cannot be saved.
    pub fn submit_move(&mut self, uci: &str) -> Result<MoveResult, SolvePuzzlesError> {
        let open = self.open.as_ref().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        let result = submit_move::submit_move(&mut candidate, uci)?;
        self.persist(&candidate)?;
        if let Some(open) = &mut self.open {
            open.session = candidate;
        }
        Ok(result)
    }

    /// Advances the current hint one step.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no puzzle is waiting or saving fails.
    pub fn hint(&mut self) -> Result<HintStep, SolvePuzzlesError> {
        let open = self.open.as_ref().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        let step = show_hint::use_hint(&mut candidate)?;
        self.persist(&candidate)?;
        if let Some(open) = &mut self.open {
            open.session = candidate;
        }
        Ok(step)
    }

    /// Shows the full solution, failing the waiting or failed puzzle.
    ///
    /// # Errors
    ///
    /// Returns a typed error when no attempt is open or saving fails.
    pub fn reveal_solution(&mut self) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_ref().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        show_hint::reveal_solution(&mut candidate)?;
        self.persist(&candidate)?;
        if let Some(open) = &mut self.open {
            open.session = candidate;
        }
        Ok(())
    }

    /// Restarts the current puzzle without changing recorded results.
    ///
    /// # Errors
    ///
    /// Returns a typed error when there is no puzzle or saving fails.
    pub fn replay(&mut self) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_ref().ok_or(SolvePuzzlesError::NoDatabase)?;
        let mut candidate = open.session.clone();
        show_hint::replay(&mut candidate)?;
        self.persist(&candidate)?;
        if let Some(open) = &mut self.open {
            open.session = candidate;
        }
        Ok(())
    }

    /// Deletes the open database and its stored session.
    ///
    /// # Errors
    ///
    /// Returns a typed error when nothing is open or a file cannot be removed.
    pub fn delete_database(&mut self) -> Result<(), SolvePuzzlesError> {
        let open = self.open.as_ref().ok_or(SolvePuzzlesError::NoDatabase)?;
        let database = open.database.clone();
        self.database.delete_database(&database)?;
        self.open = None;
        self.sessions.delete_session(&database)
    }

    fn persist(&self, session: &PuzzleSession) -> Result<(), SolvePuzzlesError> {
        let Some(open) = &self.open else {
            return Ok(());
        };
        if open.memory_only {
            return Ok(());
        }
        let bytes = encode_session(session)?;
        self.sessions.write_session(&open.database, &bytes)
    }
}

struct LoadedSession {
    session: PuzzleSession,
    memory_only: bool,
    notice: Option<SessionNotice>,
}

impl LoadedSession {
    fn fresh(settings: &PuzzleSettings, seed: u64) -> Self {
        Self {
            session: PuzzleSession::new(settings.filter(), seed),
            memory_only: false,
            notice: None,
        }
    }
}

fn result_is_some(session: &PuzzleSession) -> bool {
    matches!(session.state(), PuzzleState::Waiting(_))
}

fn next_progressive_range(session: &PuzzleSession) -> Option<RatingRange> {
    let outcome = session.state().outcome()?;
    let puzzle = session.current()?;
    let (min, max) = match outcome {
        PuzzleOutcome::Solved | PuzzleOutcome::SolvedWithHelp => (
            puzzle.rating.value().saturating_add(50),
            puzzle.rating.value().saturating_add(100),
        ),
        PuzzleOutcome::Failed => (
            puzzle.rating.value().saturating_sub(100),
            puzzle.rating.value().saturating_sub(50),
        ),
    };
    let min = min.min(4000);
    let max = max.min(4000);
    RatingRange::new(Rating::new(min), Rating::new(max.max(min)))
}
