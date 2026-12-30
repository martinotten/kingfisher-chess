//! Translated messages and next steps for rejected edits.

use kingfisher_app::edit_game::{EditGameError, FenProblem};
use kingfisher_domain::edit_tree::EditError;
use kingfisher_domain::game_tree::TreeError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

/// Describes an [`EditGameError`] for the error notice.
pub(super) fn edit_error_problem(language: Language, error: &EditGameError) -> Problem {
    match error {
        EditGameError::Edit(edit) => edit_problem(language, edit),
        EditGameError::FenProblem(problem) => Problem::new(
            fen_message(language, *problem),
            tr!(language, "edit.error.action.check_fen"),
        ),
        EditGameError::IllegalPosition(_) => Problem::new(
            tr!(language, "edit.error.illegal_position"),
            tr!(language, "edit.error.action.check_position"),
        ),
        EditGameError::InvalidFullmove => Problem::new(
            tr!(language, "edit.error.invalid_fullmove"),
            tr!(language, "edit.error.action.check_fullmove"),
        ),
    }
}

fn edit_problem(language: Language, error: &EditError) -> Problem {
    match error {
        EditError::UnknownNode(_) => Problem::new(
            tr!(language, "edit.error.unknown_node"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        EditError::RootNotRemovable => Problem::new(
            tr!(language, "edit.error.root"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        EditError::Tree(tree) => tree_problem(language, tree),
        EditError::InvalidChildren => Problem::new(
            tr!(language, "edit.error.child_order"),
            tr!(language, "edit.error.action.retry"),
        ),
        EditError::InvalidTagName(_) => Problem::new(
            tr!(language, "edit.error.invalid_tag_name"),
            tr!(language, "edit.error.action.tag_name"),
        ),
        EditError::InvalidTagValue(_) => Problem::new(
            tr!(language, "edit.error.invalid_tag_value"),
            tr!(language, "edit.error.action.retry"),
        ),
        EditError::StartTag => Problem::new(
            tr!(language, "edit.error.start_tag"),
            tr!(language, "edit.error.action.setup"),
        ),
    }
}

fn tree_problem(language: Language, error: &TreeError) -> Problem {
    match error {
        TreeError::UnknownNode(_) => Problem::new(
            tr!(language, "edit.error.unknown_node"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        TreeError::RootNotRemovable => Problem::new(
            tr!(language, "edit.error.root"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        TreeError::IllegalStep(_) => Problem::new(
            tr!(language, "edit.error.illegal_step"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        TreeError::InvalidFen(_) => Problem::new(
            tr!(language, "edit.error.invalid_fen"),
            tr!(language, "edit.error.action.check_fen"),
        ),
        TreeError::BranchConflict => Problem::new(
            tr!(language, "edit.error.branch_conflict"),
            tr!(language, "edit.error.action.retry"),
        ),
        TreeError::InvalidChildOrder => Problem::new(
            tr!(language, "edit.error.child_order"),
            tr!(language, "edit.error.action.retry"),
        ),
        TreeError::IncompatiblePosition => Problem::new(
            tr!(language, "edit.error.incompatible"),
            tr!(language, "edit.error.action.choose_move"),
        ),
    }
}

fn fen_message(language: Language, problem: FenProblem) -> &'static str {
    match problem {
        FenProblem::InvalidFen => tr!(language, "edit.error.invalid_fen"),
        FenProblem::InvalidBoard => tr!(language, "edit.error.fen_board"),
        FenProblem::InvalidPocket => tr!(language, "edit.error.fen_pocket"),
        FenProblem::InvalidTurn => tr!(language, "edit.error.fen_turn"),
        FenProblem::InvalidCastling => tr!(language, "edit.error.fen_castling"),
        FenProblem::InvalidEnPassantSquare => tr!(language, "edit.error.fen_en_passant"),
        FenProblem::InvalidRemainingChecks => tr!(language, "edit.error.fen_checks"),
        FenProblem::InvalidHalfmoveClock => tr!(language, "edit.error.fen_halfmove"),
        FenProblem::InvalidFullmoves => tr!(language, "edit.error.fen_fullmoves"),
    }
}
