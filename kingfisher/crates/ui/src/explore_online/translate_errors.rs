//! Translated failures of the online explorer.

use kingfisher_app::explore_online::{ExplorerError, FilterField};

use crate::report_problem::{Problem, request_problem};
use crate::translate_text::{Language, tr};

pub(crate) fn explorer_problem(language: Language, error: &ExplorerError) -> Problem {
    match error {
        ExplorerError::InvalidFilter(field) => Problem::new(
            field_problem(language, *field),
            tr!(language, "online.action.check_filter"),
        ),
        ExplorerError::Request(_) if error.needs_sign_in() => Problem::new(
            tr!(language, "online.error.sign_in"),
            tr!(language, "online.action.sign_in"),
        ),
        ExplorerError::Request(error) => request_problem(language, error),
        ExplorerError::InvalidResponse { .. } => Problem::new(
            tr!(language, "network.error.unusable"),
            tr!(language, "network.action.wait"),
        ),
    }
}

pub(super) fn field_problem(language: Language, field: FilterField) -> &'static str {
    match field {
        FilterField::Player => tr!(language, "online.error.player"),
        FilterField::Years => tr!(language, "online.error.years"),
    }
}
