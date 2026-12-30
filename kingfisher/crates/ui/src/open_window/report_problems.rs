//! Translates workspace failures into the shared problem notice.

use std::path::Path;

use kingfisher_app::analyse_position::AnalyseError;
use kingfisher_app::locate_game::TabIssue;
use kingfisher_app::open_game::OpenGameError;
use kingfisher_app::remember_choice::StoreError;
use kingfisher_app::restore_session::{RestoreNotice, RestoreSessionError, TabReport};
use kingfisher_app::save_game::SaveGameError;

use super::start_environment::{PromptError, StartupProblem};
use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

pub(super) fn path_text(path: &Path) -> String {
    path.display().to_string()
}

pub(super) fn open_error_problem(language: Language, error: &OpenGameError) -> Problem {
    match error {
        OpenGameError::NoGame => {
            open_input_problem(language, tr!(language, "open.error.no_game").to_owned())
        }
        OpenGameError::InvalidFen(text) => open_input_problem(
            language,
            tr_args!(language, "open.error.fen", "text" => text.clone()),
        ),
        OpenGameError::UnsupportedUrl(url) => open_input_problem(
            language,
            tr_args!(language, "open.error.url", "url" => url.clone()),
        ),
        OpenGameError::InvalidPath(text) => open_input_problem(
            language,
            tr_args!(language, "open.error.path", "path" => text.clone()),
        ),
        other => open_path_error(language, other),
    }
}

fn open_path_error(language: Language, error: &OpenGameError) -> Problem {
    match error {
        OpenGameError::NotFound(path) => path_problem(
            tr_args!(language, "open.error.not_found", "path" => path_text(path)),
            tr!(language, "open.action.choose_file"),
        ),
        OpenGameError::IsDirectory(path) => path_problem(
            tr_args!(language, "open.error.directory", "path" => path_text(path)),
            tr!(language, "open.action.choose_file"),
        ),
        OpenGameError::NotAFile(path) => path_problem(
            tr_args!(language, "open.error.not_file", "path" => path_text(path)),
            tr!(language, "open.action.choose_file"),
        ),
        OpenGameError::PermissionDenied(path) => path_problem(
            tr_args!(language, "open.error.denied", "path" => path_text(path)),
            tr!(language, "open.action.choose_file"),
        ),
        OpenGameError::TooLarge { path, size } => path_problem(
            tr_args!(language, "open.error.too_large", "path" => path_text(path), "size" => size.to_string()),
            tr!(language, "open.action.choose_file"),
        ),
        OpenGameError::Utf16(path) => path_problem(
            tr_args!(language, "open.error.utf16", "path" => path_text(path)),
            tr!(language, "open.action.choose_file"),
        ),
        OpenGameError::GameOutOfRange { index, count } => path_problem(
            tr_args!(
                language,
                "open.error.range",
                "index" => (index.saturating_add(1)).to_string(),
                "count" => count.to_string()
            ),
            tr!(language, "open.action.choose_game"),
        ),
        OpenGameError::Io { path, .. } => path_problem(
            tr_args!(language, "open.error.io", "path" => path_text(path)),
            tr!(language, "open.action.check_file"),
        ),
        OpenGameError::NoGame
        | OpenGameError::InvalidFen(_)
        | OpenGameError::UnsupportedUrl(_)
        | OpenGameError::InvalidPath(_) => path_problem(
            tr!(language, "open.error.no_game").to_owned(),
            tr!(language, "open.action.choose_file"),
        ),
    }
}

fn open_input_problem(language: Language, message: String) -> Problem {
    path_problem(message, tr!(language, "open.action.check_input"))
}

fn path_problem(message: String, action: &'static str) -> Problem {
    Problem::new(message, action)
}

pub(super) fn prompt_problem(language: Language, error: &PromptError) -> Problem {
    let message = error.to_string();
    Problem::new(message, tr!(language, "open.action.try_dialog"))
}

pub(super) fn save_io_problem(language: Language, error: &SaveGameError) -> Problem {
    let message = match error {
        SaveGameError::Io { path, .. } => tr_args!(
            language,
            "save.error.io",
            "path" => path_text(path)
        ),
        other => other.to_string(),
    };
    Problem::new(message, tr!(language, "save.action.check_file"))
}

pub(super) fn save_error_problem(language: Language, error: &SaveGameError) -> Option<Problem> {
    matches!(error, SaveGameError::Io { .. }).then(|| save_io_problem(language, error))
}

pub(super) fn issue_message(language: Language, issue: &TabIssue) -> String {
    match issue {
        TabIssue::FileChanged { path } => tr_args!(
            language,
            "file.issue.changed",
            "path" => path_text(path)
        ),
        TabIssue::FileMissing { path } => tr_args!(
            language,
            "file.issue.missing",
            "path" => path_text(path)
        ),
        TabIssue::FileUnreadable { path } => tr_args!(
            language,
            "file.issue.unreadable",
            "path" => path_text(path)
        ),
    }
}

pub(super) fn issue_problem(language: Language, issue: &TabIssue) -> Problem {
    Problem::new(
        issue_message(language, issue),
        tr!(language, "file.issue.action"),
    )
}

pub(super) fn restore_problem(language: Language, error: &RestoreSessionError) -> Problem {
    let message = tr_args!(
        language,
        "session.error.restore",
        "detail" => error.to_string()
    );
    Problem::new(message, tr!(language, "session.action.retry"))
}

pub(super) fn restore_notice_problem(language: Language, notice: &RestoreNotice) -> Problem {
    let message = match notice {
        RestoreNotice::Unreadable { backup } => tr_args!(
            language,
            "session.notice.unreadable",
            "backup" => path_text(backup)
        ),
        RestoreNotice::NewerVersion { version, backup } => tr_args!(
            language,
            "session.notice.newer",
            "version" => version.to_string(),
            "backup" => path_text(backup)
        ),
    };
    Problem::new(message, tr!(language, "session.action.backup_kept"))
}

pub(super) fn restore_report_problem(language: Language, report: &TabReport) -> Problem {
    Problem::new(
        issue_message(language, &report.issue),
        tr!(language, "file.issue.action"),
    )
}

pub(super) fn session_write_problem(language: Language, error: &RestoreSessionError) -> Problem {
    let message = tr_args!(
        language,
        "session.error.write",
        "detail" => error.to_string()
    );
    Problem::new(message, tr!(language, "session.action.check_folder"))
}

pub(super) fn choice_problem(language: Language, problem: &StartupProblem) -> Problem {
    match problem {
        StartupProblem::ChoiceStoreUnavailable => Problem::new(
            tr!(language, "store.error.unavailable").to_owned(),
            tr!(language, "store.action.continue"),
        ),
        StartupProblem::ChoiceFileMoved(backup) => Problem::new(
            tr_args!(
                language,
                "store.notice.unreadable",
                "backup" => path_text(backup)
            ),
            tr!(language, "store.action.backup"),
        ),
        StartupProblem::ChoiceNewerFormat(format) => Problem::new(
            tr_args!(
                language,
                "store.notice.newer",
                "format" => format.to_string()
            ),
            tr!(language, "store.action.keep_newer"),
        ),
        StartupProblem::DataFolderUnavailable(path) => Problem::new(
            tr_args!(
                language,
                "store.error.folder",
                "path" => path_text(path)
            ),
            tr!(language, "store.action.choose_folder"),
        ),
    }
}

pub(super) fn store_write_problem(language: Language, error: &StoreError) -> Problem {
    let message = tr_args!(
        language,
        "store.error.write",
        "detail" => error.to_string()
    );
    Problem::new(message, tr!(language, "store.action.check_folder"))
}

pub(super) fn analyse_problem(language: Language, error: &AnalyseError) -> Problem {
    let message = tr_args!(
        language,
        "analysis.error.start",
        "detail" => error.to_string()
    );
    Problem::new(message, tr!(language, "analysis.action.start_engine"))
}

pub(super) fn store_reset_problem(language: Language, name: &str) -> Problem {
    let message = tr_args!(
        language,
        "store.error.reset",
        "name" => name.to_owned()
    );
    Problem::new(message, tr!(language, "store.action.check_folder"))
}
