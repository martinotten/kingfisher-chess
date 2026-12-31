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
