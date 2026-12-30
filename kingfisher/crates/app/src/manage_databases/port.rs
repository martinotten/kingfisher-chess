//! Storage operations behind the database management page.

use std::path::{Path, PathBuf};

use crate::run_jobs::Cancel;

use super::describe_databases::DatabaseEntry;
use super::error::ManageDatabasesError;

/// Source and destination of a database rename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseRename {
    /// Existing database path.
    pub from: PathBuf,
    /// New path in the same folder.
    pub to: PathBuf,
}

/// Blocking database folder operations.
pub trait DatabaseCatalogPort: Send + Sync {
    /// Lists all database files in `folder`, sorted by title or file name.
    fn list(
        &self,
        folder: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<DatabaseEntry>, ManageDatabasesError>;

    /// Renames one database file without overwriting an existing one.
    fn rename(&self, rename: &DatabaseRename) -> Result<(), ManageDatabasesError>;

    /// Removes one database file.
    fn remove(&self, path: &Path) -> Result<(), ManageDatabasesError>;
}
