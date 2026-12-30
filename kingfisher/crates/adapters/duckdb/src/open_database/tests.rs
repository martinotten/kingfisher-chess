use std::fs;
use std::path::Path;

use duckdb::Connection;
use tempfile::tempdir;

use super::store_schema;
use super::check_source::{map_engine_error, map_io};
use super::{CURRENT_FORMAT_VERSION, OpenError, OpenOutcome, open_database};

fn make_database(path: &Path, title: &str, description: &str) {
    let connection = Connection::open(path).unwrap();
    store_schema::create_schema(&connection, title, description).unwrap();
    connection.execute_batch("CHECKPOINT;").unwrap();
}

fn make_version(path: &Path, version: &str) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute("UPDATE db_info SET value = ? WHERE name = 'format_version';", [version])
        .unwrap();
    connection.execute_batch("CHECKPOINT;").unwrap();
}

#[test]
fn a_current_database_opens_writable_and_is_shared_by_path() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("games.duckdb");
    make_database(&path, "Title", "Description");
    let first = open_database(&path).unwrap();
    assert!(matches!(first, OpenOutcome::Writable(_)));
    assert_eq!(first.database().version(), CURRENT_FORMAT_VERSION);
    assert!(!first.database().is_read_only());
    assert_eq!(first.database().path(), fs::canonicalize(&path).unwrap());
    let second = open_database(&path).unwrap();
    let connection = second.database().connection().unwrap();
    let settings: (bool, bool) = connection
        .query_row(
            "SELECT current_setting('autoinstall_known_extensions')::BOOLEAN,
                    current_setting('autoload_known_extensions')::BOOLEAN;",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(settings, (false, false));
    let title = store_schema::read_info(&connection, "title").unwrap();
    assert_eq!(title.as_deref(), Some("Title"));
    let description = store_schema::read_info(&connection, "description").unwrap();
    assert_eq!(description.as_deref(), Some("Description"));
    assert_eq!(store_schema::read_info(&connection, "missing").unwrap(), None);
    drop(connection);
    drop(first);
    let taken = second.into_database();
    assert!(!taken.is_read_only());
    drop(taken);
    let reopened = open_database(&path).unwrap();
    assert!(!reopened.database().is_read_only());
    assert!(!reopened.into_database().is_read_only());
}

#[test]
fn a_newer_format_opens_read_only_and_is_never_rewritten() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("new.duckdb");
    make_database(&path, "New", "");
    make_version(&path, "2");
    let before = fs::read(&path).unwrap();
    let outcome = open_database(&path).unwrap();
    match &outcome {
        OpenOutcome::NewerFormat(newer) => {
            assert_eq!(newer.version(), 2);
            assert!(newer.database().is_read_only());
            assert_eq!(newer.database().path(), fs::canonicalize(&path).unwrap());
            assert!(newer.database().write_session().is_err());
        }
        OpenOutcome::Writable(_) => panic!("newer format opened writable"),
    }
    let connection = outcome.database().connection().unwrap();
    assert_eq!(store_schema::read_format_version(&connection, &path).unwrap(), 2);
    drop(connection);
    let again = open_database(&path).unwrap();
    assert!(matches!(again, OpenOutcome::NewerFormat(_)));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(!dir.path().join("new.duckdb.wal").exists());
    let _database = outcome.into_database();
    if let OpenOutcome::NewerFormat(newer) = again {
        assert_eq!(newer.version(), 2);
        assert!(newer.database().is_read_only());
        assert!(newer.into_database().is_read_only());
    } else {
        panic!("newer format opened writable");
    }
    let third = open_database(&path).unwrap();
    assert!(third.into_database().is_read_only());
}

#[test]
fn missing_empty_and_non_database_files_have_distinct_errors() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.duckdb");
    assert_eq!(
        open_database(&missing).err(),
        Some(OpenError::NotFound(missing.clone()))
    );
    let empty = dir.path().join("empty.duckdb");
    fs::write(&empty, b"").unwrap();
    assert_eq!(
        open_database(&empty).err(),
        Some(OpenError::EmptyFile(empty.clone()))
    );
    let text = dir.path().join("text.duckdb");
    fs::write(&text, b"not a database at all").unwrap();
    assert_eq!(
        open_database(&text).err(),
        Some(OpenError::NotADatabase(text.clone()))
    );
    let short = dir.path().join("short.duckdb");
    fs::write(&short, b"DUCK").unwrap();
    assert_eq!(
        open_database(&short).err(),
        Some(OpenError::NotADatabase(short.clone()))
    );
    let sqlite = dir.path().join("old.sqlite");
    fs::write(&sqlite, b"SQLite format 3\0rest of the file").unwrap();
    assert_eq!(
        open_database(&sqlite).err(),
        Some(OpenError::NotADatabase(sqlite.clone()))
    );
    let corrupt = dir.path().join("corrupt.duckdb");
    let mut bytes = vec![0_u8; 64];
    bytes[8..12].copy_from_slice(b"DUCK");
    fs::write(&corrupt, bytes).unwrap();
    assert_eq!(
        open_database(&corrupt).err(),
        Some(OpenError::NotADatabase(corrupt.clone()))
    );
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    assert_eq!(
        open_database(&folder).err(),
        Some(OpenError::NotAFile(folder))
    );
}

#[test]
fn older_and_invalid_format_markers_are_refused_without_changes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("older.duckdb");
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch("CREATE TABLE games (id INTEGER); CREATE TABLE db_info (name VARCHAR, value VARCHAR);")
            .unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }
    let before = fs::read(&path).unwrap();
    assert_eq!(
        open_database(&path).err(),
        Some(OpenError::OlderFormat(path.clone()))
    );
    assert_eq!(fs::read(&path).unwrap(), before);

    let invalid = dir.path().join("invalid.duckdb");
    make_database(&invalid, "", "");
    make_version(&invalid, "not-a-number");
    assert_eq!(
        open_database(&invalid).err(),
        Some(OpenError::InvalidFormat(invalid.clone()))
    );
    let zero = dir.path().join("zero.duckdb");
    make_database(&zero, "", "");
    make_version(&zero, "0");
    assert_eq!(
        open_database(&zero).err(),
        Some(OpenError::OlderFormat(zero.clone()))
    );
}

#[test]
fn a_replaced_file_is_reopened_instead_of_using_the_old_connection() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("replaced.duckdb");
    make_database(&path, "First", "");
    let first = open_database(&path).unwrap();
    let connection = first.database().connection().unwrap();
    assert_eq!(
        store_schema::read_info(&connection, "title").unwrap().as_deref(),
        Some("First")
    );
    drop(connection);
    fs::remove_file(&path).unwrap();
    make_database(&path, "Second", "");
    let second = open_database(&path).unwrap();
    let connection = second.database().connection().unwrap();
    assert_eq!(
        store_schema::read_info(&connection, "title").unwrap().as_deref(),
        Some("Second")
    );
    drop(connection);
    drop(first);
    drop(second);
}

#[test]
fn a_locked_database_is_reported_as_locked() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("locked.duckdb");
    make_database(&path, "", "");
    let holder = Connection::open(&path).unwrap();
    holder.execute_batch("BEGIN TRANSACTION;").unwrap();
    assert_eq!(
        open_database(&path).err(),
        Some(OpenError::Locked(path.clone()))
    );
    drop(holder);
}

#[cfg(unix)]
#[test]
fn a_read_only_folder_is_reported_for_writable_open() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let path = dir.path().join("readonly-folder.duckdb");
    make_database(&path, "", "");
    let original = fs::metadata(dir.path()).unwrap().permissions();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let result = open_database(&path);
    fs::set_permissions(dir.path(), original).unwrap();
    assert_eq!(result.err(), Some(OpenError::ReadOnlyFolder(path)));
}

#[cfg(unix)]
#[test]
fn a_newer_format_still_opens_in_a_read_only_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let path = dir.path().join("new-readonly.duckdb");
    make_database(&path, "", "");
    make_version(&path, "3");
    let original = fs::metadata(dir.path()).unwrap().permissions();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let result = open_database(&path);
    fs::set_permissions(dir.path(), original).unwrap();
    assert!(matches!(result, Ok(OpenOutcome::NewerFormat(_))));
}

#[test]
fn io_and_engine_error_messages_map_to_distinct_variants() {
    let path = Path::new("/tmp/x.duckdb");
    assert_eq!(
        map_io(path, std::io::Error::from(std::io::ErrorKind::NotFound)),
        OpenError::NotFound(path.to_path_buf())
    );
    assert_eq!(
        map_io(path, std::io::Error::from_raw_os_error(28)),
        OpenError::DiskFull(path.to_path_buf())
    );
    assert_eq!(
        map_io(path, std::io::Error::from_raw_os_error(122)),
        OpenError::DiskFull(path.to_path_buf())
    );
    assert_eq!(
        map_io(path, std::io::Error::from_raw_os_error(13)),
        OpenError::ReadOnlyFolder(path.to_path_buf())
    );
    assert_eq!(
        map_io(path, std::io::Error::from_raw_os_error(30)),
        OpenError::ReadOnlyFolder(path.to_path_buf())
    );
    assert_eq!(
        map_io(path, std::io::Error::other("x")),
        OpenError::Failed(path.to_path_buf())
    );
    assert_eq!(
        map_engine_error(path, "Could not set lock on file"),
        OpenError::Locked(path.to_path_buf())
    );
    assert_eq!(
        map_engine_error(path, "not a valid DuckDB database file"),
        OpenError::NotADatabase(path.to_path_buf())
    );
    assert_eq!(
        map_engine_error(path, "Permission denied"),
        OpenError::ReadOnlyFolder(path.to_path_buf())
    );
    assert_eq!(
        map_engine_error(path, "No space left on device"),
        OpenError::DiskFull(path.to_path_buf())
    );
    assert_eq!(
        map_engine_error(path, "something else"),
        OpenError::Failed(path.to_path_buf())
    );
}

#[test]
fn error_messages_name_the_problem() {
    let path = Path::new("/tmp/db.duckdb");
    let messages = [
        OpenError::NotFound(path.to_path_buf()).to_string(),
        OpenError::NotAFile(path.to_path_buf()).to_string(),
        OpenError::NotADatabase(path.to_path_buf()).to_string(),
        OpenError::EmptyFile(path.to_path_buf()).to_string(),
        OpenError::OlderFormat(path.to_path_buf()).to_string(),
        OpenError::InvalidFormat(path.to_path_buf()).to_string(),
        OpenError::Locked(path.to_path_buf()).to_string(),
        OpenError::ReadOnlyFolder(path.to_path_buf()).to_string(),
        OpenError::ReadOnly(path.to_path_buf()).to_string(),
        OpenError::DiskFull(path.to_path_buf()).to_string(),
        OpenError::Failed(path.to_path_buf()).to_string(),
    ];
    for message in &messages {
        assert!(message.contains("/tmp/db.duckdb") || message.contains("failed"));
    }
    assert!(messages[0].contains("not found"));
    assert!(messages[1].contains("regular file"));
    assert!(messages[2].contains("DuckDB"));
    assert!(messages[3].contains("empty"));
    assert!(messages[4].contains("older"));
    assert!(messages[5].contains("format version"));
    assert!(messages[6].contains("another program"));
    assert!(messages[7].contains("read-only"));
    assert!(messages[8].contains("read-only"));
    assert!(messages[9].contains("disk is full"));
    assert!(messages[10].contains("failed"));
}

#[test]
fn io_error_kinds_map_to_distinct_variants() {
    let path = Path::new("/tmp/x.duckdb");
    assert_eq!(
        map_io(path, std::io::Error::from(std::io::ErrorKind::StorageFull)),
        OpenError::DiskFull(path.to_path_buf())
    );
    assert_eq!(
        map_io(path, std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
        OpenError::ReadOnlyFolder(path.to_path_buf())
    );
    assert_eq!(
        map_io(path, std::io::Error::from(std::io::ErrorKind::ReadOnlyFilesystem)),
        OpenError::ReadOnlyFolder(path.to_path_buf())
    );
}
