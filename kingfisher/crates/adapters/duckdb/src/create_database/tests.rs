use std::fs;
use std::path::Path;

use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabasePort, CreateDatabaseRequest,
};
use kingfisher_app::run_jobs::Cancel;
use tempfile::tempdir;

use super::DuckDbCreator;
use crate::open_database::store_schema;
use crate::open_database::{OpenOutcome, open_database};

fn request(path: &Path) -> CreateDatabaseRequest {
    CreateDatabaseRequest {
        target: path.to_path_buf(),
        title: "My \"Games\" \\ Title".into(),
        description: "Line one\nLine two".into(),
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn creates_a_valid_database_with_title_and_description() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("games.duckdb");
    let created = DuckDbCreator::new()
        .create_database(&request(&path), &Cancel::new())
        .unwrap();
    assert_eq!(created.path, path);
    assert_eq!(created.title, "My \"Games\" \\ Title");
    assert_eq!(created.description, "Line one\nLine two");
    assert_eq!(names(dir.path()), vec!["games.duckdb"]);
    let outcome = open_database(&path).unwrap();
    assert!(matches!(outcome, OpenOutcome::Writable(_)));
    let connection = outcome.database().connection().unwrap();
    assert_metadata(&connection);
}

fn assert_metadata(connection: &duckdb::Connection) {
    let values = [
        ("title", Some("My \"Games\" \\ Title")),
        ("description", Some("Line one\nLine two")),
        ("format_version", Some("1")),
    ];
    for (name, expected) in values {
        let value = store_schema::read_info(connection, name).unwrap();
        assert_eq!(value.as_deref(), expected);
    }
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM games;", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn an_existing_target_is_never_overwritten() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("existing.duckdb");
    fs::write(&path, b"precious bytes").unwrap();
    let before = fs::read(&path).unwrap();
    let result = DuckDbCreator::new().create_database(&request(&path), &Cancel::new());
    assert_eq!(
        result,
        Err(CreateDatabaseError::AlreadyExists(path.clone()))
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(names(dir.path()), vec!["existing.duckdb"]);
}

#[test]
fn an_existing_folder_target_is_never_replaced() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("folder");
    fs::create_dir(&path).unwrap();
    let result = DuckDbCreator::new().create_database(&request(&path), &Cancel::new());
    assert_eq!(
        result,
        Err(CreateDatabaseError::AlreadyExists(path.clone()))
    );
    assert!(path.is_dir());
    assert_eq!(names(dir.path()), vec!["folder"]);
}

#[test]
fn a_missing_folder_is_reported() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing").join("games.duckdb");
    let result = DuckDbCreator::new().create_database(&request(&path), &Cancel::new());
    assert_eq!(
        result,
        Err(CreateDatabaseError::MissingFolder(
            dir.path().join("missing")
        ))
    );
    assert!(!path.exists());
}

#[test]
fn a_parent_that_is_a_file_is_reported_as_missing_folder() {
    let dir = tempdir().unwrap();
    let parent = dir.path().join("file");
    fs::write(&parent, b"x").unwrap();
    let path = parent.join("games.duckdb");
    let result = DuckDbCreator::new().create_database(&request(&path), &Cancel::new());
    assert_eq!(result, Err(CreateDatabaseError::MissingFolder(parent)));
}

#[test]
fn an_invalid_target_is_refused() {
    let target = Path::new("");
    let result = DuckDbCreator::new().create_database(&request(target), &Cancel::new());
    assert_eq!(result, Err(CreateDatabaseError::InvalidTarget));
}

#[test]
fn a_cancelled_create_leaves_no_file() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cancelled.duckdb");
    let cancel = Cancel::new();
    cancel.cancel();
    let result = DuckDbCreator::new().create_database(&request(&path), &cancel);
    assert_eq!(result, Err(CreateDatabaseError::Cancelled));
    assert!(!path.exists());
    assert!(names(dir.path()).is_empty());
}

#[cfg(unix)]
#[test]
fn a_read_only_folder_is_handled_by_trying_the_write() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let path = dir.path().join("games.duckdb");
    let probe = dir.path().join(".probe");
    let original = fs::metadata(dir.path()).unwrap().permissions();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let enforced = fs::write(&probe, b"x").is_err();
    let _removed = fs::remove_file(&probe);
    let result = DuckDbCreator::new().create_database(&request(&path), &Cancel::new());
    fs::set_permissions(dir.path(), original).unwrap();
    if enforced {
        assert!(matches!(
            result,
            Err(CreateDatabaseError::ReadOnlyFolder(_))
        ));
        assert!(!path.exists());
    } else {
        assert!(result.is_ok());
    }
}

#[test]
fn creating_twice_in_a_row_keeps_the_first_database() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("once.duckdb");
    DuckDbCreator::new()
        .create_database(&request(&path), &Cancel::new())
        .unwrap();
    let before = fs::read(&path).unwrap();
    let second = CreateDatabaseRequest {
        target: path.clone(),
        title: "Other".into(),
        description: String::new(),
    };
    assert_eq!(
        DuckDbCreator::new().create_database(&second, &Cancel::new()),
        Err(CreateDatabaseError::AlreadyExists(path))
    );
    assert_eq!(fs::read(dir.path().join("once.duckdb")).unwrap(), before);
}

#[test]
fn the_longest_allowed_name_can_be_created_and_opened_again() {
    let dir = tempfile::tempdir().unwrap();
    let name = "d".repeat(kingfisher_app::name_file::MAX_NAME_BYTES);
    let path = dir.path().join(format!("{name}.duckdb"));
    DuckDbCreator::new()
        .create_database(&request(&path), &Cancel::new())
        .unwrap();
    // Writing opens a second file with a longer name beside it.
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE more (id INTEGER); INSERT INTO more VALUES (1)")
        .unwrap();
}
