//! Checks for explore position requests.

use crate::filter_games::validate_filter;

use super::describe_request::ExplorePositionRequest;
use super::error::ExplorePositionError;

pub(crate) fn validate_request(
    request: &ExplorePositionRequest,
) -> Result<(), ExplorePositionError> {
    if !request
        .database
        .file_name()
        .is_some_and(|name| !name.is_empty())
    {
        return Err(ExplorePositionError::InvalidTarget);
    }
    validate_filter(&request.filter).map_err(ExplorePositionError::InvalidFilter)
}
