//! Tests for database catalogue values.

use super::*;

#[test]
fn error_messages_name_the_problem() {
    let path = std::path::PathBuf::from("/tmp/games.duckdb");
    assert!(
        ManageDatabasesError::NotFound(path.clone())
            .to_string()
            .contains("games.duckdb")
    );
    assert_eq!(
        ManageDatabasesError::InvalidName.to_string(),
        "invalid database name"
    );
    assert!(
        ManageDatabasesError::InUse(path)
            .to_string()
            .contains("in use")
    );
}

#[test]
fn a_database_without_a_title_is_named_after_its_file() {
    let mut entry = DatabaseEntry::new(DatabaseFile {
        path: "/data/my games.duckdb".into(),
        bytes: 1,
    });
    assert_eq!(entry.title(), "my games");
    for (stored, shown) in [(" Club ", "Club"), ("  ", "my games")] {
        entry.info = Some(DatabaseInfo {
            title: stored.to_owned(),
            description: String::new(),
            games: 0,
            players: 0,
            first_year: None,
            last_year: None,
        });
        assert_eq!(entry.title(), shown);
    }
}
