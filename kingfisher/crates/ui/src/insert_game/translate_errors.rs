//! Translated messages and next steps when a game could not be saved.

use kingfisher_app::insert_game::InsertGameError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

/// Why the game is not in the database and what helps.
pub(crate) fn error_problem(language: Language, error: &InsertGameError) -> Problem {
    let (message, action) = match error {
        InsertGameError::NotFound => (
            tr!(language, "db.error.not_found"),
            tr!(language, "insert.action.other_database"),
        ),
        InsertGameError::GameMissing => (
            tr!(language, "insert.error.game_missing"),
            tr!(language, "insert.action.other_database"),
        ),
        InsertGameError::NotUsable => (
            tr!(language, "clean.error.not_usable"),
            tr!(language, "clean.action.not_usable"),
        ),
        InsertGameError::InUse => (
            tr!(language, "db.error.in_use"),
            tr!(language, "db.action.finish_use"),
        ),
        InsertGameError::ReadOnly => (
            tr!(language, "clean.error.read_only"),
            tr!(language, "clean.action.read_only"),
        ),
        InsertGameError::DiskFull => (
            tr!(language, "db.error.disk_full"),
            tr!(language, "db.action.free_space"),
        ),
        InsertGameError::Interrupted => (
            tr!(language, "insert.error.not_saved"),
            tr!(language, "db.action.retry"),
        ),
        InsertGameError::Failed(_) => (
            tr!(language, "insert.error.not_saved"),
            tr!(language, "clean.action.failed"),
        ),
    };
    Problem::new(message, action)
}
