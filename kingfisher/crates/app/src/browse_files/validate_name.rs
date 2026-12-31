//! Name rules for files in the browser, mapped to browser errors.

use super::error::BrowseError;
use crate::name_file::{self, NameProblem};

pub(super) fn validate(name: &str) -> Result<String, BrowseError> {
    name_file::validate(name).map_err(map_problem)
}

pub(super) fn stem(name: &str) -> Result<String, BrowseError> {
    name_file::validate_stem(name, ".pgn").map_err(map_problem)
}

fn map_problem(problem: NameProblem) -> BrowseError {
    match problem {
        NameProblem::Empty => BrowseError::EmptyName,
        NameProblem::TooLong | NameProblem::Invalid => BrowseError::InvalidName,
    }
}
