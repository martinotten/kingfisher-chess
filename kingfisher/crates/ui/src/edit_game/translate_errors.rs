//! Translated messages and next steps for rejected edits.

use kingfisher_app::edit_game::{EditGameError, FenProblem};
use kingfisher_domain::edit_tree::EditError;
use kingfisher_domain::game_tree::TreeError;

use crate::translate_text::{Language, tr};

/// A translated failure message with one concrete next step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct EditProblem {
    /// What went wrong.
    pub message: &'static str,
    /// What the user can do next.
    pub action: &'static str,
}

impl EditProblem {
    fn new(message: &'static str, action: &'static str) -> Self {
        Self { message, action }
    }
}

/// Describes an [`EditGameError`] for the error notice.
pub(super) fn edit_error_problem(language: Language, error: &EditGameError) -> EditProblem {
    match error {
        EditGameError::Edit(edit) => edit_problem(language, edit),
        EditGameError::FenProblem(problem) => EditProblem::new(
            fen_message(language, *problem),
            tr!(language, "edit.error.action.check_fen"),
        ),
        EditGameError::IllegalPosition(_) => EditProblem::new(
            tr!(language, "edit.error.illegal_position"),
            tr!(language, "edit.error.action.check_position"),
        ),
        EditGameError::InvalidFullmove => EditProblem::new(
            tr!(language, "edit.error.invalid_fullmove"),
            tr!(language, "edit.error.action.check_fullmove"),
        ),
    }
}

fn edit_problem(language: Language, error: &EditError) -> EditProblem {
    match error {
        EditError::UnknownNode(_) => EditProblem::new(
            tr!(language, "edit.error.unknown_node"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        EditError::RootNotRemovable => EditProblem::new(
            tr!(language, "edit.error.root"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        EditError::Tree(tree) => tree_problem(language, tree),
        EditError::InvalidChildren => EditProblem::new(
            tr!(language, "edit.error.child_order"),
            tr!(language, "edit.error.action.retry"),
        ),
        EditError::InvalidTagName(_) => EditProblem::new(
            tr!(language, "edit.error.invalid_tag_name"),
            tr!(language, "edit.error.action.tag_name"),
        ),
        EditError::InvalidTagValue(_) => EditProblem::new(
            tr!(language, "edit.error.invalid_tag_value"),
            tr!(language, "edit.error.action.retry"),
        ),
        EditError::StartTag => EditProblem::new(
            tr!(language, "edit.error.start_tag"),
            tr!(language, "edit.error.action.setup"),
        ),
    }
}

fn tree_problem(language: Language, error: &TreeError) -> EditProblem {
    match error {
        TreeError::UnknownNode(_) => EditProblem::new(
            tr!(language, "edit.error.unknown_node"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        TreeError::RootNotRemovable => EditProblem::new(
            tr!(language, "edit.error.root"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        TreeError::IllegalStep(_) => EditProblem::new(
            tr!(language, "edit.error.illegal_step"),
            tr!(language, "edit.error.action.choose_move"),
        ),
        TreeError::InvalidFen(_) => EditProblem::new(
            tr!(language, "edit.error.invalid_fen"),
            tr!(language, "edit.error.action.check_fen"),
        ),
        TreeError::BranchConflict => EditProblem::new(
            tr!(language, "edit.error.branch_conflict"),
            tr!(language, "edit.error.action.retry"),
        ),
        TreeError::InvalidChildOrder => EditProblem::new(
            tr!(language, "edit.error.child_order"),
            tr!(language, "edit.error.action.retry"),
        ),
        TreeError::IncompatiblePosition => EditProblem::new(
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
