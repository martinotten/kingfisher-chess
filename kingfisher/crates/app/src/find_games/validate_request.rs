//! Checks for find games requests before any work starts.

use std::path::Path;

use crate::filter_games::{validate_condition, validate_filter};

use super::describe_game::{FindGamesRequest, MAX_PAGE_SIZE};
use super::describe_lists::{ListPlayersRequest, ListTournamentsRequest, LoadGameRequest};
use super::error::FindGamesError;

pub(crate) fn validate_find(request: &FindGamesRequest) -> Result<(), FindGamesError> {
    validate_target(&request.database)?;
    validate_limit(request.limit)?;
    validate_filter(&request.filter).map_err(FindGamesError::InvalidFilter)?;
    if let Some(condition) = &request.condition {
        validate_condition(condition).map_err(FindGamesError::InvalidCondition)?;
    }
    Ok(())
}

pub(crate) fn validate_players(request: &ListPlayersRequest) -> Result<(), FindGamesError> {
    validate_target(&request.database)?;
    validate_limit(request.limit)?;
    validate_text(request.text.as_deref())
}

pub(crate) fn validate_tournaments(request: &ListTournamentsRequest) -> Result<(), FindGamesError> {
    validate_target(&request.database)?;
    validate_limit(request.limit)?;
    validate_text(request.text.as_deref())
}

pub(crate) fn validate_load(request: &LoadGameRequest) -> Result<(), FindGamesError> {
    validate_target(&request.database)
}

fn validate_target(path: &Path) -> Result<(), FindGamesError> {
    if path.file_name().is_some_and(|name| !name.is_empty()) {
        Ok(())
    } else {
        Err(FindGamesError::InvalidTarget)
    }
}

fn validate_limit(limit: usize) -> Result<(), FindGamesError> {
    if (1..=MAX_PAGE_SIZE).contains(&limit) {
        Ok(())
    } else {
        Err(FindGamesError::InvalidPageSize { max: MAX_PAGE_SIZE })
    }
}

fn validate_text(text: Option<&str>) -> Result<(), FindGamesError> {
    if text.is_some_and(|value| value.trim().is_empty()) {
        Err(FindGamesError::EmptySearchText)
    } else {
        Ok(())
    }
}
