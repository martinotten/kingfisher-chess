//! Translated messages and next steps for import failures.

use kingfisher_app::import_games::ImportGamesError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

pub(super) fn error_problem(language: Language, error: &ImportGamesError) -> Problem {
    match error {
        ImportGamesError::NoSources => Problem::new(
            tr!(language, "import.error.no_sources"),
            tr!(language, "import.action.choose_sources"),
        ),
        ImportGamesError::InvalidTarget => Problem::new(
            tr!(language, "manage.import.error.invalid_target"),
            tr!(language, "import.action.check_path"),
        ),
        ImportGamesError::SourceNotFound(_) => Problem::new(
            tr!(language, "import.error.source_not_found"),
            tr!(language, "import.action.check_sources"),
        ),
        ImportGamesError::SourceUnreadable(_) => Problem::new(
            tr!(language, "manage.import.error.source_unreadable"),
            tr!(language, "import.action.check_sources"),
        ),
        ImportGamesError::DamagedSource(_) => Problem::new(
            tr!(language, "import.error.damaged_source"),
            tr!(language, "import.action.replace_source"),
        ),
        ImportGamesError::NewerFormat { version } => Problem::new(
            tr_args!(language, "import.error.newer_format", "version" => version.to_string()),
            tr!(language, "import.action.use_database_version"),
        ),
        other => common_problem(language, other),
    }
}

fn common_problem(language: Language, error: &ImportGamesError) -> Problem {
    let (message, action) = match error {
        ImportGamesError::DatabaseNotFound(_) => (
            tr!(language, "db.error.not_found"),
            tr!(language, "db.action.check_location"),
        ),
        ImportGamesError::NotADatabase(_) => (
            tr!(language, "db.error.not_a_database"),
            tr!(language, "db.action.choose_database"),
        ),
        ImportGamesError::EmptyDatabaseFile(_) => (
            tr!(language, "db.error.empty_database"),
            tr!(language, "db.action.recreate_database"),
        ),
        ImportGamesError::OlderFormat(_) => (
            tr!(language, "db.error.older_format"),
            tr!(language, "db.action.import_old"),
        ),
        ImportGamesError::Locked(_) => (
            tr!(language, "db.error.locked"),
            tr!(language, "db.action.close_other_program"),
        ),
        ImportGamesError::ReadOnlyFolder(_) => (
            tr!(language, "db.error.read_only"),
            tr!(language, "db.action.check_permissions"),
        ),
        ImportGamesError::DiskFull(_) => (
            tr!(language, "db.error.disk_full"),
            tr!(language, "db.action.free_space"),
        ),
        ImportGamesError::Cancelled => (
            tr!(language, "db.error.cancelled"),
            tr!(language, "db.action.retry"),
        ),
        _ => (
            tr!(language, "import.error.database_failed"),
            tr!(language, "import.action.check_database"),
        ),
    };
    Problem::new(message, action)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::translate_text::Language;

    use super::*;

    fn errors() -> Vec<ImportGamesError> {
        vec![
            ImportGamesError::NoSources,
            ImportGamesError::InvalidTarget,
            ImportGamesError::SourceNotFound(PathBuf::from("/tmp/a.pgn")),
            ImportGamesError::SourceUnreadable(PathBuf::from("/tmp/a.pgn")),
            ImportGamesError::DamagedSource(PathBuf::from("/tmp/a.pgn")),
            ImportGamesError::DatabaseNotFound(PathBuf::from("/tmp/a.duckdb")),
            ImportGamesError::NotADatabase(PathBuf::from("/tmp/a.duckdb")),
            ImportGamesError::EmptyDatabaseFile(PathBuf::from("/tmp/a.duckdb")),
            ImportGamesError::OlderFormat(PathBuf::from("/tmp/a.duckdb")),
            ImportGamesError::NewerFormat { version: 9 },
            ImportGamesError::Locked(PathBuf::from("/tmp/a.duckdb")),
            ImportGamesError::ReadOnlyFolder(PathBuf::from("/tmp/a.duckdb")),
            ImportGamesError::DiskFull(PathBuf::from("/tmp/a.duckdb")),
            ImportGamesError::Cancelled,
            ImportGamesError::DatabaseFailed("technical detail".into()),
        ]
    }

    #[test]
    fn every_import_error_becomes_a_translated_problem() {
        for error in errors() {
            for language in [Language::English, Language::German] {
                let problem = error_problem(language, &error);
                assert!(!problem.message.trim().is_empty());
                assert!(!problem.action.trim().is_empty());
            }
        }
        let newer = error_problem(
            Language::English,
            &ImportGamesError::NewerFormat { version: 9 },
        );
        assert!(newer.message.contains('9'));
        let detailed = error_problem(
            Language::English,
            &ImportGamesError::DatabaseFailed("technical detail".into()),
        );
        assert!(!detailed.message.contains("technical detail"));
        let fallback = common_problem(Language::English, &ImportGamesError::NoSources);
        assert!(!fallback.message.is_empty());
        let german = error_problem(Language::German, &ImportGamesError::NoSources);
        assert!(german.message.contains("PGN"));
    }
}
