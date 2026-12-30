//! DuckDB file catalog behind the database management page.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use kingfisher_app::browse_databases::{
    DatabaseCatalogPort, DatabaseEntry, DatabaseRename, ManageDatabasesError,
};
use kingfisher_app::run_jobs::Cancel;

use crate::filter_games::interruptible;
use crate::open_database::open_read_only_for_search;
use crate::open_database::store_schema::{self, HIGHEST_GAME_ID_KEY};

/// Lists and edits database files on disk.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbCatalog;

impl DatabaseCatalogPort for DuckDbCatalog {
    fn list(
        &self,
        folder: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<DatabaseEntry>, ManageDatabasesError> {
        if cancel.is_cancelled() {
            return Err(ManageDatabasesError::Cancelled);
        }
        let entries = fs::read_dir(folder)
            .map_err(|_| ManageDatabasesError::FolderUnreadable(folder.to_path_buf()))?;
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| ManageDatabasesError::File(error.to_string()))?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "duckdb") && path.is_file() {
                paths.push(path);
            }
        }
        paths.sort();
        let mut databases = Vec::with_capacity(paths.len());
        for path in paths {
            databases.push(read_entry(&path, cancel)?);
        }
        databases.sort_by(|left, right| {
            left.title
                .to_ascii_lowercase()
                .cmp(&right.title.to_ascii_lowercase())
                .then_with(|| left.path.cmp(&right.path))
        });
        Ok(databases)
    }

    fn rename(&self, rename: &DatabaseRename) -> Result<(), ManageDatabasesError> {
        if rename.to.file_name().is_none_or(|name| name.is_empty()) {
            return Err(ManageDatabasesError::InvalidName);
        }
        if !rename.from.is_file() {
            return Err(ManageDatabasesError::NotFound(rename.from.clone()));
        }
        if rename.to.exists() {
            return Err(ManageDatabasesError::AlreadyExists(rename.to.clone()));
        }
        fs::rename(&rename.from, &rename.to).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                ManageDatabasesError::NotFound(rename.from.clone())
            } else {
                ManageDatabasesError::File(error.to_string())
            }
        })
    }

    fn remove(&self, path: &Path) -> Result<(), ManageDatabasesError> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(ManageDatabasesError::NotFound(path.to_path_buf()))
            }
            Err(error) => Err(ManageDatabasesError::File(error.to_string())),
        }
    }
}

fn read_entry(path: &Path, cancel: &Cancel) -> Result<DatabaseEntry, ManageDatabasesError> {
    let bytes = fs::metadata(path).map(|data| data.len()).unwrap_or(0);
    let connection = open_read_only_for_search(path).map_err(|error| {
        ManageDatabasesError::DatabaseUnreadable {
            path: path.to_path_buf(),
            reason: error.to_string(),
        }
    })?;
    interruptible(
        &connection,
        cancel,
        || read_metadata(path, bytes, &connection),
        || ManageDatabasesError::Cancelled,
    )
}

fn read_metadata(
    path: &Path,
    bytes: u64,
    connection: &duckdb::Connection,
) -> Result<DatabaseEntry, ManageDatabasesError> {
    let failed = |error: duckdb::Error| ManageDatabasesError::DatabaseUnreadable {
        path: path.to_path_buf(),
        reason: error.to_string(),
    };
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
    Ok(DatabaseEntry {
        path: PathBuf::from(path),
        title,
        description,
        bytes,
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
    reason = "one catalog test follows the metadata, rename and removal lifecycle"
)]
mod tests {
    use std::fs;
    use std::path::Path;

    use duckdb::{Connection, params};
    use kingfisher_app::browse_databases::{
        DatabaseCatalogPort, DatabaseEntry, DatabaseRename, ManageDatabasesError,
    };
    use kingfisher_app::run_jobs::Cancel;

    use super::DuckDbCatalog;
    use crate::open_database::store_schema;
    use crate::store_game;

    fn create_database_with(path: &Path, title: &str) {
        let connection = Connection::open(path).unwrap();
        store_schema::create_schema(&connection, title, "Test database").unwrap();
        connection.execute_batch("CHECKPOINT;").unwrap();
    }

    fn create_database(path: &Path) {
        create_database_with(path, "My Games");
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
    fn catalog_reads_metadata_renames_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("games.duckdb");
        create_database(&path);
        import_two(&path);
        fs::write(dir.path().join("notes.txt"), "ignored").unwrap();
        let catalog = DuckDbCatalog;
        let entries = catalog.list(dir.path(), &Cancel::new()).unwrap();
        assert_eq!(entries.len(), 1);
        let entry: &DatabaseEntry = &entries[0];
        assert_eq!(entry.path, path);
        assert_eq!(entry.title, "My Games");
        assert_eq!(entry.description, "Test database");
        assert_eq!(entry.games, 2);
        assert_eq!(entry.players, 3);
        assert_eq!(entry.first_year, Some(2023));
        assert_eq!(entry.last_year, Some(2024));
        assert!(entry.bytes > 0);

        let renamed = dir.path().join("renamed.duckdb");
        catalog
            .rename(&DatabaseRename {
                from: path.clone(),
                to: renamed.clone(),
            })
            .unwrap();
        assert!(!path.exists());
        assert!(renamed.exists());
        assert!(matches!(
            catalog.rename(&DatabaseRename {
                from: renamed.clone(),
                to: renamed.clone(),
            }),
            Err(ManageDatabasesError::AlreadyExists(_))
        ));
        assert!(matches!(
            catalog.rename(&DatabaseRename {
                from: path,
                to: renamed.clone(),
            }),
            Err(ManageDatabasesError::NotFound(_))
        ));
        assert!(matches!(
            catalog.rename(&DatabaseRename {
                from: renamed.clone(),
                to: std::path::PathBuf::new(),
            }),
            Err(ManageDatabasesError::InvalidName)
        ));
        catalog.remove(&renamed).unwrap();
        assert!(!renamed.exists());
        assert!(matches!(
            catalog.remove(&renamed),
            Err(ManageDatabasesError::NotFound(_))
        ));
    }

    #[test]
    fn catalog_reports_unreadable_folder_and_cancelled_list() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = DuckDbCatalog;
        let missing = dir.path().join("missing");
        assert!(matches!(
            catalog.list(&missing, &Cancel::new()),
            Err(ManageDatabasesError::FolderUnreadable(_))
        ));
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(
            catalog.list(dir.path(), &cancel),
            Err(ManageDatabasesError::Cancelled)
        );
        let bad = dir.path().join("bad.duckdb");
        fs::write(&bad, "not duckdb").unwrap();
        assert!(matches!(
            catalog.list(dir.path(), &Cancel::new()),
            Err(ManageDatabasesError::DatabaseUnreadable { .. })
        ));
    }

    #[test]
    fn catalog_sorts_entries_and_maps_rename_remove_and_schema_errors() {
        let dir = tempfile::tempdir().unwrap();
        create_database_with(&dir.path().join("b.duckdb"), "same");
        create_database_with(&dir.path().join("a.duckdb"), "same");
        create_database_with(&dir.path().join("c.duckdb"), "Alpha");
        let catalog = DuckDbCatalog;
        let entries = catalog.list(dir.path(), &Cancel::new()).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].title, "Alpha");
        assert!(entries[1].path.ends_with("a.duckdb"));
        assert!(entries[2].path.ends_with("b.duckdb"));

        let rename = DatabaseRename {
            from: dir.path().join("a.duckdb"),
            to: dir.path().join("missing").join("a.duckdb"),
        };
        assert!(matches!(
            catalog.rename(&rename),
            Err(ManageDatabasesError::NotFound(_))
        ));
        let too_long = DatabaseRename {
            from: dir.path().join("a.duckdb"),
            to: dir.path().join(format!("{}.duckdb", "x".repeat(300))),
        };
        assert!(matches!(
            catalog.rename(&too_long),
            Err(ManageDatabasesError::File(_))
        ));
        let sub = dir.path().join("folder");
        fs::create_dir(&sub).unwrap();
        assert!(matches!(
            catalog.remove(&sub),
            Err(ManageDatabasesError::File(_))
        ));

        let broken = dir.path().join("broken.duckdb");
        create_database(&broken);
        let connection = Connection::open(&broken).unwrap();
        connection
            .execute_batch("ALTER TABLE games RENAME TO gone; CHECKPOINT;")
            .unwrap();
        drop(connection);
        assert!(matches!(
            catalog.list(dir.path(), &Cancel::new()),
            Err(ManageDatabasesError::DatabaseUnreadable { .. })
        ));
    }
}
