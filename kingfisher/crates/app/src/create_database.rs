//! Create an empty game database.

mod create_state;
mod describe_request;
mod error;
mod port;

use std::sync::Arc;

use tokio::runtime::Handle;

use crate::name_file;
use crate::run_jobs::{Cancel, JobSlot, Updates};

pub use create_state::CreateDatabaseState;
pub use describe_request::{CreateDatabaseRequest, CreatedDatabase};
pub use error::CreateDatabaseError;
pub use port::CreateDatabasePort;

/// Starts database creation jobs and owns their state.
pub struct CreateDatabaseFlow {
    port: Arc<dyn CreateDatabasePort>,
    slot: JobSlot<Result<CreatedDatabase, CreateDatabaseError>>,
}

impl CreateDatabaseFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn CreateDatabasePort>) -> Self {
        Self {
            port,
            slot: JobSlot::new(),
        }
    }

    /// Checks `request` and starts creating the database in a blocking job.
    ///
    /// # Errors
    ///
    /// Returns an error without starting work when the request is invalid.
    pub fn start(
        &mut self,
        runtime: &Handle,
        request: CreateDatabaseRequest,
    ) -> Result<Updates<Result<CreatedDatabase, CreateDatabaseError>>, CreateDatabaseError> {
        validate_request(&request)?;
        let port = Arc::clone(&self.port);
        Ok(self.slot.start_blocking(runtime, move |cancel, reporter| {
            let result = port.create_database(&request, &cancel);
            reporter.report(result);
        }))
    }

    /// Validates and creates the database synchronously for a caller that owns its job runner.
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

    /// Cancels the running job, if any.
    pub fn cancel(&mut self) {
        self.slot.cancel();
    }

    /// Whether a creation job is running.
    pub fn is_running(&self) -> bool {
        self.slot.is_running()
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
