//! Translated messages and next steps for export failures.

use kingfisher_app::export_games::ExportGamesError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

pub(super) fn error_problem(language: Language, error: &ExportGamesError) -> Problem {
    match error {
        ExportGamesError::InvalidTarget => Problem::new(
            tr!(language, "export.error.invalid_target"),
            tr!(language, "export.action.choose_target"),
        ),
        ExportGamesError::TargetReadOnly(_) => Problem::new(
            tr!(language, "export.error.target_read_only"),
            tr!(language, "export.action.check_target"),
        ),
        ExportGamesError::GameNotFound(_) => Problem::new(
            tr!(language, "export.error.game_not_found"),
            tr!(language, "export.action.retry"),
        ),
        ExportGamesError::Failed(_) => Problem::new(
            tr!(language, "export.error.failed"),
            tr!(language, "export.action.check_target"),
        ),
        other => common_problem(language, other),
    }
}

fn common_problem(language: Language, error: &ExportGamesError) -> Problem {
    let (message, action) = match error {
        ExportGamesError::DatabaseNotFound(_) => (
            tr!(language, "db.error.not_found"),
            tr!(language, "db.action.check_location"),
        ),
        ExportGamesError::NotADatabase(_) => (
            tr!(language, "db.error.not_a_database"),
            tr!(language, "db.action.choose_database"),
        ),
        ExportGamesError::EmptyDatabaseFile(_) => (
            tr!(language, "db.error.empty_database"),
            tr!(language, "db.action.recreate_database"),
        ),
        ExportGamesError::OlderFormat(_) => (
            tr!(language, "db.error.older_format"),
            tr!(language, "db.action.import_old"),
        ),
        ExportGamesError::Locked(_) => (
            tr!(language, "db.error.locked"),
            tr!(language, "db.action.close_other_program"),
        ),
        ExportGamesError::ReadOnlyFolder(_) => (
            tr!(language, "db.error.read_only"),
            tr!(language, "db.action.check_permissions"),
        ),
        ExportGamesError::DiskFull(_) => (
            tr!(language, "db.error.disk_full"),
            tr!(language, "db.action.free_space"),
        ),
        ExportGamesError::Cancelled => (
            tr!(language, "db.error.cancelled"),
            tr!(language, "db.action.retry"),
        ),
        _ => (
            tr!(language, "export.error.failed"),
            tr!(language, "export.action.check_target"),
        ),
    };
    Problem::new(message, action)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::translate_text::Language;

    use super::*;

    fn errors() -> Vec<ExportGamesError> {
        vec![
            ExportGamesError::InvalidTarget,
            ExportGamesError::DatabaseNotFound(PathBuf::from("/tmp/a.duckdb")),
            ExportGamesError::NotADatabase(PathBuf::from("/tmp/a.duckdb")),
            ExportGamesError::EmptyDatabaseFile(PathBuf::from("/tmp/a.duckdb")),
            ExportGamesError::OlderFormat(PathBuf::from("/tmp/a.duckdb")),
            ExportGamesError::Locked(PathBuf::from("/tmp/a.duckdb")),
            ExportGamesError::ReadOnlyFolder(PathBuf::from("/tmp/a.duckdb")),
            ExportGamesError::TargetReadOnly(PathBuf::from("/tmp/a.pgn")),
            ExportGamesError::DiskFull(PathBuf::from("/tmp/a.pgn")),
            ExportGamesError::GameNotFound(kingfisher_app::export_games::GameId(4)),
            ExportGamesError::Cancelled,
            ExportGamesError::Failed("technical detail".into()),
        ]
    }

    #[test]
    fn every_export_error_becomes_a_translated_problem() {
        for error in errors() {
            for language in [Language::English, Language::German] {
                let problem = error_problem(language, &error);
                assert!(!problem.message.trim().is_empty());
                assert!(!problem.action.trim().is_empty());
            }
        }
        let detailed = error_problem(
            Language::English,
            &ExportGamesError::Failed("technical detail".into()),
        );
        assert!(!detailed.message.contains("technical detail"));
        let fallback = common_problem(Language::English, &ExportGamesError::InvalidTarget);
        assert!(!fallback.message.is_empty());
        let german = error_problem(Language::German, &ExportGamesError::InvalidTarget);
        assert!(german.message.contains("Exportpfad"));
    }
}
