//! Tables, columns and metadata of the database format.

use std::path::Path;

use duckdb::{Appender, Connection, params};

use super::check_source::map_engine_error;
use super::error::OpenError;

/// Version of the database layout written by this build.
pub const CURRENT_FORMAT_VERSION: u32 = 1;

pub(crate) const FORMAT_VERSION_KEY: &str = "format_version";
pub(crate) const POSITIONS_THROUGH_KEY: &str = "positions_through_game";

const SCHEMA_SQL: &str = "
CREATE TABLE db_info (
    name VARCHAR PRIMARY KEY,
    value VARCHAR NOT NULL
);
CREATE TABLE games (
    id UINTEGER NOT NULL,
    fingerprint UBIGINT NOT NULL,
    white VARCHAR,
    white_rating INTEGER,
    white_title VARCHAR,
    black VARCHAR,
    black_rating INTEGER,
    black_title VARCHAR,
    event VARCHAR,
    site VARCHAR,
    round VARCHAR,
    date VARCHAR,
    date_key INTEGER,
    result VARCHAR,
    time_control VARCHAR,
    ply_count UINTEGER,
    start_fen VARCHAR,
    moves BLOB NOT NULL,
    tag_names BLOB NOT NULL,
    tag_values BLOB NOT NULL,
    movetext VARCHAR
);
CREATE TABLE positions (
    hash UINTEGER NOT NULL,
    next_move UTINYINT NOT NULL,
    game_id UINTEGER NOT NULL
);
";

/// Columns of the `games` table in append order.
pub(crate) const GAME_COLUMNS: &[&str] = &[
    "id",
    "fingerprint",
    "white",
    "white_rating",
    "white_title",
    "black",
    "black_rating",
    "black_title",
    "event",
    "site",
    "round",
    "date",
    "date_key",
    "result",
    "time_control",
    "ply_count",
    "start_fen",
    "moves",
    "tag_names",
    "tag_values",
    "movetext",
];

/// Columns of the `positions` table in append order.
pub(crate) const POSITION_COLUMNS: &[&str] = &["hash", "next_move", "game_id"];

/// Creates the empty database layout and its metadata.
pub(crate) fn create_schema(
    connection: &Connection,
    title: &str,
    description: &str,
) -> duckdb::Result<()> {
    connection.execute_batch(SCHEMA_SQL)?;
    write_info(
        connection,
        FORMAT_VERSION_KEY,
        &CURRENT_FORMAT_VERSION.to_string(),
    )?;
    write_info(connection, "title", title)?;
    write_info(connection, "description", description)?;
    write_info(connection, POSITIONS_THROUGH_KEY, "0")
}

/// Writes or replaces one metadata value.
pub(crate) fn write_info(connection: &Connection, name: &str, value: &str) -> duckdb::Result<()> {
    connection.execute("DELETE FROM db_info WHERE name = ?;", params![name])?;
    connection.execute(
        "INSERT INTO db_info (name, value) VALUES (?, ?);",
        params![name, value],
    )?;
    Ok(())
}

/// Reads one metadata value using an existing connection.
pub(crate) fn read_info(connection: &Connection, name: &str) -> duckdb::Result<Option<String>> {
    let mut statement = connection.prepare("SELECT value FROM db_info WHERE name = ? LIMIT 1;")?;
    let mut rows = statement.query(params![name])?;
    match rows.next()? {
        Some(row) => row.get::<_, Option<String>>(0),
        None => Ok(None),
    }
}

/// Reads and validates the format version of an opened database.
pub(crate) fn read_format_version(connection: &Connection, path: &Path) -> Result<u32, OpenError> {
    let has_info =
        table_exists(connection, "db_info").map_err(|error| engine_error(path, &error))?;
    if !has_info {
        return Err(OpenError::OlderFormat(path.to_path_buf()));
    }
    let value = read_info(connection, FORMAT_VERSION_KEY)
        .map_err(|error| engine_error(path, &error))?
        .ok_or_else(|| OpenError::OlderFormat(path.to_path_buf()))?;
    value
        .trim()
        .parse::<u32>()
        .map_err(|_| OpenError::InvalidFormat(path.to_path_buf()))
}

/// Checks whether a table exists in the main schema.
pub(crate) fn table_exists(connection: &Connection, name: &str) -> duckdb::Result<bool> {
    let count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_name = ?;",
        params![name],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Reads a metadata counter, treating missing or unreadable values as zero.
pub(crate) fn read_counter(connection: &Connection, name: &str) -> duckdb::Result<u32> {
    Ok(read_info(connection, name)?
        .and_then(|value| value.trim().parse::<u32>().ok())
        .unwrap_or(0))
}

/// Creates an appender for the `games` table.
pub(crate) fn game_appender(connection: &Connection) -> duckdb::Result<Appender<'_>> {
    connection.appender_with_columns("games", GAME_COLUMNS)
}

/// Creates an appender for the `positions` table.
pub(crate) fn position_appender(connection: &Connection) -> duckdb::Result<Appender<'_>> {
    connection.appender_with_columns("positions", POSITION_COLUMNS)
}

/// Maps a DuckDB engine failure to an open error with the given file.
pub(crate) fn engine_error(path: &Path, error: &duckdb::Error) -> OpenError {
    map_engine_error(path, &error.to_string())
}
