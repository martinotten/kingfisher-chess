//! The database creation port.

use super::error::CreateDatabaseError;
use super::describe_request::{CreateDatabaseRequest, CreatedDatabase};
use crate::run_jobs::Cancel;

/// Blocking storage that creates one database file without overwriting.
pub trait CreateDatabasePort: Send + Sync {
    /// Creates the database described by `request`.
    fn create_database(
        &self,
        request: &CreateDatabaseRequest,
        cancel: &Cancel,
    ) -> Result<CreatedDatabase, CreateDatabaseError>;
}
