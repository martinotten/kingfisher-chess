//! Import PGN sources into a game database.

mod describe_request;
mod error;
mod import_state;
mod port;
mod report_update;

use std::sync::Arc;

use crate::run_jobs::Cancel;

pub use describe_request::{
    Damage, DamageKind, ImportPhase, ImportProgress, ImportRequest, ImportSummary,
};
pub use error::ImportGamesError;
pub use import_state::ImportGamesState;
pub use port::{ImportEvent, ImportGamesPort, ImportJob};
pub use report_update::ImportUpdate;

/// Checks import requests before the port works on them.
pub struct ImportGamesFlow {
    port: Arc<dyn ImportGamesPort>,
}

impl ImportGamesFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn ImportGamesPort>) -> Self {
        Self { port }
    }

    /// Validates and imports and reports progress and damage through `on_event`.
    ///
    /// # Errors
    ///
    /// Returns a validation or database error.
    pub fn run(
        &self,
        request: &ImportRequest,
        cancel: &Cancel,
        on_event: &mut dyn FnMut(ImportEvent),
    ) -> Result<ImportSummary, ImportGamesError> {
        validate_request(request)?;
        self.port.import_games(ImportJob {
            request,
            cancel,
            on_event,
        })
    }
}

fn validate_request(request: &ImportRequest) -> Result<(), ImportGamesError> {
    if request.sources.is_empty() {
        return Err(ImportGamesError::NoSources);
    }
    if !valid_file_name(&request.database) {
        return Err(ImportGamesError::InvalidTarget);
    }
    Ok(())
}

fn valid_file_name(path: &std::path::Path) -> bool {
    path.file_name().is_some_and(|name| !name.is_empty())
}

#[cfg(test)]
mod tests;
