//! Translated messages and next steps for explorer failures.

use kingfisher_app::explore_position::ExplorePositionError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr};

pub(crate) fn error_problem(language: Language, error: &ExplorePositionError) -> Problem {
    match error {
        ExplorePositionError::InvalidTarget => Problem::new(
            tr!(language, "explore.error.invalid_target"),
            tr!(language, "explore.action.check_path"),
        ),
        ExplorePositionError::InvalidFilter(_) => Problem::new(
            tr!(language, "explore.error.invalid_filter"),
            tr!(language, "explore.action.check_filter"),
        ),
        ExplorePositionError::DatabaseFailed(_) => Problem::new(
            tr!(language, "explore.error.database_failed"),
            tr!(language, "explore.action.retry"),
        ),
        other => common_problem(language, other),
    }
}

fn common_problem(language: Language, error: &ExplorePositionError) -> Problem {
    let (message, action) = match error {
        ExplorePositionError::DatabaseNotFound(_) => (
            tr!(language, "db.error.not_found"),
            tr!(language, "explore.action.check_location"),
        ),
        ExplorePositionError::NotADatabase(_) => (
            tr!(language, "db.error.not_a_database"),
            tr!(language, "db.action.choose_database"),
        ),
        ExplorePositionError::EmptyDatabaseFile(_) => (
            tr!(language, "db.error.empty_database"),
            tr!(language, "db.action.recreate_database"),
        ),
        ExplorePositionError::OlderFormat(_) => (
            tr!(language, "db.error.older_format"),
            tr!(language, "db.action.import_old"),
        ),
        ExplorePositionError::Locked(_) => (
            tr!(language, "db.error.locked"),
            tr!(language, "db.action.close_other_program"),
        ),
        ExplorePositionError::ReadOnlyFolder(_) => (
            tr!(language, "db.error.read_only"),
            tr!(language, "db.action.check_permissions"),
        ),
        ExplorePositionError::DiskFull(_) => (
            tr!(language, "db.error.disk_full"),
            tr!(language, "db.action.free_space"),
        ),
        ExplorePositionError::Cancelled => (
            tr!(language, "db.error.cancelled"),
            tr!(language, "explore.action.retry"),
        ),
        _ => (
            tr!(language, "explore.error.database_failed"),
            tr!(language, "explore.action.retry"),
        ),
    };
    Problem::new(message, action)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kingfisher_app::filter_games::FilterError;

    use super::*;

    fn errors() -> Vec<ExplorePositionError> {
        vec![
            ExplorePositionError::InvalidTarget,
            ExplorePositionError::InvalidFilter(FilterError::EmptySteps),
            ExplorePositionError::DatabaseNotFound(PathBuf::from("/tmp/a")),
            ExplorePositionError::NotADatabase(PathBuf::from("/tmp/a")),
            ExplorePositionError::EmptyDatabaseFile(PathBuf::from("/tmp/a")),
            ExplorePositionError::OlderFormat(PathBuf::from("/tmp/a")),
            ExplorePositionError::Locked(PathBuf::from("/tmp/a")),
            ExplorePositionError::ReadOnlyFolder(PathBuf::from("/tmp/a")),
            ExplorePositionError::DiskFull(PathBuf::from("/tmp/a")),
            ExplorePositionError::Cancelled,
            ExplorePositionError::DatabaseFailed("technical detail".into()),
        ]
    }

    #[test]
    fn every_explore_error_becomes_a_translated_problem() {
        for error in errors() {
            for language in [Language::English, Language::German] {
                let problem = error_problem(language, &error);
                assert!(!problem.message.trim().is_empty());
                assert!(!problem.action.trim().is_empty());
            }
        }
        let detailed = error_problem(
            Language::English,
            &ExplorePositionError::DatabaseFailed("technical detail".into()),
        );
        assert!(!detailed.message.contains("technical detail"));
        let fallback = common_problem(Language::English, &ExplorePositionError::InvalidTarget);
        assert!(!fallback.message.is_empty());
        let german = error_problem(Language::German, &ExplorePositionError::InvalidTarget);
        assert!(german.message.contains("Datenbankpfad"));
    }
}
