//! User-readable messages and next steps for analysis failures.

use kingfisher_app::analyse_position::AnalyseError;
use kingfisher_app::run_engine::{EngineError, OptionRejection};

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

/// Describes an [`AnalyseError`].
pub(crate) fn analyse_error_problem(language: Language, error: &AnalyseError) -> Problem {
    match error {
        AnalyseError::UnknownEngine(id) => {
            let engine = id.as_str().to_owned();
            Problem::new(
                tr_args!(language, "analysis.error.unknown_engine", "engine" => engine),
                tr!(language, "analysis.action.add_engine"),
            )
        }
        AnalyseError::DuplicateEngine(id) => {
            let engine = id.as_str().to_owned();
            Problem::new(
                tr_args!(language, "analysis.error.duplicate_engine", "engine" => engine),
                tr!(language, "analysis.action.remove_duplicate"),
            )
        }
        AnalyseError::IllegalMove => Problem::new(
            tr!(language, "analysis.error.illegal_move").to_owned(),
            tr!(language, "analysis.action.choose_legal"),
        ),
    }
}

/// Describes a failure of one engine.
pub(crate) fn engine_error_problem(language: Language, error: &EngineError) -> Problem {
    match error {
        EngineError::NotFound(path) => {
            let path = path.display().to_string();
            Problem::new(
                tr_args!(language, "analysis.error.not_found", "path" => path),
                tr!(language, "analysis.action.install_engine"),
            )
        }
        EngineError::NotExecutable(path) => {
            let path = path.display().to_string();
            Problem::new(
                tr_args!(language, "analysis.error.not_executable", "path" => path),
                tr!(language, "analysis.action.make_executable"),
            )
        }
        EngineError::NotAnEngine => Problem::new(
            tr!(language, "analysis.error.not_an_engine").to_owned(),
            tr!(language, "analysis.action.choose_other"),
        ),
        EngineError::Cancelled => Problem::new(
            tr!(language, "analysis.error.cancelled").to_owned(),
            tr!(language, "analysis.action.restart_engine"),
        ),
        EngineError::Silent => Problem::new(
            tr!(language, "analysis.error.silent").to_owned(),
            tr!(language, "analysis.action.restart_engine"),
        ),
        EngineError::Crashed { .. } => Problem::new(
            tr!(language, "analysis.error.crashed").to_owned(),
            tr!(language, "analysis.action.restart_engine"),
        ),
        EngineError::RejectedOption { name, reason } => rejected_option(language, name, *reason),
        EngineError::InvalidRequest => Problem::new(
            tr!(language, "analysis.error.invalid_request").to_owned(),
            tr!(language, "analysis.action.return_legal"),
        ),
    }
}

fn rejected_option(language: Language, name: &str, reason: OptionRejection) -> Problem {
    let name = name.to_owned();
    let reason_text = rejection_text(language, reason);
    let reason_value = reason_text.to_owned();
    Problem::new(
        tr_args!(
            language,
            "analysis.error.rejected_option",
            "name" => name,
            "reason" => reason_value
        ),
        tr!(language, "analysis.action.reset_options"),
    )
}

fn rejection_text(language: Language, reason: OptionRejection) -> &'static str {
    match reason {
        OptionRejection::WrongType => tr!(language, "analysis.rejection.wrong_type"),
        OptionRejection::OutOfRange => tr!(language, "analysis.rejection.out_of_range"),
        OptionRejection::InvalidChoice => tr!(language, "analysis.rejection.invalid_choice"),
        OptionRejection::InvalidText => tr!(language, "analysis.rejection.invalid_text"),
    }
}
