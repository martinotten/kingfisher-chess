//! Translated messages and next steps for game search failures.

use kingfisher_app::find_games::FindGamesError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

pub(super) fn error_problem(language: Language, error: &FindGamesError) -> Problem {
    match error {
        FindGamesError::InvalidTarget => Problem::new(
            tr!(language, "find.error.invalid_target"),
            tr!(language, "find.action.check_path"),
        ),
        FindGamesError::InvalidPageSize { .. } => Problem::new(
            tr!(language, "find.error.invalid_page_size"),
            tr!(language, "find.action.reload"),
        ),
        FindGamesError::InvalidFilter(_) => Problem::new(
            tr!(language, "find.error.invalid_filter"),
            tr!(language, "find.action.check_filter"),
        ),
        FindGamesError::InvalidCondition(_) => Problem::new(
            tr!(language, "find.error.invalid_condition"),
            tr!(language, "find.action.check_condition"),
        ),
        FindGamesError::EmptySearchText => Problem::new(
            tr!(language, "find.error.empty_search_text"),
            tr!(language, "find.action.enter_search"),
        ),
        FindGamesError::GameNotFound(id) => Problem::new(
            tr_args!(language, "find.error.game_not_found", "id" => id.0.to_string()),
            tr!(language, "find.action.reload"),
        ),
        other => common_problem(language, other),
    }
}

fn common_problem(language: Language, error: &FindGamesError) -> Problem {
    let (message, action) = match error {
        FindGamesError::DatabaseNotFound(_) => (
            tr!(language, "db.error.not_found"),
            tr!(language, "db.action.check_location"),
        ),
        FindGamesError::NotADatabase(_) => (
            tr!(language, "db.error.not_a_database"),
            tr!(language, "db.action.choose_database"),
        ),
        FindGamesError::EmptyDatabaseFile(_) => (
            tr!(language, "db.error.empty_database"),
            tr!(language, "db.action.recreate_database"),
        ),
        FindGamesError::OlderFormat(_) => (
            tr!(language, "db.error.older_format"),
            tr!(language, "db.action.import_old"),
        ),
        FindGamesError::Locked(_) => (
            tr!(language, "db.error.locked"),
            tr!(language, "db.action.close_other_program"),
        ),
        FindGamesError::ReadOnlyFolder(_) => (
            tr!(language, "db.error.read_only"),
            tr!(language, "db.action.check_permissions"),
        ),
        FindGamesError::DiskFull(_) => (
            tr!(language, "db.error.disk_full"),
            tr!(language, "db.action.free_space"),
        ),
        FindGamesError::Cancelled => (
            tr!(language, "db.error.cancelled"),
            tr!(language, "db.action.retry"),
        ),
        _ => (
            tr!(language, "db.error.database_failed"),
            tr!(language, "find.action.check_database"),
        ),
    };
    Problem::new(message, action)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kingfisher_app::filter_games::FilterError;
    use kingfisher_app::find_games::GameId;

    use super::*;

    fn errors() -> Vec<FindGamesError> {
        vec![
            FindGamesError::InvalidTarget,
            FindGamesError::InvalidPageSize { max: 100 },
            FindGamesError::InvalidFilter(FilterError::EmptyPlayerFilter),
            FindGamesError::InvalidCondition(FilterError::EmptySteps),
            FindGamesError::EmptySearchText,
            FindGamesError::GameNotFound(GameId(7)),
            FindGamesError::DatabaseNotFound(PathBuf::from("/tmp/a")),
            FindGamesError::NotADatabase(PathBuf::from("/tmp/a")),
            FindGamesError::EmptyDatabaseFile(PathBuf::from("/tmp/a")),
            FindGamesError::OlderFormat(PathBuf::from("/tmp/a")),
            FindGamesError::Locked(PathBuf::from("/tmp/a")),
            FindGamesError::ReadOnlyFolder(PathBuf::from("/tmp/a")),
            FindGamesError::DiskFull(PathBuf::from("/tmp/a")),
            FindGamesError::Cancelled,
            FindGamesError::DatabaseFailed("technical detail".into()),
        ]
    }

    #[test]
    fn every_find_error_becomes_a_translated_problem() {
        for error in errors() {
            for language in [Language::English, Language::German] {
                let problem = error_problem(language, &error);
                assert!(!problem.message.trim().is_empty());
                assert!(!problem.action.trim().is_empty());
            }
        }
        let detailed = error_problem(
            Language::English,
            &FindGamesError::DatabaseFailed("technical detail".into()),
        );
        assert!(!detailed.message.contains("technical detail"));
        assert!(!detailed.action.contains("technical detail"));
        let fallback = common_problem(Language::English, &FindGamesError::InvalidTarget);
        assert!(!fallback.message.is_empty());
        let german = error_problem(Language::German, &FindGamesError::EmptySearchText);
        assert!(german.message.contains("Spieler"));
    }
}
