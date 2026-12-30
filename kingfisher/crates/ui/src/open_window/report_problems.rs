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
    let file = tr!(language, "open.action.choose_file");
    let game = tr!(language, "open.action.choose_game");
    let check = tr!(language, "open.action.check_file");
    let input = |message: String| open_input_problem(language, message);
    let path = |message: String, action: &'static str| path_problem(message, action);
    match error {
        OpenGameError::NoGame => input(tr!(language, "open.error.no_game").to_owned()),
        OpenGameError::InvalidFen(t) => {
            input(tr_args!(language, "open.error.fen", "text" => t.clone()))
        }
        OpenGameError::UnsupportedUrl(u) => {
            input(tr_args!(language, "open.error.url", "url" => u.clone()))
        }
        OpenGameError::InvalidPath(t) => {
            input(tr_args!(language, "open.error.path", "path" => t.clone()))
        }
        OpenGameError::NotFound(p) => path(
            tr_args!(language, "open.error.not_found", "path" => path_text(p)),
            file,
        ),
        OpenGameError::IsDirectory(p) => path(
            tr_args!(language, "open.error.directory", "path" => path_text(p)),
            file,
        ),
        OpenGameError::NotAFile(p) => path(
            tr_args!(language, "open.error.not_file", "path" => path_text(p)),
            file,
        ),
        OpenGameError::PermissionDenied(p) => path(
            tr_args!(language, "open.error.denied", "path" => path_text(p)),
            file,
        ),
        OpenGameError::TooLarge { path: p, size } => path(
            tr_args!(language, "open.error.too_large", "path" => path_text(p), "size" => size.to_string()),
            file,
        ),
        OpenGameError::Utf16(p) => path(
            tr_args!(language, "open.error.utf16", "path" => path_text(p)),
            file,
        ),
        OpenGameError::GameOutOfRange { index, count } => path(
            tr_args!(language, "open.error.range", "index" => index.saturating_add(1).to_string(), "count" => count.to_string()),
            game,
        ),
        OpenGameError::Io { path: p, .. } => path(
            tr_args!(language, "open.error.io", "path" => path_text(p)),
            check,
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

pub(super) fn job_failure_problem(language: Language, failure: super::JobFailure) -> Problem {
    let detail = match failure {
        super::JobFailure::Panicked => tr!(language, "job.error.panic"),
        super::JobFailure::Cancelled => tr!(language, "job.error.cancelled"),
    };
    Problem::new(
        tr_args!(language, "job.error.failed", "detail" => detail.to_owned()),
        tr!(language, "job.error.action"),
    )
}
