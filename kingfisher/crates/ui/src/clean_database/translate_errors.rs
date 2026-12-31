//! Translated messages and next steps for failed changes.

use kingfisher_app::clean_database::CleanDatabaseError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

/// What went wrong while games were deleted or a database was cleaned up.
pub(crate) fn error_problem(language: Language, error: &CleanDatabaseError) -> Problem {
    let (message, action) = match error {
        CleanDatabaseError::NotFound => (
            tr!(language, "db.error.not_found"),
            tr!(language, "db.action.check_location"),
        ),
        CleanDatabaseError::InUse => (
            tr!(language, "db.error.in_use"),
            tr!(language, "db.action.finish_use"),
        ),
        CleanDatabaseError::NotUsable => (
            tr!(language, "clean.error.not_usable"),
            tr!(language, "clean.action.not_usable"),
        ),
        CleanDatabaseError::ReadOnly => (
            tr!(language, "clean.error.read_only"),
            tr!(language, "clean.action.read_only"),
        ),
        CleanDatabaseError::DiskFull => (
            tr!(language, "clean.error.disk_full"),
            tr!(language, "clean.action.disk_full"),
        ),
        CleanDatabaseError::Cancelled => (
            tr!(language, "db.error.cancelled"),
            tr!(language, "db.action.retry"),
        ),
        CleanDatabaseError::Failed(_) => (
            tr!(language, "clean.error.failed"),
            tr!(language, "clean.action.failed"),
        ),
    };
    Problem::new(message, action)
}
