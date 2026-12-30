//! Opens a puzzle database read-only and builds its owned handle.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use duckdb::{AccessMode, Config, Connection};

use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{OpenedPuzzleDatabase, SolvePuzzlesError};

use super::detect_schema::{self, Schema};
use super::query_handle::DuckDbPuzzleHandle;
use super::query_info;

/// Identity of a database file while its handle is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    len: u64,
    modified: Option<u128>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}

/// An open read-only connection together with its detected layout.
pub(crate) struct OpenedConnection {
    pub(crate) connection: Connection,
    pub(crate) schema: Schema,
    pub(crate) identity: FileIdentity,
}

const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

/// Opens the database, reads its summary and creates its owned handle.
pub(crate) fn open_database(
    path: &Path,
    cancel: &Cancel,
) -> Result<OpenedPuzzleDatabase, SolvePuzzlesError> {
    if cancel.is_cancelled() {
        return Err(SolvePuzzlesError::Cancelled);
    }
    let opened = open_connection(path)?;
    let info = query_info::query_info(&opened.connection, path, opened.schema)?;
    let handle = Arc::new(DuckDbPuzzleHandle::new(
        path.to_path_buf(),
        opened.connection,
        opened.schema,
        opened.identity,
    ));
    Ok(OpenedPuzzleDatabase { info, handle })
}

/// Opens one read-only connection after checking the file on disk.
pub(crate) fn open_connection(path: &Path) -> Result<OpenedConnection, SolvePuzzlesError> {
    let identity = check_path(path)?;
    let config = Config::default()
        .enable_autoload_extension(false)
        .and_then(|config| config.access_mode(AccessMode::ReadOnly))
        .and_then(|config| config.threads(16))
        .map_err(|error| {
            SolvePuzzlesError::DatabaseFailed(format!("could not configure DuckDB: {error}"))
        })?;
    let connection =
        Connection::open_with_flags(path, config).map_err(|error| map_engine(path, &error))?;
    let schema = detect_schema::detect(&connection, path)?;
    Ok(OpenedConnection {
        connection,
        schema,
        identity,
    })
}

/// Metadata identity of `path`, or a typed error when it is not a database.
pub(crate) fn check_path(path: &Path) -> Result<FileIdentity, SolvePuzzlesError> {
    let metadata = fs::metadata(path).map_err(|error| map_io(path, &error))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(SolvePuzzlesError::NotADatabase(path.to_path_buf()));
    }
    let mut header = [0_u8; 16];
    let read = File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_err(|error| map_io(path, &error));
    match read {
        Ok(()) if header.as_slice() == SQLITE_MAGIC => {
            Err(SolvePuzzlesError::LegacyDatabase(path.to_path_buf()))
        }
        Ok(()) | Err(SolvePuzzlesError::DatabaseNotFound(_)) => Ok(identity(path, &metadata)),
        Err(error) => Err(error),
    }
}

/// Current metadata identity of a database file, if it still exists.
pub(crate) fn current_identity(path: &Path) -> Result<FileIdentity, SolvePuzzlesError> {
    let metadata = fs::metadata(path).map_err(|error| map_io(path, &error))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(SolvePuzzlesError::NotADatabase(path.to_path_buf()));
    }
    Ok(identity(path, &metadata))
}

fn identity(path: &Path, metadata: &fs::Metadata) -> FileIdentity {
    let _ = path;
    FileIdentity {
        len: metadata.len(),
        modified: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos()),
        #[cfg(unix)]
        device: {
            use std::os::unix::fs::MetadataExt;
            metadata.dev()
        },
        #[cfg(unix)]
        inode: {
            use std::os::unix::fs::MetadataExt;
            metadata.ino()
        },
    }
}

pub(crate) fn map_engine(path: &Path, error: &duckdb::Error) -> SolvePuzzlesError {
    map_engine_message(path, &error.to_string())
}

/// Classifies one DuckDB error message with its file path.
pub(crate) fn map_engine_message(path: &Path, message: &str) -> SolvePuzzlesError {
    match crate::open_database::check_source::map_engine_error(path, message) {
        crate::open_database::OpenError::NotFound(_) => {
            SolvePuzzlesError::DatabaseNotFound(path.to_path_buf())
        }
        crate::open_database::OpenError::NotAFile(_)
        | crate::open_database::OpenError::NotADatabase(_)
        | crate::open_database::OpenError::EmptyFile(_)
        | crate::open_database::OpenError::OlderFormat(_)
        | crate::open_database::OpenError::InvalidFormat(_) => {
            SolvePuzzlesError::NotADatabase(path.to_path_buf())
        }
        crate::open_database::OpenError::Locked(_) => SolvePuzzlesError::Locked(path.to_path_buf()),
        crate::open_database::OpenError::ReadOnlyFolder(_)
        | crate::open_database::OpenError::ReadOnly(_) => {
            SolvePuzzlesError::ReadOnlyFolder(path.to_path_buf())
        }
        crate::open_database::OpenError::DiskFull(_) => {
            SolvePuzzlesError::DiskFull(path.to_path_buf())
        }
        crate::open_database::OpenError::Failed(_, detail) => {
            SolvePuzzlesError::DatabaseFailed(detail)
        }
    }
}

pub(crate) fn map_io(path: &Path, error: &io::Error) -> SolvePuzzlesError {
    match error.kind() {
        io::ErrorKind::NotFound => SolvePuzzlesError::DatabaseNotFound(path.to_path_buf()),
        io::ErrorKind::PermissionDenied => SolvePuzzlesError::ReadOnlyFolder(path.to_path_buf()),
        _ => SolvePuzzlesError::DatabaseFailed(error.to_string()),
    }
}
