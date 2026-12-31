//! User-readable messages and next steps for review failures.

use kingfisher_app::review_game::{ReviewError, ReviewFailure};
use kingfisher_app::run_engine::EngineError;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

/// Describes a failure of a running review.
pub(super) fn failure_problem(language: Language, failure: &ReviewFailure) -> Problem {
    match failure {
        ReviewFailure::Engine(error) => engine_problem(language, error),
        ReviewFailure::InvalidEvaluation => Problem::new(
            tr!(language, "review.error.invalid_evaluation").to_owned(),
            tr!(language, "review.action.choose_engine"),
        ),
        ReviewFailure::JobFailed => Problem::new(
            tr!(language, "review.error.job_failed").to_owned(),
            tr!(language, "review.action.resume"),
        ),
    }
}

/// Describes an operation refused before or while starting a review.
pub(super) fn error_problem(language: Language, error: &ReviewError) -> Problem {
    match error {
        ReviewError::EmptyEngine => Problem::new(
            tr!(language, "review.error.empty_engine").to_owned(),
            tr!(language, "review.action.choose_engine"),
        ),
        ReviewError::InvalidOption { name } => {
            let name = name.clone();
            Problem::new(
                tr_args!(language, "review.error.invalid_option", "name" => name),
                tr!(language, "review.action.reset_options"),
            )
        }
        ReviewError::InvalidLimit => Problem::new(
            tr!(language, "review.error.invalid_limit").to_owned(),
            tr!(language, "review.action.check_limit"),
        ),
        ReviewError::InvalidTree => Problem::new(
            tr!(language, "review.error.invalid_tree").to_owned(),
            tr!(language, "review.action.check_game"),
        ),
        ReviewError::NoReport => Problem::new(
            tr!(language, "review.result.missing").to_owned(),
            tr!(language, "review.action.start_review"),
        ),
        ReviewError::GameChanged => Problem::new(
            tr!(language, "review.error.game_changed").to_owned(),
            tr!(language, "review.action.start_again"),
        ),
        ReviewError::NothingToContinue => Problem::new(
            tr!(language, "review.error.nothing_to_continue").to_owned(),
            tr!(language, "review.action.start_review"),
        ),
        ReviewError::Edit(_) => Problem::new(
            tr!(language, "review.error.apply_failed").to_owned(),
            tr!(language, "review.action.check_game"),
        ),
    }
}

fn engine_problem(language: Language, error: &EngineError) -> Problem {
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
            tr!(language, "review.action.resume"),
        ),
        EngineError::Silent => Problem::new(
            tr!(language, "analysis.error.silent").to_owned(),
            tr!(language, "review.action.resume"),
        ),
        EngineError::Crashed { .. } => Problem::new(
            tr!(language, "analysis.error.crashed").to_owned(),
            tr!(language, "review.action.resume"),
        ),
        EngineError::RejectedOption { name, .. } => {
            let name = name.clone();
            Problem::new(
                tr_args!(language, "review.error.rejected_option", "name" => name),
                tr!(language, "review.action.reset_options"),
            )
        }
        EngineError::InvalidRequest => Problem::new(
            tr!(language, "analysis.error.invalid_request").to_owned(),
            tr!(language, "review.action.check_game"),
        ),
    }
}
