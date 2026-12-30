//! Creates an empty database file without ever overwriting an existing file.

mod create_atomically;

#[cfg(test)]
mod tests;

use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabasePort, CreateDatabaseRequest, CreatedDatabase,
};
use kingfisher_app::run_jobs::Cancel;

/// Creates database files with the DuckDB layout.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbCreator;

impl DuckDbCreator {
    /// Creates a creator.
    pub fn new() -> Self {
        Self
    }
}

impl CreateDatabasePort for DuckDbCreator {
    fn create_database(
        &self,
        request: &CreateDatabaseRequest,
        cancel: &Cancel,
    ) -> Result<CreatedDatabase, CreateDatabaseError> {
        create_atomically::create(request, cancel)
    }
}
