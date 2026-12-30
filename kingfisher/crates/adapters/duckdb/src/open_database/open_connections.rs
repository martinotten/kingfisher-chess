//! The connection registry and its read-only and writable handles.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use duckdb::{AccessMode, Config, Connection};

use super::check_source::{self, FileIdentity};
use super::error::OpenError;
use super::store_schema::{self, CURRENT_FORMAT_VERSION};

type Registry = Mutex<HashMap<PathBuf, Weak<PathSlot>>>;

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

#[cfg(test)]
static SLOW_OPEN: Mutex<Option<SlowOpen>> = Mutex::new(None);

#[cfg(test)]
struct SlowOpen {
    path: PathBuf,
    entered: Arc<std::sync::Barrier>,
    release: Arc<std::sync::Barrier>,
}

#[cfg(test)]
pub(crate) fn install_slow_open(
    path: PathBuf,
    entered: Arc<std::sync::Barrier>,
    release: Arc<std::sync::Barrier>,
) {
    *lock(&SLOW_OPEN) = Some(SlowOpen {
        path,
        entered,
        release,
    });
}

#[cfg(test)]
fn wait_for_test_gate(path: &Path) {
    let gate = {
        let mut hook = lock(&SLOW_OPEN);
        if hook.as_ref().is_some_and(|gate| gate.path == path) {
            hook.take()
        } else {
            None
        }
    };
    if let Some(gate) = gate {
        gate.entered.wait();
        gate.release.wait();
    }
}

#[cfg(not(test))]
fn wait_for_test_gate(_path: &Path) {}

fn open_fresh(
    path: &Path,
    identity: FileIdentity,
    slot: &Arc<PathSlot>,
) -> Result<OpenOutcome, OpenError> {
    wait_for_test_gate(path);
    let read_config = config_for(path, AccessMode::ReadOnly, false)?;
    let probe = Connection::open_with_flags(path, read_config)
        .map_err(|error| store_schema::engine_error(path, &error))?;
    let version = store_schema::read_format_version(&probe, path)?;
    if version > CURRENT_FORMAT_VERSION {
        return Ok(finish_open(
            OpenTarget {
                path,
                identity,
                slot,
            },
            version,
            probe,
            AccessKind::NewerFormat,
        ));
    }
    if version < CURRENT_FORMAT_VERSION {
        return Err(OpenError::OlderFormat(path.to_path_buf()));
    }
    drop(probe);
    let write_config = config_for(path, AccessMode::ReadWrite, true)?;
    match Connection::open_with_flags(path, write_config) {
        Ok(connection) => Ok(finish_open(
            OpenTarget {
                path,
                identity,
                slot,
            },
            version,
            connection,
            AccessKind::Writable,
        )),
        Err(error) => match store_schema::engine_error(path, &error) {
            OpenError::ReadOnlyFolder(_) => open_read_only_place(path, identity, version, slot),
            mapped => Err(mapped),
        },
    }
}

fn open_read_only_place(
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
    fn opening_one_slow_database_does_not_block_another_path() {
        use std::sync::{Arc, Barrier, mpsc};
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.duckdb");
        let second = dir.path().join("second.duckdb");
        for path in [&first, &second] {
            let connection = Connection::open(path).unwrap();
            store_schema::create_schema(&connection, "Slow", "").unwrap();
            connection.execute_batch("CHECKPOINT;").unwrap();
        }
        let canonical = std::fs::canonicalize(&first).unwrap();
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        install_slow_open(canonical, Arc::clone(&entered), Arc::clone(&release));
        let slow = std::thread::spawn(move || open_database(&first));
        entered.wait();
        let (sender, receiver) = mpsc::channel();
        let other = std::thread::spawn(move || {
            let result = open_database(&second);
            sender.send(result.is_ok()).unwrap();
        });
        let received = receiver.recv_timeout(Duration::from_secs(2));
        release.wait();
        let slow_result = slow.join().unwrap();
        other.join().unwrap();
        assert!(slow_result.is_ok());
        assert!(received.expect("opening another path was blocked"));
    }
}
