//! Translated messages and next steps for database creation failures.

use kingfisher_app::create_database::CreateDatabaseError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

pub(super) fn error_problem(language: Language, error: &CreateDatabaseError) -> Problem {
    let (message, action) = match error {
        CreateDatabaseError::InvalidTarget => (
            tr!(language, "create.error.invalid_target"),
            tr!(language, "create.action.check_target"),
        ),
        CreateDatabaseError::AlreadyExists(_) => (
            tr!(language, "db.error.already_exists"),
            tr!(language, "db.action.choose_other_name"),
        ),
        CreateDatabaseError::MissingFolder(_) => (
            tr!(language, "db.error.missing_folder"),
            tr!(language, "db.action.choose_existing_folder"),
        ),
        CreateDatabaseError::ReadOnlyFolder(_) => (
            tr!(language, "db.error.read_only"),
            tr!(language, "db.action.check_permissions"),
        ),
        CreateDatabaseError::DiskFull(_) => (
            tr!(language, "db.error.disk_full"),
            tr!(language, "db.action.free_space"),
        ),
        CreateDatabaseError::Cancelled => (
            tr!(language, "db.error.cancelled"),
            tr!(language, "db.action.retry"),
        ),
        CreateDatabaseError::Failed => (
            tr!(language, "create.error.failed"),
            tr!(language, "create.action.check_folder"),
        ),
    };
    Problem::new(message, action)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::translate_text::Language;

    use super::*;

    fn errors() -> Vec<CreateDatabaseError> {
        vec![
            CreateDatabaseError::InvalidTarget,
            CreateDatabaseError::AlreadyExists(PathBuf::from("/tmp/a.duckdb")),
            CreateDatabaseError::MissingFolder(PathBuf::from("/tmp")),
            CreateDatabaseError::ReadOnlyFolder(PathBuf::from("/tmp")),
            CreateDatabaseError::DiskFull(PathBuf::from("/tmp/a.duckdb")),
            CreateDatabaseError::Cancelled,
            CreateDatabaseError::Failed,
        ]
    }

    #[test]
    fn every_create_error_becomes_a_translated_problem() {
        for error in errors() {
            for language in [Language::English, Language::German] {
                let problem = error_problem(language, &error);
                assert!(!problem.message.trim().is_empty());
                assert!(!problem.action.trim().is_empty());
            }
        }
        let german = error_problem(Language::German, &CreateDatabaseError::Failed);
        assert!(german.message.contains("erstellt"));
    }
}
