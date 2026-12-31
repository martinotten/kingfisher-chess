//! Translated messages and next steps for rejected edits.

use kingfisher_domain::edit_tree::EditError;
use kingfisher_domain::game_tree::TreeError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

/// Describes a refused edit for the error notice.
pub(super) fn edit_error_problem(language: Language, error: &EditError) -> Problem {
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

#[cfg(test)]
mod tests {
    use super::*;
    use kingfisher_domain::game_tree::{NodeId, Step, TreeError};

    fn edit_errors() -> Vec<EditError> {
        vec![
            EditError::UnknownNode(NodeId::root()),
            EditError::RootNotRemovable,
            EditError::Tree(TreeError::UnknownNode(NodeId::root())),
            EditError::Tree(TreeError::RootNotRemovable),
            EditError::Tree(TreeError::IllegalStep(Step::Null)),
            EditError::Tree(TreeError::InvalidFen("bad".into())),
            EditError::Tree(TreeError::BranchConflict),
            EditError::Tree(TreeError::InvalidChildOrder),
            EditError::Tree(TreeError::IncompatiblePosition),
            EditError::InvalidChildren,
            EditError::InvalidTagName("bad".into()),
            EditError::InvalidTagValue("bad".into()),
            EditError::StartTag,
        ]
    }

    #[test]
    fn every_refused_edit_translates_to_a_message_and_action() {
        for error in edit_errors() {
            let problem = edit_error_problem(Language::English, &error);
            assert!(!problem.message.is_empty());
            assert!(!problem.action.is_empty());
        }
    }
}
