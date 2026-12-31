//! Translates workspace failures into the shared problem notice.

use std::path::Path;

use kingfisher_app::allow_network::RequestError;
use kingfisher_app::analyse_position::AnalyseError;
use kingfisher_app::browse_files::BrowseError;
use kingfisher_app::install_engine::EngineError as CatalogueError;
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
        StartupProblem::ChosenFolderUnavailable(path) => Problem::new(
            tr_args!(
                language,
                "store.error.chosen_folder",
                "path" => path_text(path)
            ),
            tr!(language, "store.action.chosen_folder"),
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

pub(super) fn browse_problem(language: Language, error: &BrowseError) -> Problem {
    let message = match error {
        BrowseError::EmptyName => tr!(language, "files.error.empty_name").to_owned(),
        BrowseError::InvalidName => tr!(language, "files.error.invalid_name").to_owned(),
        BrowseError::InvalidKind => tr!(language, "files.error.invalid_kind").to_owned(),
        BrowseError::AlreadyExists => tr!(language, "files.error.exists").to_owned(),
        BrowseError::NotFound => tr!(language, "files.error.not_found").to_owned(),
        BrowseError::InvalidMove => tr!(language, "files.error.invalid_move").to_owned(),
        BrowseError::NotRegularFile => tr!(language, "files.error.not_regular").to_owned(),
        BrowseError::ReadOnly => tr!(language, "files.error.read_only").to_owned(),
        BrowseError::InvalidInfo => tr!(language, "files.error.invalid_info").to_owned(),
        BrowseError::TrashFailed => tr!(language, "files.error.trash").to_owned(),
        BrowseError::ChangedElsewhere => tr!(language, "files.error.changed").to_owned(),
        BrowseError::PermissionDenied => tr!(language, "files.error.permission").to_owned(),
        BrowseError::NoSpace => tr!(language, "files.error.no_space").to_owned(),
        BrowseError::Io(_) => tr!(language, "files.error.io").to_owned(),
        BrowseError::Partial { kept } => tr_args!(
            language,
            "files.error.partial",
            "count" => kept.len().to_string()
        ),
    };
    Problem::new(message, tr!(language, "files.error.action"))
}

fn catalogue_request_problem(language: Language, error: &RequestError) -> String {
    match error {
        RequestError::NotAllowed => tr!(language, "engines.network.disabled").to_owned(),
        RequestError::Offline => tr!(language, "engines.error.offline").to_owned(),
        RequestError::TimedOut => tr!(language, "engines.error.timeout").to_owned(),
        RequestError::RateLimited { .. } => tr!(language, "engines.error.rate_limited").to_owned(),
        RequestError::Status(code) => tr_args!(
            language,
            "engines.error.status",
            "code" => code.to_string()
        ),
        RequestError::TooLarge => tr!(language, "engines.error.too_large").to_owned(),
        RequestError::Cancelled => tr!(language, "engines.error.cancelled").to_owned(),
        RequestError::Malformed => tr!(language, "engines.error.malformed").to_owned(),
    }
}

pub(super) fn catalogue_problem(language: Language, error: &CatalogueError) -> Problem {
    let message = match error {
        CatalogueError::InvalidTarget => tr!(language, "engines.error.target").to_owned(),
        CatalogueError::InvalidDownloadUrl => tr!(language, "engines.error.url").to_owned(),
        CatalogueError::Request(error) => catalogue_request_problem(language, error),
        CatalogueError::InvalidResponse { message } => tr_args!(
            language,
            "engines.error.response",
            "detail" => message.clone()
        ),
        CatalogueError::ChecksumMismatch { .. } => {
            tr!(language, "engines.error.checksum").to_owned()
        }
        CatalogueError::Storage => tr!(language, "engines.error.storage").to_owned(),
        CatalogueError::InvalidInstallPath(detail) => tr_args!(
            language,
            "engines.error.install_path",
            "detail" => detail.clone()
        ),
        CatalogueError::UnsafeArchive => tr!(language, "engines.error.unsafe_archive").to_owned(),
        CatalogueError::ArchiveTooLarge => tr!(language, "engines.error.too_large").to_owned(),
        CatalogueError::AlreadyInstalled(_) => {
            tr!(language, "engines.error.already_installed").to_owned()
        }
        CatalogueError::MissingEngineBinary(path) => tr_args!(
            language,
            "engines.error.missing_binary",
            "path" => path.clone()
        ),
        CatalogueError::Trash => tr!(language, "engines.error.trash").to_owned(),
        CatalogueError::Interrupted => tr!(language, "engines.error.interrupted").to_owned(),
    };
    Problem::new(message, tr!(language, "engines.error.action"))
}

pub(super) fn install_failure_problem(
    language: Language,
    failure: &kingfisher_app::install_engine::InstallFailure,
) -> Problem {
    use kingfisher_app::install_engine::InstallFailure;
    match failure {
        InstallFailure::Download(error) => catalogue_problem(language, error),
        InstallFailure::Probe(error) => {
            crate::analyse_position::engine_error_problem(language, error)
        }
        InstallFailure::Install(error) => {
            super::install_engine::installed_error_problem(language, error)
        }
        InstallFailure::Interrupted => Problem::new(
            tr!(language, "engines.error.interrupted").to_owned(),
            tr!(language, "engines.error.action"),
        ),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::needless_pass_by_value,
        clippy::too_many_lines,
        reason = "one test asserts every translated problem in one place"
    )]

    use super::*;
    use kingfisher_app::browse_files::EntryPath;
    use kingfisher_app::install_engine::Checksum;

    fn assert_problem(problem: Problem, needle: &str) {
        assert!(!problem.message.is_empty());
        assert!(!problem.action.is_empty());
        assert!(
            problem.message.contains(needle) || problem.action.contains(needle),
            "{} / {}",
            problem.message,
            problem.action
        );
    }

    #[test]
    fn browse_failures_map_to_translated_problems() {
        assert_problem(
            browse_problem(Language::English, &BrowseError::EmptyName),
            "name",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::InvalidName),
            "valid",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::InvalidKind),
            "kind",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::AlreadyExists),
            "exists",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::NotFound),
            "found",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::InvalidMove),
            "itself",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::NotRegularFile),
            "regular",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::ReadOnly),
            "read-only",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::InvalidInfo),
            "sidecar",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::TrashFailed),
            "trash",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::ChangedElsewhere),
            "elsewhere",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::PermissionDenied),
            "denied",
        );
        assert_problem(
            browse_problem(Language::English, &BrowseError::NoSpace),
            "space",
        );
        assert_problem(
            browse_problem(
                Language::English,
                &BrowseError::Io(std::io::ErrorKind::Other),
            ),
            "failed",
        );
        let partial = BrowseError::Partial {
            kept: vec![EntryPath::root()],
        };
        assert_problem(browse_problem(Language::German, &partial), "Einträge");
    }

    #[test]
    fn catalogue_failures_map_to_translated_problems() {
        use CatalogueError as Error;
        let cases = [
            Error::InvalidTarget,
            Error::InvalidDownloadUrl,
            Error::Request(RequestError::NotAllowed),
            Error::Request(RequestError::Offline),
            Error::Request(RequestError::TimedOut),
            Error::Request(RequestError::RateLimited { retry_after: None }),
            Error::Request(RequestError::Status(503)),
            Error::Request(RequestError::TooLarge),
            Error::Request(RequestError::Cancelled),
            Error::Request(RequestError::Malformed),
            Error::InvalidResponse {
                message: "broken".to_owned(),
            },
            Error::ChecksumMismatch {
                expected: Checksum::parse(
                    "be2fcfb0b1df2a41a2532b2bbd7835b267ad3c90b127c33dc41d85395cf6ef9a",
                )
                .expect("checksum"),
                actual: Checksum::parse(
                    "ef98bad0e37b3e9e4dcbb3de6e5a772a85eaa97ef60e93b933eef7fc8251e91c",
                )
                .expect("checksum"),
            },
            Error::Storage,
            Error::InvalidInstallPath("../x".to_owned()),
            Error::UnsafeArchive,
            Error::ArchiveTooLarge,
            Error::AlreadyInstalled(std::path::PathBuf::from("/engines/x")),
            Error::MissingEngineBinary("x".to_owned()),
            Error::Trash,
            Error::Interrupted,
        ];
        for error in &cases {
            let problem = catalogue_problem(Language::English, error);
            assert_problem(problem, "");
        }
        assert_problem(
            catalogue_problem(Language::German, &Error::InvalidTarget),
            "Betriebssystem",
        );
    }

    #[test]
    fn installation_failures_map_every_stage_to_a_problem() {
        use kingfisher_app::install_engine::{InstallFailure, InstalledEngineError};
        use kingfisher_app::run_engine::EngineError as ProbeError;
        let failures = [
            InstallFailure::Download(CatalogueError::UnsafeArchive),
            InstallFailure::Probe(ProbeError::NotAnEngine),
            InstallFailure::Install(InstalledEngineError::DuplicatePath),
            InstallFailure::Interrupted,
        ];
        for failure in &failures {
            assert_problem(install_failure_problem(Language::English, failure), "");
        }
    }
}
