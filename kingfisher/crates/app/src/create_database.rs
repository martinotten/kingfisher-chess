//! Create an empty game database.

mod create_state;
mod describe_request;
mod error;
mod port;

use std::sync::Arc;

use crate::name_file;
use crate::run_jobs::Cancel;

pub use create_state::CreateDatabaseState;
pub use describe_request::{CreateDatabaseRequest, CreatedDatabase};
pub use error::CreateDatabaseError;
pub use port::CreateDatabasePort;

/// Checks database creation requests before the port works on them.
pub struct CreateDatabaseFlow {
    port: Arc<dyn CreateDatabasePort>,
}

impl CreateDatabaseFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn CreateDatabasePort>) -> Self {
        Self { port }
    }

    /// Validates and creates the database while the caller waits.
    ///
    /// # Errors
    ///
    /// Returns an error when the request is invalid or the port refuses the creation.
    pub fn run(
        &self,
        request: &CreateDatabaseRequest,
        cancel: &Cancel,
    ) -> Result<CreatedDatabase, CreateDatabaseError> {
        validate_request(request)?;
        self.port.create_database(request, cancel)
    }
}

fn validate_request(request: &CreateDatabaseRequest) -> Result<(), CreateDatabaseError> {
    request
        .target
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name_file::validate_stem(name, ".duckdb").ok())
        .map(|_| ())
        .ok_or(CreateDatabaseError::InvalidTarget)
}

#[cfg(test)]
mod tests;
