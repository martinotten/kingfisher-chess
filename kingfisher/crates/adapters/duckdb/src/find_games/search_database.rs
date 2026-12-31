//! Opens a consistent search view of a database without blocking imports.

use std::path::Path;

use duckdb::Connection;
use kingfisher_app::filter_games::FoldMode;
use kingfisher_app::find_games::FindGamesError;

use crate::open_database::{OpenError, ReadOnlyLease, open_read_only_for_search};

/// An opened database, one connection and the snapshot bounds.
pub(crate) struct SearchDatabase {
    pub(crate) connection: Connection,
    pub(crate) cutoff: u32,
    pub(crate) boundary: u32,
    pub(crate) fold: FoldMode,
    pub(super) _lease: Option<ReadOnlyLease>,
}

impl SearchDatabase {
    pub(crate) fn indexed_through(&self) -> u32 {
        self.boundary.min(self.cutoff)
    }
}

pub(crate) fn open_search(path: &Path) -> Result<SearchDatabase, FindGamesError> {
    let (connection, lease) = open_read_only_for_search(path).map_err(open_error(path))?;
    connection
        .execute_batch("SET late_materialization_max_rows = 4096;")
        .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    let cutoff: Option<u32> = connection
        .query_row("SELECT MAX(id) FROM games;", [], |row| row.get(0))
        .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    let cutoff = cutoff.unwrap_or(0);
    let boundary = crate::open_database::store_schema::read_counter(
        &connection,
        crate::open_database::store_schema::POSITIONS_THROUGH_KEY,
    )
    .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    let fold = crate::filter_games::read_fold_mode(&connection)
        .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    Ok(SearchDatabase {
        connection,
        cutoff,
        boundary,
        fold,
        _lease: Some(lease),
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
