//! Opens puzzle databases read-only, reusing a connection while the file is
//! still the same file on disk.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use duckdb::{AccessMode, Config, Connection};

use kingfisher_app::solve_puzzles::SolvePuzzlesError;

use super::detect_schema::{self, Schema};

/// An open read-only connection together with its detected layout.
pub(crate) struct OpenedDatabase {
    pub(crate) connection: Connection,
    pub(crate) schema: Schema,
    pub(crate) canonical: PathBuf,
    pub(crate) identity: FileIdentity,
}

struct CachedDatabase {
    connection: Connection,
    schema: Schema,
    identity: FileIdentity,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FileIdentity {
    len: u64,
    modified: Option<u128>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}

type Cache = Mutex<HashMap<PathBuf, CachedDatabase>>;

const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn open(path: &Path) -> Result<OpenedDatabase, SolvePuzzlesError> {
    let check = check_path(path)?;
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    {
        let mut guard = lock_cache();
        if let Some(cached) = guard.get(&canonical)
            && cached.identity == check
        {
            let connection = cached
                .connection
                .try_clone()
                .map_err(|error| map_engine(path, &error))?;
            let schema = cached.schema;
            let identity = cached.identity;
            return Ok(OpenedDatabase {
                connection,
                schema,
                canonical: canonical.clone(),
                identity,
            });
        }
        let _removed = guard.remove(&canonical);
    }
    let config = Config::default()
        .enable_autoload_extension(false)
        .and_then(|config| config.access_mode(AccessMode::ReadOnly))
        .map_err(|error| {
            SolvePuzzlesError::DatabaseFailed(format!("could not configure DuckDB: {error}"))
        })?;
    let connection =
        Connection::open_with_flags(path, config).map_err(|error| map_engine(path, &error))?;
    let schema = detect_schema::detect(&connection, path)?;
    let prototype = connection
        .try_clone()
        .map_err(|error| map_engine(path, &error))?;
    lock_cache().insert(
        canonical.clone(),
        CachedDatabase {
            connection,
            schema,
            identity: check,
        },
    );
    Ok(OpenedDatabase {
        connection: prototype,
        schema,
        canonical,
        identity: check,
    })
}

/// Drops a cached connection before the file is deleted or replaced.
pub(crate) fn forget(path: &Path) {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let _removed = lock_cache().remove(&canonical);
}

fn check_path(path: &Path) -> Result<FileIdentity, SolvePuzzlesError> {
    let metadata = fs::metadata(path).map_err(|error| map_io(path, &error))?;
    if !metadata.is_file() || metadata.len() == 0 {
        forget(path);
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

fn lock_cache() -> std::sync::MutexGuard<'static, HashMap<PathBuf, CachedDatabase>> {
    cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn map_engine(path: &Path, error: &duckdb::Error) -> SolvePuzzlesError {
    match crate::open_database::check_source::map_engine_error(path, &error.to_string()) {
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
        io::ErrorKind::NotFound => {
            forget(path);
            SolvePuzzlesError::DatabaseNotFound(path.to_path_buf())
        }
        io::ErrorKind::PermissionDenied => SolvePuzzlesError::ReadOnlyFolder(path.to_path_buf()),
        _ => SolvePuzzlesError::DatabaseFailed(error.to_string()),
    }
}
