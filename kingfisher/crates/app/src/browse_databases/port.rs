//! The database catalogue port.

use std::path::Path;

use super::describe_databases::{DatabaseFile, DatabaseInfo, DatabaseRename};
use super::error::ManageDatabasesError;
use crate::run_jobs::Cancel;

/// Lists, inspects, renames and trashes database files.
pub trait DatabaseCatalogPort: Send + Sync {
    /// Lists database files in `folder` without reading their contents.
    fn list(
        &self,
        folder: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<DatabaseFile>, ManageDatabasesError>;

    /// Reads the metadata of one database file.
    fn inspect(&self, path: &Path, cancel: &Cancel) -> Result<DatabaseInfo, ManageDatabasesError>;

    /// Renames a database file with its WAL file when present.
    fn rename(&self, rename: &DatabaseRename) -> Result<(), ManageDatabasesError>;

    /// Moves a database file and its WAL file to the trash.
    fn remove(&self, path: &Path) -> Result<(), ManageDatabasesError>;
}
