//! Translates puzzle import failures into what happened and what to do next.

use kingfisher_app::allow_network::RequestError;
use kingfisher_app::import_puzzles::ImportPuzzlesError;

use crate::report_problem::{Problem, request_problem};
use crate::translate_text::{Language, tr, tr_args};

pub(crate) struct ImportProblem {
    pub(crate) message: String,
    pub(crate) action: &'static str,
}

pub(crate) fn import_problem(language: Language, error: &ImportPuzzlesError) -> ImportProblem {
    let (message, action) = match error {
        ImportPuzzlesError::InvalidTarget => (
            tr!(language, "import.error.invalid_target").to_owned(),
            tr!(language, "import.action.choose_files"),
        ),
        ImportPuzzlesError::SourceNotFound(path) => (
            tr_args!(language, "import.error.source_missing", "path" => path.display().to_string()),
            tr!(language, "import.action.choose_source"),
        ),
        ImportPuzzlesError::SourceUnreadable(path) => (
            tr_args!(language, "import.error.source_unreadable", "path" => path.display().to_string()),
            tr!(language, "import.action.check_source"),
        ),
        ImportPuzzlesError::DamagedSource(path) => (
            tr_args!(language, "import.error.damaged", "path" => path.display().to_string()),
            tr!(language, "import.action.choose_source"),
        ),
        ImportPuzzlesError::NoPuzzles(path) => (
            tr_args!(language, "import.error.no_puzzles", "path" => path.display().to_string()),
            tr!(language, "import.action.choose_source"),
        ),
        ImportPuzzlesError::AlreadyExists(path) => (
            tr_args!(language, "import.error.exists", "path" => path.display().to_string()),
            tr!(language, "import.action.choose_other"),
        ),
        ImportPuzzlesError::MissingFolder(path) => (
            tr_args!(language, "import.error.folder_missing", "path" => path.display().to_string()),
            tr!(language, "import.action.choose_other"),
        ),
        ImportPuzzlesError::ReadOnlyFolder(path) => (
            tr_args!(language, "import.error.read_only", "path" => path.display().to_string()),
            tr!(language, "import.action.choose_other"),
        ),
        ImportPuzzlesError::DiskFull(path) => (
            tr_args!(language, "import.error.disk_full", "path" => path.display().to_string()),
            tr!(language, "import.action.free_space"),
        ),
        ImportPuzzlesError::Download(error) => return download_problem(language, error),
        ImportPuzzlesError::Cancelled => (
            tr!(language, "import.error.cancelled").to_owned(),
            tr!(language, "import.action.retry"),
        ),
        ImportPuzzlesError::DatabaseFailed(detail) => (
            tr_args!(language, "import.error.database", "detail" => detail.clone()),
            tr!(language, "import.action.retry"),
        ),
    };
    ImportProblem { message, action }
}

fn download_problem(language: Language, error: &RequestError) -> ImportProblem {
    let Problem {
        message, action, ..
    } = request_problem(language, error);
    ImportProblem { message, action }
}
