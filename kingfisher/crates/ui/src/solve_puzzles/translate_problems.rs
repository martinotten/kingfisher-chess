//! Translates puzzle flow failures into what happened and what to do next.

use kingfisher_app::solve_puzzles::SolvePuzzlesError;

use crate::translate_text::{Language, tr, tr_args};

pub(crate) struct PuzzleProblem {
    pub(crate) message: String,
    pub(crate) action: &'static str,
}

pub(crate) fn solve_problem(language: Language, error: &SolvePuzzlesError) -> PuzzleProblem {
    if let Some(problem) = path_problem(language, error) {
        return problem;
    }
    if let Some(problem) = state_problem(language, error) {
        return problem;
    }
    move_problem(language, error)
}

fn path_problem(language: Language, error: &SolvePuzzlesError) -> Option<PuzzleProblem> {
    let (message, action) = match error {
        SolvePuzzlesError::DatabaseNotFound(path) => (
            tr_args!(language, "solve.error.database_missing", "path" => path.display().to_string()),
            tr!(language, "solve.action.choose_database"),
        ),
        SolvePuzzlesError::NotADatabase(path) => (
            tr_args!(language, "solve.error.not_database", "path" => path.display().to_string()),
            tr!(language, "solve.action.choose_database"),
        ),
        SolvePuzzlesError::LegacyDatabase(path) => (
            tr_args!(language, "solve.error.legacy", "path" => path.display().to_string()),
            tr!(language, "solve.action.import_new"),
        ),
        SolvePuzzlesError::Locked(path) => (
            tr_args!(language, "solve.error.locked", "path" => path.display().to_string()),
            tr!(language, "solve.action.close_other"),
        ),
        SolvePuzzlesError::ReadOnlyFolder(path) => (
            tr_args!(language, "solve.error.read_only", "path" => path.display().to_string()),
            tr!(language, "solve.action.choose_writable"),
        ),
        SolvePuzzlesError::DiskFull(path) => (
            tr_args!(language, "solve.error.disk_full", "path" => path.display().to_string()),
            tr!(language, "solve.action.free_space"),
        ),
        SolvePuzzlesError::SessionStorage(path) => (
            tr_args!(language, "solve.error.session_storage", "path" => path.display().to_string()),
            tr!(language, "solve.action.check_folder"),
        ),
        _ => return None,
    };
    Some(PuzzleProblem { message, action })
}

fn state_problem(language: Language, error: &SolvePuzzlesError) -> Option<PuzzleProblem> {
    let (message, action) = match error {
        SolvePuzzlesError::NoDatabase => (
            tr!(language, "solve.error.no_database").to_owned(),
            tr!(language, "solve.action.open_database"),
        ),
        SolvePuzzlesError::InvalidSettings => (
            tr!(language, "solve.error.invalid_settings").to_owned(),
            tr!(language, "solve.action.fix_filter"),
        ),
        SolvePuzzlesError::NewerDatabase { version } => (
            tr_args!(language, "solve.error.newer", "version" => version.to_string()),
            tr!(language, "solve.action.update_app"),
        ),
        SolvePuzzlesError::DatabaseFailed(detail) => (
            tr_args!(language, "solve.error.database_failed", "detail" => detail.clone()),
            tr!(language, "solve.action.retry"),
        ),
        SolvePuzzlesError::SessionFailed(detail) => (
            tr_args!(language, "solve.error.session_failed", "detail" => detail.clone()),
            tr!(language, "solve.action.retry"),
        ),
        SolvePuzzlesError::SettingsStorage(detail) => (
            tr_args!(language, "solve.error.settings_storage", "detail" => detail.clone()),
            tr!(language, "solve.action.check_store"),
        ),
        _ => return None,
    };
    Some(PuzzleProblem { message, action })
}

fn move_problem(language: Language, error: &SolvePuzzlesError) -> PuzzleProblem {
    let (message, action) = match error {
        SolvePuzzlesError::IllegalMove => (
            tr!(language, "solve.error.illegal_move").to_owned(),
            tr!(language, "solve.action.legal_move"),
        ),
        SolvePuzzlesError::NotWaiting => (
            tr!(language, "solve.error.not_waiting").to_owned(),
            tr!(language, "solve.action.next_or_replay"),
        ),
        SolvePuzzlesError::NoPuzzle => (
            tr!(language, "solve.error.no_puzzle").to_owned(),
            tr!(language, "solve.action.next"),
        ),
        SolvePuzzlesError::InvalidPuzzle => (
            tr!(language, "solve.error.invalid_puzzle").to_owned(),
            tr!(language, "solve.action.next"),
        ),
        _ => (
            tr!(language, "solve.error.cancelled").to_owned(),
            tr!(language, "solve.action.retry"),
        ),
    };
    PuzzleProblem { message, action }
}
