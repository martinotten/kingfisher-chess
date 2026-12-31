//! DuckDB file catalogue behind the databases page.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use kingfisher_app::browse_databases::{
    DatabaseCatalogPort, DatabaseFile, DatabaseInfo, DatabaseRename, ManageDatabasesError,
};
use kingfisher_app::run_jobs::Cancel;

use crate::filter_games::interruptible;
use crate::open_database::store_schema::{self, HIGHEST_GAME_ID_KEY};
use crate::open_database::{
    OpenOutcome, open_database, open_read_only_for_search, wait_until_unused,
};

/// Lists, inspects, renames and trashes database files on disk.
#[derive(Debug, Default)]
pub struct DuckDbCatalog {
    inspected: Mutex<HashMap<PathBuf, CachedInspection>>,
}

impl DuckDbCatalog {
    /// Creates a catalogue with an empty metadata cache.
    pub fn new() -> Self {
        Self::default()
    }

    fn cached(
        &self,
        path: &Path,
        stamp: &FileStamp,
    ) -> Option<Result<DatabaseInfo, ManageDatabasesError>> {
        let cache = match self.inspected.lock() {
            Ok(cache) => cache,
            Err(_) => return None,
        };
        let entry = cache.get(path)?;
        (entry.stamp == *stamp).then(|| entry.result.clone())
    }

    fn remember(
        &self,
        path: &Path,
        stamp: FileStamp,
        result: &Result<DatabaseInfo, ManageDatabasesError>,
    ) {
        let mut cache = match self.inspected.lock() {
            Ok(cache) => cache,
            Err(poisoned) => poisoned.into_inner(),
        };
        cache.insert(
            path.to_path_buf(),
            CachedInspection {
                stamp,
                result: result.clone(),
            },
        );
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Clone, Debug)]
struct CachedInspection {
    stamp: FileStamp,
    result: Result<DatabaseInfo, ManageDatabasesError>,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let metadata = fs::metadata(path).ok()?;
    Some(FileStamp {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

impl DatabaseCatalogPort for DuckDbCatalog {
    fn list(
        &self,
        folder: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<DatabaseFile>, ManageDatabasesError> {
        if cancel.is_cancelled() {
            return Err(ManageDatabasesError::Cancelled);
        }
        let entries = fs::read_dir(folder)
            .map_err(|_| ManageDatabasesError::FolderUnreadable(folder.to_path_buf()))?;
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "duckdb") {
                continue;
            }
            match entry.metadata() {
                Ok(metadata) if metadata.is_file() => files.push(DatabaseFile {
                    path,
                    bytes: metadata.len(),
                }),
                Ok(_) => {}
                Err(_) => files.push(DatabaseFile { path, bytes: 0 }),
            }
        }
        files.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(files)
    }

    fn inspect(&self, path: &Path, cancel: &Cancel) -> Result<DatabaseInfo, ManageDatabasesError> {
        if cancel.is_cancelled() {
            return Err(ManageDatabasesError::Cancelled);
        }
        let stamp = file_stamp(path);
        if let Some(stamp) = &stamp
            && let Some(result) = self.cached(path, stamp)
        {
            return result;
        }
        let result = inspect_file(path, cancel);
        if let Some(stamp) = stamp
            && !matches!(result, Err(ManageDatabasesError::Cancelled))
        {
            self.remember(path, stamp, &result);
        }
        result
    }

    fn rename(&self, rename: &DatabaseRename) -> Result<(), ManageDatabasesError> {
        validate_rename(rename)?;
        write_labels(rename)?;
        if rename.from == rename.to {
            return Ok(());
        }
        fs::rename(&rename.from, &rename.to).map_err(|error| rename_error(&rename.from, &error))
    }

    fn remove(&self, path: &Path) -> Result<(), ManageDatabasesError> {
        if !wait_until_unused(path) {
            return Err(ManageDatabasesError::InUse(path.to_path_buf()));
        }
        if !path.exists() {
            return Err(ManageDatabasesError::NotFound(path.to_path_buf()));
        }
        if !path.is_file() {
            return Err(ManageDatabasesError::File("not a database file".into()));
        }
        let mut targets = vec![path.to_path_buf()];
        let wal = wal_path(path);
        if wal.exists() {
            targets.push(wal);
        }
        trash::delete_all(&targets)
            .map_err(|error| ManageDatabasesError::TrashFailed(error.to_string()))
    }
}

fn inspect_file(path: &Path, cancel: &Cancel) -> Result<DatabaseInfo, ManageDatabasesError> {
    let (connection, _lease) =
        open_read_only_for_search(path).map_err(|error| unreadable(path, &error.to_string()))?;
    interruptible(
        &connection,
        cancel,
        || read_metadata(path, &connection),
        || ManageDatabasesError::Cancelled,
    )
}

fn validate_rename(rename: &DatabaseRename) -> Result<(), ManageDatabasesError> {
    if rename.to.file_name().is_none_or(|name| name.is_empty()) {
        return Err(ManageDatabasesError::InvalidName);
    }
    if !rename.from.is_file() {
        return Err(ManageDatabasesError::NotFound(rename.from.clone()));
    }
    if !wait_until_unused(&rename.from) {
        return Err(ManageDatabasesError::InUse(rename.from.clone()));
    }
    if !is_same_file(rename) && (rename.to.exists() || wal_path(&rename.to).exists()) {
        return Err(ManageDatabasesError::AlreadyExists(rename.to.clone()));
    }
    if let Some(parent) = rename.to.parent()
        && !parent.as_os_str().is_empty()
        && !parent.is_dir()
    {
        return Err(ManageDatabasesError::NotFound(rename.to.clone()));
    }
    Ok(())
}

/// The name stays, or only its case changes in a folder that ignores case.
fn is_same_file(rename: &DatabaseRename) -> bool {
    rename.from == rename.to
        || fs::canonicalize(&rename.to)
            .is_ok_and(|to| fs::canonicalize(&rename.from).is_ok_and(|from| from == to))
}

/// Title and description live inside the file.
fn write_labels(rename: &DatabaseRename) -> Result<(), ManageDatabasesError> {
    let failed = |reason: String| ManageDatabasesError::File(reason);
    let database = match open_database(&rename.from).map_err(|error| failed(error.to_string()))? {
        OpenOutcome::Writable(database) => database,
        OpenOutcome::NewerFormat(_) | OpenOutcome::ReadOnlyPlace(_) => {
            return Err(failed("the database cannot be changed".into()));
        }
    };
    let session = database
        .write_session()
        .map_err(|error| failed(error.to_string()))?;
    replace_labels(session.connection(), rename).map_err(|error| failed(error.to_string()))
}

fn replace_labels(connection: &duckdb::Connection, rename: &DatabaseRename) -> duckdb::Result<()> {
    let transaction = connection.unchecked_transaction()?;
    store_schema::write_info(&transaction, "title", &rename.title)?;
    store_schema::write_info(&transaction, "description", &rename.description)?;
    transaction.commit()?;
    // The file is renamed alone, so nothing may be left in the file beside it.
    connection.execute_batch("CHECKPOINT;")
}

fn rename_error(from: &Path, error: &std::io::Error) -> ManageDatabasesError {
    if error.kind() == std::io::ErrorKind::NotFound {
        ManageDatabasesError::NotFound(from.to_path_buf())
    } else {
        ManageDatabasesError::File(error.to_string())
    }
}

fn wal_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".wal");
    PathBuf::from(name)
}

fn unreadable(path: &Path, reason: &str) -> ManageDatabasesError {
    ManageDatabasesError::DatabaseUnreadable {
        path: path.to_path_buf(),
        reason: reason.to_owned(),
    }
}

fn read_metadata(
    path: &Path,
    connection: &duckdb::Connection,
) -> Result<DatabaseInfo, ManageDatabasesError> {
    let failed = |error: duckdb::Error| unreadable(path, &error.to_string());
    let title = store_schema::read_info(connection, "title")
        .map_err(failed)?
        .unwrap_or_default();
    let description = store_schema::read_info(connection, "description")
        .map_err(failed)?
        .unwrap_or_default();
    let highest_text = store_schema::read_info(connection, HIGHEST_GAME_ID_KEY)
        .map_err(failed)?
        .unwrap_or_default();
    let stored_games: u64 = highest_text.trim().parse().unwrap_or(0);
    let counted: i64 = connection
        .query_row("SELECT COUNT(*) FROM games;", [], |row| row.get(0))
        .map_err(failed)?;
    let games = u64::try_from(counted).unwrap_or(stored_games);
    let players: i64 = connection
        .query_row(
            "WITH names AS ( \
             SELECT white AS name FROM games \
             WHERE white IS NOT NULL AND white <> '' AND white <> 'Unknown' \
             UNION \
             SELECT black FROM games \
             WHERE black IS NOT NULL AND black <> '' AND black <> 'Unknown' \
             ) SELECT COUNT(*) FROM names;",
            [],
            |row| row.get(0),
        )
        .map_err(failed)?;
    let (first_key, last_key): (Option<i32>, Option<i32>) = connection
        .query_row(
            "SELECT MIN(date_key), MAX(date_key) FROM games WHERE date_key > 0;",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(failed)?;
    Ok(DatabaseInfo {
        title,
        description,
        games,
        players: u64::try_from(players).unwrap_or(0),
        first_year: first_key.and_then(year_from_key),
        last_year: last_key.and_then(year_from_key),
    })
}

fn year_from_key(key: i32) -> Option<u16> {
    let year = key / 10_000;
    (1..=9999).contains(&year).then_some(year as u16)
}

#[cfg(test)]
#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "catalogue tests walk file errors and cleanup in sequence"
)]
mod tests {
    use std::fs;
    use std::path::Path;

    use duckdb::{Connection, params};
    use kingfisher_app::browse_databases::{
        DatabaseCatalogPort, DatabaseRename, ManageDatabasesError,
    };
    use kingfisher_app::run_jobs::Cancel;

    use super::DuckDbCatalog;
    use crate::open_database::open_database;
    use crate::open_database::store_schema;
    use crate::store_game;

    fn create_database_with(path: &Path, title: &str) {
        let connection = Connection::open(path).unwrap();
        store_schema::create_schema(&connection, title, "Test database").unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }

    fn append(connection: &Connection, pgn: &str, id: u32) {
        let stored = store_game::encode_plain_pgn(pgn).unwrap().unwrap();
        let mut appender = store_schema::game_appender(connection).unwrap();
        appender
            .append_row(params![
                id,
                stored.fingerprint,
                stored.white,
                stored.white_rating,
                stored.white_title,
                stored.black,
                stored.black_rating,
                stored.black_title,
                stored.event,
                stored.site,
                stored.round,
                stored.date,
                stored.date_key,
                stored.result(),
                stored.time_control,
                stored.ply_count,
                stored.start_fen,
                stored.moves,
                stored.tag_names,
                stored.tag_values,
                stored.movetext,
            ])
            .unwrap();
        appender.flush().unwrap();
        drop(appender);
    }

    fn import_two(path: &Path) {
        let connection = Connection::open(path).unwrap();
        append(
            &connection,
            "[White \"Alice\"]\n[Black \"Bob\"]\n[Date \"2024.01.02\"]\n\n1. e4 e5 *",
            1,
        );
        append(
            &connection,
            "[White \"Alice\"]\n[Black \"Carol\"]\n[Date \"2023.05.06\"]\n\n1. d4 d5 *",
            2,
        );
        connection.execute_batch("CHECKPOINT;").unwrap();
    }

    #[test]
    fn list_shows_files_and_inspect_reads_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("games.duckdb");
        create_database_with(&path, "My Games");
        import_two(&path);
        fs::write(dir.path().join("notes.txt"), "ignored").unwrap();
        fs::create_dir(dir.path().join("nested.duckdb")).unwrap();
        let catalog = DuckDbCatalog::new();
        let files = catalog.list(dir.path(), &Cancel::new()).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, path);
        assert!(files[0].bytes > 0);
        let info = catalog.inspect(&path, &Cancel::new()).unwrap();
        assert_eq!(info.title, "My Games");
        assert_eq!(info.description, "Test database");
        assert_eq!(info.games, 2);
        assert_eq!(info.players, 3);
        assert_eq!(info.first_year, Some(2023));
        assert_eq!(info.last_year, Some(2024));
    }

    #[test]
    fn inspect_reports_broken_older_and_cancelled_files_without_hiding_others() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("a.duckdb");
        let broken = dir.path().join("b.duckdb");
        let old = dir.path().join("c.duckdb");
        create_database_with(&good, "Good");
        create_database_with(&broken, "Broken");
        let connection = Connection::open(&broken).unwrap();
        connection
            .execute_batch("ALTER TABLE games RENAME TO gone; CHECKPOINT;")
            .unwrap();
        drop(connection);
        create_database_with(&old, "Old");
        let connection = Connection::open(&old).unwrap();
        connection
            .execute_batch(
                "UPDATE db_info SET value = '0' WHERE name = 'format_version'; CHECKPOINT;",
            )
            .unwrap();
        drop(connection);
        let catalog = DuckDbCatalog::new();
        let files = catalog.list(dir.path(), &Cancel::new()).unwrap();
        assert_eq!(files.len(), 3);
        assert!(catalog.inspect(&good, &Cancel::new()).is_ok());
        assert!(matches!(
            catalog.inspect(&broken, &Cancel::new()),
            Err(ManageDatabasesError::DatabaseUnreadable { .. })
        ));
        assert!(matches!(
            catalog.inspect(&old, &Cancel::new()),
            Err(ManageDatabasesError::DatabaseUnreadable { .. })
        ));
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(
            catalog.inspect(&good, &cancel),
            Err(ManageDatabasesError::Cancelled)
        );
        assert_eq!(
            catalog.list(dir.path(), &cancel),
            Err(ManageDatabasesError::Cancelled)
        );
        assert!(matches!(
            catalog.list(&dir.path().join("missing"), &Cancel::new()),
            Err(ManageDatabasesError::FolderUnreadable(_))
        ));
    }

    #[test]
    fn rename_moves_the_database_with_new_labels_and_reports_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.duckdb");
        create_database_with(&path, "A");
        let catalog = DuckDbCatalog::new();
        let missing = DatabaseRename {
            from: dir.path().join("missing.duckdb"),
            to: dir.path().join("gone.duckdb"),
            title: "New title".into(),
            description: "New description".into(),
        };
        assert!(matches!(
            catalog.rename(&missing),
            Err(ManageDatabasesError::NotFound(_))
        ));
        let invalid = DatabaseRename {
            from: path.clone(),
            to: Path::new("/").to_path_buf(),
            title: "New title".into(),
            description: "New description".into(),
        };
        assert_eq!(
            catalog.rename(&invalid),
            Err(ManageDatabasesError::InvalidName)
        );
        let target = dir.path().join("b.duckdb");
        fs::write(&target, "exists").unwrap();
        let exists = DatabaseRename {
            from: path.clone(),
            to: target.clone(),
            title: "New title".into(),
            description: "New description".into(),
        };
        assert!(matches!(
            catalog.rename(&exists),
            Err(ManageDatabasesError::AlreadyExists(_))
        ));
        let too_long = DatabaseRename {
            from: path.clone(),
            to: dir.path().join(format!("{}.duckdb", "x".repeat(300))),
            title: "New title".into(),
            description: "New description".into(),
        };
        assert!(matches!(
            catalog.rename(&too_long),
            Err(ManageDatabasesError::File(_))
        ));
        fs::remove_file(&target).unwrap();
        let missing_parent = DatabaseRename {
            from: path.clone(),
            to: dir.path().join("missing").join("b.duckdb"),
            title: "New title".into(),
            description: "New description".into(),
        };
        assert!(matches!(
            catalog.rename(&missing_parent),
            Err(ManageDatabasesError::NotFound(_))
        ));
        let rename = DatabaseRename {
            from: path.clone(),
            to: target.clone(),
            title: "New title".into(),
            description: "New description".into(),
        };
        catalog.rename(&rename).unwrap();
        assert!(!path.exists());
        let left = fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(left, 1, "nothing stays beside the renamed file");
        let info = catalog.inspect(&target, &Cancel::new()).unwrap();
        assert_eq!(info.title, "New title");
        assert_eq!(info.description, "New description");
        let only_labels = DatabaseRename {
            from: target.clone(),
            to: target.clone(),
            title: "It's \"mine\"".into(),
            description: String::new(),
        };
        catalog.rename(&only_labels).unwrap();
        let info = DuckDbCatalog::new()
            .inspect(&target, &Cancel::new())
            .unwrap();
        assert_eq!(
            (info.title.as_str(), info.description.as_str()),
            ("It's \"mine\"", "")
        );
    }

    #[test]
    fn a_rename_into_a_missing_folder_names_the_missing_target() {
        let dir = tempfile::tempdir().unwrap();
        let rename = DatabaseRename {
            from: dir.path().join("a.duckdb"),
            to: dir.path().join("missing/b.duckdb"),
            title: "New title".into(),
            description: "New description".into(),
        };
        create_database_with(&rename.from, "A");
        let refused = DuckDbCatalog::new().rename(&rename);
        assert_eq!(refused, Err(ManageDatabasesError::NotFound(rename.to)));
        assert!(rename.from.exists());
    }

    #[test]
    fn busy_files_refuse_rename_and_remove_and_remove_trashes_wal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.duckdb");
        create_database_with(&path, "A");
        let wal = dir.path().join("a.duckdb.wal");
        fs::write(&wal, "wal").unwrap();
        let catalog = DuckDbCatalog::new();
        let handle = open_database(&path).unwrap();
        let info = catalog.inspect(&path, &Cancel::new()).unwrap();
        assert_eq!(info.title, "A", "reading beside other work is fine");
        let rename = DatabaseRename {
            from: path.clone(),
            to: dir.path().join("b.duckdb"),
            title: "New title".into(),
            description: "New description".into(),
        };
        assert!(matches!(
            catalog.rename(&rename),
            Err(ManageDatabasesError::InUse(_))
        ));
        assert!(matches!(
            catalog.remove(&path),
            Err(ManageDatabasesError::InUse(_))
        ));
        drop(handle);
        let (connection, lease) = crate::open_database::open_read_only_for_search(&path).unwrap();
        assert!(matches!(
            catalog.remove(&path),
            Err(ManageDatabasesError::InUse(_))
        ));
        drop(lease);
        drop(connection);
        catalog.remove(&path).unwrap();
        assert!(!path.exists());
        assert!(!wal.exists());
        assert!(matches!(
            catalog.remove(&path),
            Err(ManageDatabasesError::NotFound(_))
        ));
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).unwrap();
        assert!(matches!(
            catalog.remove(&folder),
            Err(ManageDatabasesError::File(_))
        ));
    }

    #[test]
    fn inspect_remembers_results_per_path_size_and_modification_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.duckdb");
        create_database_with(&path, "First");
        import_two(&path);
        let catalog = DuckDbCatalog::new();
        let info = catalog.inspect(&path, &Cancel::new()).unwrap();
        assert_eq!(info.title, "First");
        let metadata = fs::metadata(&path).unwrap();
        let len = metadata.len();
        let modified = metadata.modified().unwrap();
        fs::write(&path, vec![0_u8; len as usize]).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified))
            .unwrap();
        assert_eq!(
            catalog.inspect(&path, &Cancel::new()).unwrap().title,
            "First",
            "same size and modification time reuse the cached metadata"
        );
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(
                fs::FileTimes::new().set_modified(modified + std::time::Duration::from_secs(1)),
            )
            .unwrap();
        assert!(matches!(
            catalog.inspect(&path, &Cancel::new()),
            Err(ManageDatabasesError::DatabaseUnreadable { .. })
        ));
        fs::remove_file(&path).unwrap();
        create_database_with(&path, "Replaced");
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(
                fs::FileTimes::new().set_modified(modified + std::time::Duration::from_secs(2)),
            )
            .unwrap();
        assert_eq!(
            catalog.inspect(&path, &Cancel::new()).unwrap().title,
            "Replaced"
        );
        let other = dir.path().join("b.duckdb");
        create_database_with(&other, "Second");
        assert_eq!(
            catalog.inspect(&other, &Cancel::new()).unwrap().title,
            "Second"
        );
    }
}
