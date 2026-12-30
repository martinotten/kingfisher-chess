//! Recognises the current puzzle layout and the old Lichess layout.

use duckdb::{Connection, params};

use kingfisher_app::solve_puzzles::SolvePuzzlesError;

/// Which puzzle database layout a file uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Schema {
    Modern,
    Legacy,
}

/// Format version this build reads.
pub(crate) const FORMAT_VERSION: u32 = 1;

pub(crate) fn detect(
    connection: &Connection,
    path: &std::path::Path,
) -> Result<Schema, SolvePuzzlesError> {
    if table_exists(connection, path, "db_info")? {
        let version = read_info(connection, path, "format_version")?;
        let kind = read_info(connection, path, "kind")?;
        if version.is_some() {
            if kind.as_deref() != Some("puzzles") {
                return Err(SolvePuzzlesError::NotADatabase(path.to_path_buf()));
            }
            let version = parse_version(path, version.as_deref().unwrap_or_default())?;
            if version > FORMAT_VERSION {
                return Err(SolvePuzzlesError::NewerDatabase { version });
            }
            if version != FORMAT_VERSION {
                return Err(SolvePuzzlesError::NotADatabase(path.to_path_buf()));
            }
            return Ok(Schema::Modern);
        }
    }
    if table_exists(connection, path, "puzzles")? {
        Ok(Schema::Legacy)
    } else {
        Err(SolvePuzzlesError::NotADatabase(path.to_path_buf()))
    }
}

fn parse_version(path: &std::path::Path, text: &str) -> Result<u32, SolvePuzzlesError> {
    text.trim()
        .parse::<u32>()
        .map_err(|_| SolvePuzzlesError::NotADatabase(path.to_path_buf()))
}

pub(crate) fn table_exists(
    connection: &Connection,
    path: &std::path::Path,
    name: &str,
) -> Result<bool, SolvePuzzlesError> {
    let count: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_name = ?;",
            params![name],
            |row| row.get(0),
        )
        .or_database_error(path)?;
    Ok(count > 0)
}

pub(crate) fn read_info(
    connection: &Connection,
    path: &std::path::Path,
    name: &str,
) -> Result<Option<String>, SolvePuzzlesError> {
    let mut statement = connection
        .prepare("SELECT value FROM db_info WHERE name = ? LIMIT 1;")
        .or_database_error(path)?;
    let mut rows = statement.query(params![name]).or_database_error(path)?;
    match rows.next().or_database_error(path)? {
        Some(row) => row.get::<_, Option<String>>(0).or_database_error(path),
        None => Ok(None),
    }
}

pub(crate) fn database_error(path: &std::path::Path, error: &duckdb::Error) -> SolvePuzzlesError {
    super::open_database::map_engine(path, error)
}

/// Maps one DuckDB result into a typed puzzle database error.
pub(crate) trait MapDatabase<T> {
    /// Returns the value or maps the DuckDB error with `path`.
    fn or_database_error(self, path: &std::path::Path) -> Result<T, SolvePuzzlesError>;
}

impl<T> MapDatabase<T> for duckdb::Result<T> {
    fn or_database_error(self, path: &std::path::Path) -> Result<T, SolvePuzzlesError> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(database_error(path, &error)),
        }
    }
}
