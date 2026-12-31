//! Building the immutable snapshot drawn by the puzzle view.

use std::sync::Arc;

use shakmaty::san::SanPlus;
use shakmaty::{Color, Move, Position, Square};

use super::SolvePuzzles;
use super::describe_session::{
    Attempt, EndReason, HintStep, PlayedMove, PuzzleOutcome, PuzzleState,
};

struct ShownPosition {
    position: shakmaty::Chess,
    played: Vec<PlayedMove>,
    last_move: Option<(Square, Square)>,
    replaying: Option<usize>,
}

struct PuzzleCapabilities {
    can_move: bool,
    can_hint: bool,
    can_reveal: bool,
    can_next: bool,
    can_replay: bool,
    can_analyse: bool,
    can_step_back: bool,
    can_step_forward: bool,
    can_step_start: bool,
    can_step_end: bool,
    can_replay_solution: bool,
    can_start_over: bool,
    can_change_filter: bool,
    can_toggle_filter: bool,
    can_import_list: bool,
    can_open_database: bool,
    can_dismiss_error: bool,
    can_dismiss_save_error: bool,
    clock_running: bool,
}
use super::describe_tab::{
    PuzzleBoardSnapshot, PuzzleSnapshot, PuzzleTabPhase, PuzzleVerdict, duration_ms,
};

impl SolvePuzzles {
    /// The complete immutable value the view draws for the current tab.
    pub fn snapshot(&self) -> Arc<PuzzleSnapshot> {
        let phase = self.tab_phase();
        let board = self.board_snapshot(phase);
        let progress = self.session_progress();
        let history = self.session_history();
        let filter = self.session_filter();
        let caps = self.capabilities(phase);
        Arc::new(PuzzleSnapshot {
            database: self.open.as_ref().map(|open| open.database.clone()),
            info: self.open.as_ref().map(|open| open.info.clone()),
            settings: self.settings.clone(),
            filter,
            phase,
            board,
            progress,
            history,
            error: self.tab_error.clone(),
            save_error: self.save_error.clone(),
            notice: self.open.as_ref().and_then(|open| open.notice.clone()),
            loading_open: self.loading_open,
            loading_next: self.loading_next,
            loading_delete: self.loading_delete,
            opponent_moving: self.opponent_moving,
            queued_move: self.queued_move.clone(),
            wrong_move_pending: self.wrong_move_at.is_some(),
            can_move: caps.can_move,
            can_hint: caps.can_hint,
            can_reveal: caps.can_reveal,
            can_next: caps.can_next,
            can_replay: caps.can_replay,
            can_analyse: caps.can_analyse,
            can_step_back: caps.can_step_back,
            can_step_forward: caps.can_step_forward,
            can_step_start: caps.can_step_start,
            can_step_end: caps.can_step_end,
            can_replay_solution: caps.can_replay_solution,
            can_start_over: caps.can_start_over,
            can_change_filter: caps.can_change_filter,
            can_toggle_filter: caps.can_toggle_filter,
            can_import_list: caps.can_import_list,
            can_open_database: caps.can_open_database,
            can_dismiss_error: caps.can_dismiss_error,
            can_dismiss_save_error: caps.can_dismiss_save_error,
            save_pending: self.is_session_pending(),
            can_retry_save: self.save_error.is_some(),
            elapsed_ms: self.snapshot_elapsed_ms(),
            now_ms: duration_ms(self.last_now),
            clock_running: caps.clock_running,
            next_deadline_ms: self.next_deadline().map(duration_ms),
        })
    }

    fn session_progress(&self) -> super::describe_progress::PuzzleProgress {
        self.open
            .as_ref()
            .map(|open| open.session.progress())
            .unwrap_or_default()
    }

    fn session_history(&self) -> Arc<Vec<super::describe_progress::PuzzleResultRecord>> {
        Arc::new(
            self.open
                .as_ref()
                .map(|open| open.session.history().to_vec())
                .unwrap_or_default(),
        )
    }

    fn session_filter(&self) -> super::describe_filter::PuzzleFilter {
        self.open
            .as_ref()
            .map(|open| open.session.filter().clone())
            .unwrap_or_else(|| self.settings.filter())
    }

    fn capabilities(&self, phase: PuzzleTabPhase) -> PuzzleCapabilities {
        let state = self.open.as_ref().map(|open| open.session.state());
        let loading_block = self.loading_open || self.loading_delete || self.loading_next;
        let waiting = matches!(state, Some(PuzzleState::Waiting(_)));
        let attempt_exists = state.is_some_and(|state| state.attempt().is_some());
        let solution_len = self.solution_len();
        let cursor = self
            .solution_cursor
            .unwrap_or_else(|| solution_len.unwrap_or(0));
        let can_change_database = !self.loading_open && !self.loading_delete;
        let can_step = solution_len.filter(|_| !loading_block);
        let can_reveal = !loading_block
            && match state {
                Some(PuzzleState::Waiting(_)) => true,
                Some(PuzzleState::Failed(attempt)) => attempt.hint() != HintStep::Solution,
                _ => false,
            };
        PuzzleCapabilities {
            can_move: waiting && !self.loading_next,
            can_hint: waiting && !self.loading_next,
            can_reveal,
            can_next: matches!(phase, PuzzleTabPhase::Solving) && !self.loading_next,
            can_replay: attempt_exists && !loading_block,
            can_analyse: attempt_exists && !self.loading_next,
            can_step_back: can_step.is_some_and(|len| cursor > 0 && len > 0),
            can_step_forward: can_step
                .is_some_and(|len| self.solution_cursor.is_some_and(|at| at < len)),
            can_step_start: can_step.is_some_and(|_| cursor > 0),
            can_step_end: can_step.is_some_and(|len| cursor < len),
            can_replay_solution: can_step.is_some(),
            can_start_over: self.open.is_some(),
            can_change_filter: self.open.is_some(),
            can_toggle_filter: self.open.is_some(),
            can_import_list: can_change_database,
            can_open_database: can_change_database,
            can_dismiss_error: self.tab_error.is_some(),
            can_dismiss_save_error: self.save_error.is_some(),
            clock_running: waiting && self.started_at.is_some(),
        }
    }

    fn tab_phase(&self) -> PuzzleTabPhase {
        if self.loading_open {
            return PuzzleTabPhase::Opening;
        }
        if self.loading_delete {
            return PuzzleTabPhase::Deleting;
        }
        let Some(open) = &self.open else {
            return PuzzleTabPhase::NoDatabase;
        };
        match open.session.state() {
            PuzzleState::Waiting(_) | PuzzleState::Solved(_) | PuzzleState::Failed(_) => {
                PuzzleTabPhase::Solving
            }
            PuzzleState::Ended(EndReason::FilterChanged) if self.last_attempt.is_some() => {
                PuzzleTabPhase::Solving
            }
            PuzzleState::Ended(reason) => PuzzleTabPhase::Ended(*reason),
        }
    }

    fn snapshot_elapsed_ms(&self) -> u64 {
        let Some(open) = &self.open else {
            return 0;
        };
        if matches!(open.session.state(), PuzzleState::Waiting(_)) {
            return duration_ms(self.elapsed_at(self.last_now));
        }
        self.last_elapsed_ms
    }

    fn board_snapshot(&self, phase: PuzzleTabPhase) -> Option<PuzzleBoardSnapshot> {
        if !matches!(phase, PuzzleTabPhase::Solving) {
            return None;
        }
        if let Some(open) = &self.open
            && let Some(attempt) = open.session.state().attempt()
        {
            return Some(self.describe_attempt(attempt));
        }
        self.last_attempt
            .as_ref()
            .map(|attempt| self.describe_attempt(attempt))
    }

    fn describe_attempt(&self, attempt: &Attempt) -> PuzzleBoardSnapshot {
        let outcome = self.attempt_outcome(attempt);
        let shown = self.display_position(attempt);
        let (hint_piece, hint_target) = self.hint_squares(attempt);
        let hidden = self.settings.hide_rating && outcome.is_none();
        let solver = self.solver_side(attempt);
        let turn = shown.position.turn();
        PuzzleBoardSnapshot {
            id: attempt.puzzle().id.clone(),
            position: shown.position,
            last_move: shown.last_move,
            turn,
            solver,
            played: shown.played,
            hint: attempt.hint(),
            hint_piece,
            hint_target,
            outcome,
            verdict: self.verdict(),
            rating: (!hidden).then_some(attempt.puzzle().rating),
            themes: if hidden {
                Vec::new()
            } else {
                attempt.puzzle().themes.clone()
            },
            solution: Arc::new(attempt.line().ucis().to_vec()),
            solution_san: Arc::new(solution_san_tokens(attempt)),
            replaying: shown.replaying,
        }
    }

    fn attempt_outcome(&self, attempt: &Attempt) -> Option<PuzzleOutcome> {
        let open = self.open.as_ref()?;
        open.session
            .outcome_for(&attempt.puzzle().id)
            .or_else(|| open.session.state().outcome())
    }

    fn verdict(&self) -> Option<PuzzleVerdict> {
        let session = &self.open.as_ref()?.session;
        match session.state() {
            PuzzleState::Waiting(attempt) => attempt.retrying.then_some(PuzzleVerdict::TryAgain),
            PuzzleState::Failed(attempt) if attempt.hint() == HintStep::Solution => {
                Some(PuzzleVerdict::SolutionShown)
            }
            PuzzleState::Failed(_) => Some(PuzzleVerdict::WrongMove),
            PuzzleState::Solved(attempt) => {
                let counted = session.outcome_for(&attempt.puzzle().id);
                Some(if counted == Some(PuzzleOutcome::Failed) {
                    PuzzleVerdict::SolvedAfterFailure
                } else if attempt.helped {
                    PuzzleVerdict::SolvedWithHelp
                } else {
                    PuzzleVerdict::Solved
                })
            }
            PuzzleState::Ended(_) => None,
        }
    }

    fn solver_side(&self, attempt: &Attempt) -> Color {
        attempt
            .line()
            .position_after(1)
            .map(Position::turn)
            .unwrap_or(Color::White)
    }

    fn display_position(&self, attempt: &Attempt) -> ShownPosition {
        if let Some(cursor) = self.solution_cursor
            && let Some(position) = attempt.line().position_after(cursor)
        {
            let played = attempt
                .line()
                .ucis()
                .iter()
                .take(cursor)
                .map(|uci| PlayedMove { uci: uci.clone() })
                .collect();
            let last_move = cursor
                .checked_sub(1)
                .and_then(|index| attempt.line().move_at(index))
                .and_then(move_squares);
            return ShownPosition {
                position: position.clone(),
                played,
                last_move,
                replaying: Some(cursor),
            };
        }
        let last_move = attempt
            .played()
            .last()
            .and_then(|played| uci_squares(&played.uci));
        ShownPosition {
            position: attempt.position().clone(),
            played: attempt.played().to_vec(),
            last_move,
            replaying: None,
        }
    }

    fn hint_squares(&self, attempt: &Attempt) -> (Option<Square>, Option<Square>) {
        if !matches!(attempt.hint(), HintStep::Piece | HintStep::Target) {
            return (None, None);
        }
        let expected = attempt.line().move_at(attempt.played().len());
        let from = expected.and_then(Move::from);
        match attempt.hint() {
            HintStep::Piece => (from, None),
            HintStep::Target => (from, expected.map(Move::to)),
            _ => (None, None),
        }
    }
}

fn move_squares(mv: Move) -> Option<(Square, Square)> {
    Some((mv.from()?, mv.to()))
}

fn solution_san_tokens(attempt: &Attempt) -> Vec<String> {
    let line = attempt.line();
    let mut position = line.start_position().clone();
    let mut side = position.turn();
    let mut number = position.fullmoves().get();
    let mut tokens = Vec::with_capacity(line.len());
    for index in 0..line.len() {
        let Some(mv) = line.move_at(index) else {
            break;
        };
        let san = SanPlus::from_move(position.clone(), mv).to_string();
        let token = match side {
            Color::White => format!("{number}. {san}"),
            Color::Black if index == 0 => format!("{number}... {san}"),
            Color::Black => san,
        };
        tokens.push(token);
        let Ok(next) = position.clone().play(mv) else {
            break;
        };
        position = next;
        if side == Color::Black {
            number = number.saturating_add(1);
        }
        side = match side {
            Color::White => Color::Black,
            Color::Black => Color::White,
        };
    }
    tokens
}

pub(super) fn uci_squares(uci: &str) -> Option<(Square, Square)> {
    let bytes = uci.as_bytes();
    if bytes.len() < 4 {
        return None;
    }
    let from = Square::from_ascii(bytes.get(0..2)?).ok()?;
    let to = Square::from_ascii(bytes.get(2..4)?).ok()?;
    Some((from, to))
}
