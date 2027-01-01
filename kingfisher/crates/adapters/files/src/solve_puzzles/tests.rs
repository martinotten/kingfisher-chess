use std::fs;

use super::*;
use tempfile::tempdir;

#[test]
fn session_files_are_per_database_and_round_trip() {
    let profile = tempdir().unwrap();
    let other = tempdir().unwrap();
    let database = other.path().join("puzzles.duckdb");
    let second = other.path().join("second.duckdb");
    let files = PuzzleSessionFiles::new(profile.path());
    assert_eq!(files.directory(), profile.path().join(SESSION_DIRECTORY));
    assert!(files.read_session(&database).unwrap().is_none());
    files.write_session(&database, b"one").unwrap();
    files.write_session(&second, b"two").unwrap();
    assert_eq!(
        files.read_session(&database).unwrap().as_deref(),
        Some(&b"one"[..])
    );
    assert_eq!(
        files.read_session(&second).unwrap().as_deref(),
        Some(&b"two"[..])
    );
    assert_ne!(files.session_path(&database), files.session_path(&second));
    assert!(files.session_path(&database).starts_with(files.directory()));
}

#[test]
fn session_write_replaces_atomically_and_leaves_no_temporary_files() {
    let profile = tempdir().unwrap();
    let database = profile.path().join("db.duckdb");
    let files = PuzzleSessionFiles::new(profile.path());
    files.write_session(&database, b"old").unwrap();
    files.write_session(&database, b"new").unwrap();
    let path = files.session_path(&database);
    assert_eq!(fs::read(&path).unwrap(), b"new");
    let mut names: Vec<String> = fs::read_dir(files.directory())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), 1);
    assert_eq!(names[0], path.file_name().unwrap().to_string_lossy());
}

#[test]
fn quarantine_never_overwrites_earlier_backups() {
    let profile = tempdir().unwrap();
    let database = profile.path().join("db.duckdb");
    let files = PuzzleSessionFiles::new(profile.path());
    files.write_session(&database, b"broken").unwrap();
    let path = files.session_path(&database);
    let backup = files.quarantine_session(&database).unwrap();
    assert_eq!(
        backup,
        path.with_file_name(format!(
            "{}.unreadable-1",
            path.file_name().unwrap().to_str().unwrap()
        ))
    );
    assert_eq!(fs::read(&backup).unwrap(), b"broken");
    assert!(!path.exists());
    files.write_session(&database, b"again").unwrap();
    let second = files.quarantine_session(&database).unwrap();
    assert!(second.to_string_lossy().ends_with(".unreadable-2"));
    assert_eq!(fs::read(&backup).unwrap(), b"broken");
    assert_eq!(fs::read(&second).unwrap(), b"again");
}

#[test]
fn deleting_a_session_is_idempotent_and_missing_directories_are_harmless() {
    let profile = tempdir().unwrap();
    let database = profile.path().join("db.duckdb");
    let files = PuzzleSessionFiles::new(profile.path());
    files.delete_session(&database).unwrap();
    files.write_session(&database, b"data").unwrap();
    files.delete_session(&database).unwrap();
    assert!(files.read_session(&database).unwrap().is_none());
}

#[test]
fn storage_failures_are_reported_as_session_storage_errors() {
    let profile = tempdir().unwrap();
    let database = profile.path().join("db.duckdb");
    let files = PuzzleSessionFiles::new(profile.path());
    fs::write(files.directory(), b"blocking file").unwrap();
    assert!(matches!(
        files.write_session(&database, b"data"),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    assert!(matches!(
        files.read_session(&database),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    fs::remove_file(files.directory()).unwrap();
    fs::create_dir(files.directory()).unwrap();
    let path = files.session_path(&database);
    fs::create_dir(&path).unwrap();
    assert!(matches!(
        files.read_session(&database),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    assert!(matches!(
        files.delete_session(&database),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
}

#[test]
fn relative_database_paths_resolve_to_the_same_session_file() {
    let profile = tempdir().unwrap();
    let files = PuzzleSessionFiles::new(profile.path());
    let relative = Path::new("relative-puzzles.duckdb");
    let absolute = std::env::current_dir().unwrap().join(relative);
    assert_eq!(files.session_path(relative), files.session_path(&absolute));
}

#[test]
fn quarantine_of_a_missing_session_fails_with_a_storage_error() {
    let profile = tempdir().unwrap();
    let files = PuzzleSessionFiles::new(profile.path());
    assert!(matches!(
        files.quarantine_session(&profile.path().join("missing.duckdb")),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
}

#[test]
fn concurrent_session_writers_leave_one_complete_file() {
    let profile = tempdir().unwrap();
    let database = profile.path().join("db.duckdb");
    let files = std::sync::Arc::new(PuzzleSessionFiles::new(profile.path()));
    let mut handles = Vec::new();
    for worker in 0..4_u8 {
        let files = std::sync::Arc::clone(&files);
        let database = database.clone();
        handles.push(std::thread::spawn(move || {
            let bytes = vec![worker; 100_000];
            files.write_session(&database, &bytes).unwrap();
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    let bytes = files.read_session(&database).unwrap().unwrap();
    assert_eq!(bytes.len(), 100_000);
    assert!(bytes.iter().all(|byte| *byte == bytes[0]));
    let path = files.session_path(&database);
    let count = fs::read_dir(files.directory()).unwrap().count();
    assert_eq!(count, 1);
    assert!(path.exists());
}

#[test]
fn read_only_target_and_root_like_paths_are_handled() {
    let profile = tempdir().unwrap();
    let database = profile.path().join("readonly.duckdb");
    let files = PuzzleSessionFiles::new(profile.path());
    files.write_session(&database, b"old").unwrap();
    let path = files.session_path(&database);
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).unwrap();
    assert!(matches!(
        files.write_session(&database, b"new"),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), b"old");
    fs::set_permissions(&path, permissions).unwrap();
    let root_path = files.session_path(Path::new("/"));
    assert!(root_path.starts_with(files.directory()));
}

#[test]
fn databases_of_the_same_name_in_different_folders_have_their_own_sessions() {
    let files = PuzzleSessionFiles::new(Path::new("/profile"));
    let session = |database: &str| files.session_path(Path::new(database));
    // Neither folder exists, like a drive that is not connected.
    assert_ne!(session("/gone/a/db.duckdb"), session("/gone/b/db.duckdb"));
    assert_ne!(session("gone/a/db.duckdb"), session("gone/b/db.duckdb"));
}
