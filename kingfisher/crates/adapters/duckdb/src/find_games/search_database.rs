//! Opens a consistent search view of a database without blocking imports.

use std::path::Path;

use duckdb::Connection;
use kingfisher_app::find_games::FindGamesError;

use crate::open_database::{Database, OpenError, open_database};

/// An opened database, one connection and the snapshot bounds.
pub(crate) struct SearchDatabase {
    pub(crate) connection: Connection,
    pub(crate) cutoff: u32,
    _database: Database,
}

pub(crate) fn open_search(path: &Path) -> Result<SearchDatabase, FindGamesError> {
    let outcome = open_database(path).map_err(open_error(path))?;
    let database = outcome.into_database();
    let connection = database.connection().map_err(open_error(path))?;
    let cutoff: i64 = connection
        .query_row(
            "SELECT COALESCE(MAX(CAST(id AS BIGINT)), 0) FROM games;",
            [],
            |row| row.get(0),
        )
        .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    let cutoff = u32::try_from(cutoff.max(0)).unwrap_or(u32::MAX);
    Ok(SearchDatabase {
        connection,
        cutoff,
        _database: database,
    })
}

pub(crate) fn open_error(path: &Path) -> impl FnOnce(OpenError) -> FindGamesError + '_ {
    move |error| map_open_error(path, &error)
}

pub(crate) fn map_open_error(path: &Path, error: &OpenError) -> FindGamesError {
    match error {
        OpenError::NotFound(_) => FindGamesError::DatabaseNotFound(path.to_path_buf()),
        OpenError::NotAFile(_) | OpenError::NotADatabase(_) => {
            FindGamesError::NotADatabase(path.to_path_buf())
        }
        OpenError::EmptyFile(_) => FindGamesError::EmptyDatabaseFile(path.to_path_buf()),
        OpenError::OlderFormat(_) | OpenError::InvalidFormat(_) => {
            FindGamesError::OlderFormat(path.to_path_buf())
        }
        OpenError::Locked(_) => FindGamesError::Locked(path.to_path_buf()),
        OpenError::ReadOnlyFolder(_) | OpenError::ReadOnly(_) => {
            FindGamesError::ReadOnlyFolder(path.to_path_buf())
        }
        OpenError::DiskFull(_) => FindGamesError::DiskFull(path.to_path_buf()),
        OpenError::Failed(_, detail) => FindGamesError::DatabaseFailed(detail.clone()),
    }
}
