//! User-readable messages and next steps for practice failures.

use kingfisher_app::practice_openings::PracticeError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

/// Describes a practice error with one concrete next step.
pub(crate) fn practice_error_problem(language: Language, error: &PracticeError) -> Problem {
    match error {
        PracticeError::Read { path, source } => {
            let path = path.display().to_string();
            let source = source.to_string();
            Problem::new(
                tr_args!(language, "practice.error.read", "path" => path, "source" => source),
                tr!(language, "practice.error.action.reload"),
            )
        }
        PracticeError::Write { path, source } => {
            let path = path.display().to_string();
            let source = source.to_string();
            Problem::new(
                tr_args!(language, "practice.error.write", "path" => path, "source" => source),
                tr!(language, "practice.error.action.check_write"),
            )
        }
        PracticeError::ReadOnly(path) => {
            let path = path.display().to_string();
            Problem::new(
                tr_args!(language, "practice.error.read_only", "path" => path),
                tr!(language, "practice.error.action.make_writable"),
            )
        }
        PracticeError::Backup { path, source } => {
            let path = path.display().to_string();
            let source = source.to_string();
            Problem::new(
                tr_args!(language, "practice.error.backup", "path" => path, "source" => source),
                tr!(language, "practice.error.action.check_folder"),
            )
        }
        PracticeError::Encode(_) => Problem::new(
            tr!(language, "practice.error.encode").to_owned(),
            tr!(language, "practice.error.action.check_write"),
        ),
        PracticeError::Stopped => Problem::new(
            tr!(language, "practice.error.stopped").to_owned(),
            tr!(language, "practice.error.action.retry"),
        ),
        PracticeError::NoCurrentCard => Problem::new(
            tr!(language, "practice.error.no_card").to_owned(),
            tr!(language, "practice.error.action.new_session"),
        ),
        PracticeError::UnknownCard => Problem::new(
            tr!(language, "practice.error.unknown_card").to_owned(),
            tr!(language, "practice.error.action.new_session"),
        ),
    }
}

/// Describes an unreadable or newer stored progress notice.
pub(super) fn notice_problem(
    language: Language,
    notice: &kingfisher_app::practice_openings::PracticeNotice,
) -> Problem {
    match notice {
        kingfisher_app::practice_openings::PracticeNotice::UnreadableFile { path, backup } => {
            let path = path.display().to_string();
            let backup = backup.display().to_string();
            Problem::new(
                tr_args!(
                    language,
                    "practice.notice.unreadable",
                    "path" => path,
                    "backup" => backup
                ),
                tr!(language, "practice.notice.unreadable_action"),
            )
        }
        kingfisher_app::practice_openings::PracticeNotice::NewerVersion { path, version } => {
            let path = path.display().to_string();
            Problem::new(
                tr_args!(
                    language,
                    "practice.notice.newer",
                    "path" => path,
                    "version" => version.to_string()
                ),
                tr!(language, "practice.notice.newer_action"),
            )
        }
    }
}
