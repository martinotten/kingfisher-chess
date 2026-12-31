//! The connection registry and its read-only and writable handles.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use duckdb::{AccessMode, Config, Connection};

use super::check_source::{self, FileIdentity};
use super::error::OpenError;
use super::store_schema::{self, CURRENT_FORMAT_VERSION};

mod mark_database_use;

pub(crate) use mark_database_use::{ReadOnlyLease, wait_until_unused};

type Registry = Mutex<HashMap<PathBuf, Weak<PathSlot>>>;

/// One used database file; it lives as long as a handle, search or opening uses it.
struct PathSlot {
    open_lock: Mutex<()>,
    current: Mutex<Weak<OpenDb>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccessKind {
    Writable,
    NewerFormat,
    ReadOnlyPlace,
}

struct OpenDb {
    path: PathBuf,
    version: u32,
    access: AccessKind,
    identity: FileIdentity,
    prototype: Mutex<Connection>,
    write_lock: Mutex<()>,
    _slot: Arc<PathSlot>,
}

/// The answer of opening an existing database file.
pub enum OpenOutcome {
    /// A current-format database opened read-write.
    Writable(Database),
    /// A newer-format database that is open read-only and was not modified.
    NewerFormat(NewerFormat),
    /// A current-format database opened read-only because its folder or media is read-only.
    ReadOnlyPlace(Database),
}

impl OpenOutcome {
    /// Borrows the open database handle.
    pub fn database(&self) -> &Database {
        match self {
            Self::Writable(database)
            | Self::NewerFormat(NewerFormat { database, .. })
            | Self::ReadOnlyPlace(database) => database,
        }
    }

    /// Takes the open database handle out of the answer.
    pub fn into_database(self) -> Database {
        match self {
            Self::Writable(database)
            | Self::NewerFormat(NewerFormat { database, .. })
            | Self::ReadOnlyPlace(database) => database,
        }
    }
}

/// A database written by a newer format, opened read-only.
pub struct NewerFormat {
    version: u32,
    database: Database,
}

impl NewerFormat {
    /// The format version found in the file.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The read-only database handle.
    pub fn database(&self) -> &Database {
        &self.database
    }

    /// Takes the read-only database handle.
    pub fn into_database(self) -> Database {
        self.database
    }
}

/// A handle to one open database file.
#[derive(Clone)]
pub struct Database {
    inner: Arc<OpenDb>,
}

impl Database {
    /// The canonical path of the database file.
    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    /// The format version stored in the file.
    pub fn version(&self) -> u32 {
        self.inner.version
    }

    /// Whether the handle was opened read-only.
    pub fn is_read_only(&self) -> bool {
        self.inner.access != AccessKind::Writable
    }

    /// Highest game id covered by the derived position index.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the metadata cannot be read.
    pub fn position_index_boundary(&self) -> Result<u32, OpenError> {
        let connection = self.connection()?;
        store_schema::read_counter(&connection, store_schema::POSITIONS_THROUGH_KEY)
            .map_err(|error| store_schema::engine_error(&self.inner.path, &error))
    }

    pub(crate) fn connection(&self) -> Result<Connection, OpenError> {
        let prototype = lock(&self.inner.prototype);
        prototype
            .try_clone()
            .map_err(|error| OpenError::Failed(self.inner.path.clone(), error.to_string()))
    }

    pub(crate) fn write_session(&self) -> Result<WriteSession<'_>, OpenError> {
        if self.inner.access != AccessKind::Writable {
            return Err(OpenError::ReadOnlyFolder(self.inner.path.clone()));
        }
        let guard = lock(&self.inner.write_lock);
        let prototype = lock(&self.inner.prototype);
        let connection = prototype
            .try_clone()
            .map_err(|error| OpenError::Failed(self.inner.path.clone(), error.to_string()))?;
        drop(prototype);
        Ok(WriteSession {
            _guard: guard,
            connection,
        })
    }
}

/// A connection that holds the per-file write lock.
pub(crate) struct WriteSession<'a> {
    _guard: MutexGuard<'a, ()>,
    connection: Connection,
}

impl WriteSession<'_> {
    pub(crate) fn connection(&self) -> &Connection {
        &self.connection
    }
}

/// Opens an existing database file, sharing one connection owner per path.
///
/// # Errors
///
/// Returns a typed error for a missing, empty, non-DuckDB, older, locked or
/// read-only location. A newer format is not an error; it is returned as
/// [`OpenOutcome::NewerFormat`] and stays read-only.
pub fn open_database(path: &Path) -> Result<OpenOutcome, OpenError> {
    let (canonical, identity) = check_source::preflight(path)?;
    let slot = slot_for(&canonical);
    let _opening = lock(&slot.open_lock);
    {
        let current = lock(&slot.current);
        if let Some(existing) = current.upgrade()
            && existing.identity == identity
        {
            return Ok(outcome_for(existing));
        }
    }
    let outcome = open_fresh(&canonical, identity, &slot)?;
    let inner = Arc::clone(&outcome.database().inner);
    *lock(&slot.current) = Arc::downgrade(&inner);
    Ok(outcome)
}

/// Opens a read-only connection for one search call and marks the file busy.
pub(crate) fn open_read_only_for_search(
    path: &Path,
) -> Result<(Connection, ReadOnlyLease), OpenError> {
    let (canonical, _) = check_source::preflight(path)?;
    let slot = slot_for(&canonical);
    let lease = ReadOnlyLease::new(slot);
    let config = config_for(&canonical, AccessMode::ReadOnly, false)?;
    let connection = Connection::open_with_flags(&canonical, config)
        .map_err(|error| store_schema::engine_error(&canonical, &error))?;
    let version = store_schema::read_format_version(&connection, &canonical)?;
    if version < CURRENT_FORMAT_VERSION {
        return Err(OpenError::OlderFormat(canonical));
    }
    Ok((connection, lease))
}

/// Puts `new` in the place of a database file nobody uses. Returns false when it stays in use.
///
/// Openings wait meanwhile, so none of them can write into the file that goes away.
pub(crate) fn replace_closed_file(path: &Path, new: &Path) -> std::io::Result<bool> {
    wait_until_unused(path);
    let slot = slot_for(path);
    let _opening = lock(&slot.open_lock);
    if Arc::strong_count(&slot) > 1 {
        return Ok(false);
    }
    std::fs::rename(new, path)?;
    Ok(true)
}

fn slot_for(path: &Path) -> Arc<PathSlot> {
    let mut registry = lock(registry());
    registry.retain(|_, weak| weak.strong_count() > 0);
    if let Some(slot) = registry.get(path).and_then(Weak::upgrade) {
        return slot;
    }
    let slot = Arc::new(PathSlot {
        open_lock: Mutex::new(()),
        current: Mutex::new(Weak::new()),
    });
    registry.insert(path.to_path_buf(), Arc::downgrade(&slot));
    slot
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn outcome_for(inner: Arc<OpenDb>) -> OpenOutcome {
    match inner.access {
        AccessKind::Writable => OpenOutcome::Writable(Database { inner }),
        AccessKind::NewerFormat => {
            let version = inner.version;
            OpenOutcome::NewerFormat(NewerFormat {
                version,
                database: Database { inner },
            })
        }
        AccessKind::ReadOnlyPlace => OpenOutcome::ReadOnlyPlace(Database { inner }),
    }
}

fn open_fresh(
    path: &Path,
    identity: FileIdentity,
    slot: &Arc<PathSlot>,
) -> Result<OpenOutcome, OpenError> {
    let write_config = config_for(path, AccessMode::ReadWrite, true)?;
    match Connection::open_with_flags(path, write_config) {
        Ok(connection) => {
            let version = store_schema::read_format_version(&connection, path)?;
            if version > CURRENT_FORMAT_VERSION {
                drop(connection);
                return open_newer_read_only(path, identity, version, slot);
            }
            if version < CURRENT_FORMAT_VERSION {
                return Err(OpenError::OlderFormat(path.to_path_buf()));
            }
            Ok(finish_open(
                OpenTarget {
                    path,
                    identity,
                    slot,
                },
                version,
                connection,
                AccessKind::Writable,
            ))
        }
        Err(error) => match store_schema::engine_error(path, &error) {
            OpenError::ReadOnlyFolder(_) => open_read_only_place(path, identity, slot),
            mapped => Err(mapped),
        },
    }
}

fn open_newer_read_only(
    path: &Path,
    identity: FileIdentity,
    version: u32,
    slot: &Arc<PathSlot>,
) -> Result<OpenOutcome, OpenError> {
    let read_config = config_for(path, AccessMode::ReadOnly, false)?;
    let connection = Connection::open_with_flags(path, read_config)
        .map_err(|error| store_schema::engine_error(path, &error))?;
    Ok(finish_open(
        OpenTarget {
            path,
            identity,
            slot,
        },
        version,
        connection,
        AccessKind::NewerFormat,
    ))
}

fn open_read_only_place(
    path: &Path,
    identity: FileIdentity,
    slot: &Arc<PathSlot>,
) -> Result<OpenOutcome, OpenError> {
    let read_config = config_for(path, AccessMode::ReadOnly, false)?;
    let connection = Connection::open_with_flags(path, read_config)
        .map_err(|error| store_schema::engine_error(path, &error))?;
    let stored = store_schema::read_format_version(&connection, path)?;
    if stored > CURRENT_FORMAT_VERSION {
        return Ok(finish_open(
            OpenTarget {
                path,
                identity,
                slot,
            },
            stored,
            connection,
            AccessKind::NewerFormat,
        ));
    }
    if stored < CURRENT_FORMAT_VERSION {
        return Err(OpenError::OlderFormat(path.to_path_buf()));
    }
    Ok(finish_open(
        OpenTarget {
            path,
            identity,
            slot,
        },
        stored,
        connection,
        AccessKind::ReadOnlyPlace,
    ))
}

#[derive(Clone, Copy)]
struct OpenTarget<'a> {
    path: &'a Path,
    identity: FileIdentity,
    slot: &'a Arc<PathSlot>,
}

fn finish_open(
    target: OpenTarget<'_>,
    version: u32,
    connection: Connection,
    access: AccessKind,
) -> OpenOutcome {
    let path = target.path;
    let inner = Arc::new(OpenDb {
        path: path.to_path_buf(),
        version,
        access,
        identity: target.identity,
        prototype: Mutex::new(connection),
        write_lock: Mutex::new(()),
        _slot: Arc::clone(target.slot),
    });
    outcome_for(inner)
}

fn config_for(path: &Path, mode: AccessMode, writable: bool) -> Result<Config, OpenError> {
    let mut config = Config::default()
        .enable_autoload_extension(false)
        .and_then(|config| config.access_mode(mode))
        .map_err(|error| OpenError::Failed(path.to_path_buf(), error.to_string()))?;
    if writable && let Some(folder) = path.parent() {
        let temp = folder.to_string_lossy().into_owned();
        config = config
            .with("temp_directory", temp)
            .and_then(|config| config.with("memory_limit", "512MB"))
            .map_err(|error| OpenError::Failed(path.to_path_buf(), error.to_string()))?;
    }
    Ok(config)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
fn reopen_many(path: &Path) {
    for _ in 0..20 {
        let outcome = open_database(path).unwrap();
        assert_eq!(outcome.database().version(), CURRENT_FORMAT_VERSION);
    }
}

/// Highest game id covered by the derived position index.
///
/// # Errors
///
/// Returns a typed error when the metadata cannot be read.
pub fn position_index_boundary(database: &Database) -> Result<u32, OpenError> {
    database.position_index_boundary()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn dead_registry_entries_are_dropped_on_the_next_open() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.duckdb");
        let second = dir.path().join("second.duckdb");
        for path in [&first, &second] {
            let connection = Connection::open(path).unwrap();
            connection
                .execute_batch(
                    "CREATE TABLE db_info (name VARCHAR, value VARCHAR);
                     INSERT INTO db_info VALUES ('format_version', '1');
                     CHECKPOINT;",
                )
                .unwrap();
        }
        let outcome = open_database(&first).unwrap();
        let key = std::fs::canonicalize(&first).unwrap();
        drop(outcome);
        let _held = open_database(&second).unwrap();
        let registry = lock(registry());
        assert!(!registry.contains_key(&key));
        assert!(registry.contains_key(&std::fs::canonicalize(&second).unwrap()));
    }

    #[test]
    fn a_poisoned_lock_still_serialises_access() {
        let mutex = Mutex::new(5_u32);
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = mutex.lock().unwrap();
            panic!("poison");
        }));
        assert!(poisoned.is_err());
        assert_eq!(*lock(&mutex), 5);
    }

    #[test]
    fn many_paths_open_and_close_concurrently_through_the_public_api() {
        use std::sync::{Arc, Barrier};

        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (0..4)
            .map(|index| {
                let path = dir.path().join(format!("concurrent-{index}.duckdb"));
                let connection = Connection::open(&path).unwrap();
                store_schema::create_schema(&connection, "Concurrent", "").unwrap();
                connection.execute_batch("CHECKPOINT;").unwrap();
                path
            })
            .collect();
        let barrier = Arc::new(Barrier::new(paths.len()));
        let mut handles = Vec::new();
        for path in paths {
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                reopen_many(&path);
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
    }

    #[test]
    fn a_read_only_place_handle_refuses_writes_and_reports_its_access() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("readonly.duckdb");
        {
            let connection = Connection::open(&path).unwrap();
            store_schema::create_schema(&connection, "Read", "").unwrap();
            connection.execute_batch("CHECKPOINT;").unwrap();
        }
        let (canonical, identity) = check_source::preflight(&path).unwrap();
        let slot = slot_for(&canonical);
        let outcome = open_read_only_place(&path, identity, &slot).unwrap();
        assert!(matches!(outcome, OpenOutcome::ReadOnlyPlace(_)));
        let database = outcome.database();
        assert!(database.is_read_only());
        assert!(matches!(
            database.write_session().err(),
            Some(OpenError::ReadOnlyFolder(_))
        ));
    }

    #[test]
    fn opening_read_only_place_on_a_missing_path_maps_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("valid.duckdb");
        {
            let connection = Connection::open(&path).unwrap();
            store_schema::create_schema(&connection, "Read", "").unwrap();
            connection.execute_batch("CHECKPOINT;").unwrap();
        }
        let (canonical, identity) = check_source::preflight(&path).unwrap();
        let slot = slot_for(&canonical);
        let missing = dir.path().join("missing.duckdb");
        assert!(open_read_only_place(&missing, identity, &slot).is_err());
    }

    #[test]
    fn read_only_place_classifies_newer_and_older_formats() {
        let dir = tempfile::tempdir().unwrap();
        for (name, version, newer) in [("newer.duckdb", "2", true), ("older.duckdb", "0", false)] {
            let path = dir.path().join(name);
            {
                let connection = Connection::open(&path).unwrap();
                store_schema::create_schema(&connection, "Version", "").unwrap();
                connection
                    .execute_batch(&format!(
                        "UPDATE db_info SET value = '{version}' WHERE name = 'format_version'; CHECKPOINT;"
                    ))
                    .unwrap();
            }
            let (canonical, identity) = check_source::preflight(&path).unwrap();
            let slot = slot_for(&canonical);
            let outcome = open_read_only_place(&path, identity, &slot);
            if newer {
                let outcome = outcome.unwrap();
                assert!(
                    matches!(outcome, OpenOutcome::NewerFormat(ref format) if format.version() == 2)
                );
            } else {
                assert_eq!(outcome.err(), Some(OpenError::OlderFormat(path)));
            }
        }
    }

    #[test]
    fn a_broken_info_table_maps_the_boundary_read_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken-info.duckdb");
        {
            let connection = Connection::open(&path).unwrap();
            store_schema::create_schema(&connection, "Info", "").unwrap();
            connection.execute_batch("CHECKPOINT;").unwrap();
        }
        let outcome = open_database(&path).unwrap();
        let database = outcome.into_database();
        database
            .connection()
            .unwrap()
            .execute_batch("DROP TABLE db_info;")
            .unwrap();
        assert!(matches!(
            database.position_index_boundary(),
            Err(OpenError::Failed(_, _))
        ));
    }
}
