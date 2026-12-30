//! Opens a consistent search view for exploring one position.

use std::path::Path;

use duckdb::Connection;
use kingfisher_app::explore_position::ExplorePositionError;
use kingfisher_app::filter_games::FoldMode;

use crate::open_database::{Database, OpenError, open_database_for_search};

pub(crate) struct SearchDatabase {
    pub(crate) connection: Connection,
    pub(crate) cutoff: u32,
    pub(crate) boundary: u32,
    pub(crate) fold: FoldMode,
    _database: Database,
}

pub(crate) fn open_search(path: &Path) -> Result<SearchDatabase, ExplorePositionError> {
    let outcome = open_database_for_search(path).map_err(open_error(path))?;
    let database = outcome.into_database();
    let connection = database.connection().map_err(open_error(path))?;
    let boundary = database
        .position_index_boundary()
        .map_err(open_error(path))?;
    let cutoff: i64 = connection
        .query_row(
            "SELECT COALESCE(MAX(CAST(id AS BIGINT)), 0) FROM games;",
            [],
            |row| row.get(0),
        )
        .map_err(|error| ExplorePositionError::DatabaseFailed(error.to_string()))?;
    let cutoff = u32::try_from(cutoff.max(0)).unwrap_or(u32::MAX);
    let fold = crate::filter_games::read_fold_mode(&connection, database.path(), cutoff)
        .map_err(|error| ExplorePositionError::DatabaseFailed(error.to_string()))?;
    Ok(SearchDatabase {
        connection,
        cutoff,
        boundary,
        fold,
        _database: database,
    })
}

impl SearchDatabase {
    pub(crate) fn indexed_through(&self) -> u32 {
        self.boundary.min(self.cutoff)
    }

    pub(crate) fn database(&self) -> Database {
        self._database.clone()
    }
}

pub(crate) fn open_error(path: &Path) -> impl FnOnce(OpenError) -> ExplorePositionError + '_ {
    move |error| map_open_error(path, &error)
}

pub(crate) fn map_open_error(path: &Path, error: &OpenError) -> ExplorePositionError {
    match error {
        OpenError::NotFound(_) => ExplorePositionError::DatabaseNotFound(path.to_path_buf()),
        OpenError::NotAFile(_) | OpenError::NotADatabase(_) => {
            ExplorePositionError::NotADatabase(path.to_path_buf())
        }
        OpenError::EmptyFile(_) => ExplorePositionError::EmptyDatabaseFile(path.to_path_buf()),
        OpenError::OlderFormat(_) | OpenError::InvalidFormat(_) => {
            ExplorePositionError::OlderFormat(path.to_path_buf())
        }
        OpenError::Locked(_) => ExplorePositionError::Locked(path.to_path_buf()),
        OpenError::ReadOnlyFolder(_) | OpenError::ReadOnly(_) => {
            ExplorePositionError::ReadOnlyFolder(path.to_path_buf())
        }
        OpenError::DiskFull(_) => ExplorePositionError::DiskFull(path.to_path_buf()),
        OpenError::Failed(_, detail) => ExplorePositionError::DatabaseFailed(detail.clone()),
    }
}
