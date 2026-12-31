//! Translated messages and next steps for catalogue failures.

use kingfisher_app::browse_databases::ManageDatabasesError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

pub(super) fn error_problem(language: Language, error: &ManageDatabasesError) -> Problem {
    let (message, action) = match error {
        ManageDatabasesError::FolderUnreadable(_) => (
            tr!(language, "db.error.folder_unreadable"),
            tr!(language, "db.action.check_folder"),
        ),
        ManageDatabasesError::DatabaseUnreadable { .. } => (
            tr!(language, "db.error.database_unreadable"),
            tr!(language, "db.action.check_database"),
        ),
        ManageDatabasesError::InvalidName => (
            tr!(language, "db.error.invalid_name"),
            tr!(language, "db.action.valid_name"),
        ),
        ManageDatabasesError::AlreadyExists(_) => (
            tr!(language, "db.error.already_exists"),
            tr!(language, "db.action.choose_other_name"),
        ),
        ManageDatabasesError::NotFound(_) => (
            tr!(language, "db.error.not_found"),
            tr!(language, "db.action.check_location"),
        ),
        ManageDatabasesError::InUse(_) => (
            tr!(language, "db.error.in_use"),
            tr!(language, "db.action.finish_use"),
        ),
        ManageDatabasesError::TrashFailed(_) => (
            tr!(language, "db.error.trash_failed"),
            tr!(language, "db.action.check_trash"),
        ),
        ManageDatabasesError::File(_) => (
            tr!(language, "db.error.file_failed"),
            tr!(language, "db.action.check_folder_permissions"),
        ),
        ManageDatabasesError::Cancelled => (
            tr!(language, "db.error.cancelled"),
            tr!(language, "db.action.retry"),
        ),
    };
    Problem::new(message, action)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::translate_text::Language;

    use super::*;

    fn errors() -> Vec<ManageDatabasesError> {
        vec![
            ManageDatabasesError::FolderUnreadable(PathBuf::from("/tmp")),
            ManageDatabasesError::DatabaseUnreadable {
                path: PathBuf::from("/tmp/a.duckdb"),
                reason: "technical detail".into(),
            },
            ManageDatabasesError::InvalidName,
            ManageDatabasesError::AlreadyExists(PathBuf::from("/tmp/a.duckdb")),
            ManageDatabasesError::NotFound(PathBuf::from("/tmp/a.duckdb")),
            ManageDatabasesError::InUse(PathBuf::from("/tmp/a.duckdb")),
            ManageDatabasesError::TrashFailed("technical detail".into()),
            ManageDatabasesError::File("technical detail".into()),
            ManageDatabasesError::Cancelled,
        ]
    }

    #[test]
    fn every_catalogue_error_becomes_a_translated_problem() {
        for error in errors() {
            for language in [Language::English, Language::German] {
                let problem = error_problem(language, &error);
                assert!(!problem.message.trim().is_empty());
                assert!(!problem.action.trim().is_empty());
                assert!(!problem.message.contains("technical detail"));
            }
        }
        let german = error_problem(Language::German, &ManageDatabasesError::InvalidName);
        assert!(german.action.contains("Namen"));
    }
}
