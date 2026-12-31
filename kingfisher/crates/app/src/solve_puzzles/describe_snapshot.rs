//! Building the immutable snapshot drawn by the puzzle view.

use std::sync::Arc;

use shakmaty::{Color, Move, Position, Square};

use super::SolvePuzzles;
use super::apply_action::WRONG_MOVE_MS;
use super::describe_session::{Attempt, EndReason, HintStep, PlayedMove, PuzzleState};

struct ShownPosition {
    position: shakmaty::Chess,
    played: Vec<PlayedMove>,
    last_move: Option<(Square, Square)>,
    replaying: Option<usize>,
}
use super::describe_tab::{PuzzleBoardSnapshot, PuzzleSnapshot, PuzzleTabPhase, duration_ms};

impl SolvePuzzles {
    /// The complete immutable value the view draws for the current tab.
    pub fn snapshot(&self) -> Arc<PuzzleSnapshot> {
        let phase = self.tab_phase();
        let board = self.board_snapshot(phase);
        let progress = self
            .open
            .as_ref()
            .map(|open| open.session.progress())
            .unwrap_or_default();
        let history = self
            .open
            .as_ref()
            .map(|open| open.session.history().to_vec())
            .unwrap_or_default();
        let filter = self
            .open
            .as_ref()
            .map(|open| open.session.filter().clone())
            .unwrap_or_else(|| self.settings.filter());
        let analysis_pgn = self
            .current()
            .and_then(|puzzle| super::write_puzzle_pgn::build_puzzle_pgn(puzzle).ok());
        Arc::new(PuzzleSnapshot {
            database: self.open.as_ref().map(|open| open.database.clone()),
            info: self.open.as_ref().map(|open| open.info.clone()),
            settings: self.settings.clone(),
            filter,
            phase,
            board,
            progress,
            history: Arc::new(history),
            error: self.tab_error.clone(),
            save_error: self.save_error.clone(),
            notice: self.open.as_ref().and_then(|open| open.notice.clone()),
            loading_open: self.loading_open,
            loading_next: self.loading_next,
            loading_delete: self.loading_delete,
            opponent_moving: self.opponent_moving,
            queued_move: self.queued_move.clone(),
            wrong_move_pending: self.wrong_move_at.is_some(),
            takeback_at_ms: self.wrong_move_at.map(|at| duration_ms(at + WRONG_MOVE_MS)),
            save_pending: self.is_session_pending(),
            can_retry_save: self.save_error.is_some(),
            elapsed_ms: self.snapshot_elapsed_ms(),
            now_ms: duration_ms(self.last_now),
            save_deadline_ms: self.session_save_deadline().map(duration_ms),
            save_retry_at_ms: self.save_retry_at.map(duration_ms),
            analysis_pgn,
        })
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
            rating: (!hidden).then_some(attempt.puzzle().rating),
            themes: if hidden {
                Vec::new()
            } else {
                attempt.puzzle().themes.clone()
            },
            solution: Arc::new(attempt.line().ucis().to_vec()),
            replaying: shown.replaying,
        }
    }

    fn attempt_outcome(&self, attempt: &Attempt) -> Option<super::PuzzleOutcome> {
        let open = self.open.as_ref()?;
        match open.session.state() {
            PuzzleState::Waiting(_) => None,
            PuzzleState::Solved(_) | PuzzleState::Failed(_) => open.session.state().outcome(),
            PuzzleState::Ended(_) => open.session.outcome_for(&attempt.puzzle().id),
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

pub(super) fn uci_squares(uci: &str) -> Option<(Square, Square)> {
    let bytes = uci.as_bytes();
    if bytes.len() < 4 {
        return None;
    }
    let from = Square::from_ascii(bytes.get(0..2)?).ok()?;
    let to = Square::from_ascii(bytes.get(2..4)?).ok()?;
    Some((from, to))
}
