//! Writing a database anew, because DuckDB never makes a file smaller.

use std::fs::{self, OpenOptions};
use std::path::Path;

use duckdb::Connection;
use kingfisher_app::clean_database::{CleanDatabaseError, CleanReport};
use kingfisher_app::run_jobs::Cancel;

use super::delete_games::delete_empty;
use super::{map_open_error, open_writable};
use crate::build_index::{IndexError, build_missing};
use crate::filter_games::interruptible;
use crate::open_database::check_source::{map_engine_error, map_io};
use crate::open_database::{replace_closed_file, wait_until_unused};

pub(super) fn clean_up(path: &Path, cancel: &Cancel) -> Result<CleanReport, CleanDatabaseError> {
    if cancel.is_cancelled() {
        return Err(CleanDatabaseError::Cancelled);
    }
    if !wait_until_unused(path) {
        return Err(CleanDatabaseError::InUse);
    }
    let path = &fs::canonicalize(path).map_err(|_| CleanDatabaseError::NotFound)?;
    let bytes_before = file_size(path)?;
    // The copy lies beside the original, so that it can take its place in one step. The folder
    // disappears with everything in it, whatever happens.
    let folder = path.parent().unwrap_or(Path::new("."));
    let folder = tempfile::tempdir_in(folder).map_err(|error| map_file(path, &error))?;
    let copy = folder.path().join("smaller.duckdb");
    let empty_games = write_copy(path, &copy, cancel)?;
    make_durable(path, &copy).map_err(|error| map_file(path, &error))?;
    if cancel.is_cancelled() {
        return Err(CleanDatabaseError::Cancelled);
    }
    let replaced = replace_closed_file(path, &copy).map_err(|error| map_file(path, &error))?;
    if !replaced {
        return Err(CleanDatabaseError::InUse);
    }
    Ok(CleanReport {
        empty_games,
        bytes_before,
        bytes_after: file_size(path)?,
    })
}

/// Deletes empty games, completes the index and copies the rest. The original is closed again afterwards.
fn write_copy(path: &Path, copy: &Path, cancel: &Cancel) -> Result<u64, CleanDatabaseError> {
    let database = open_writable(path)?;
    let session = database
        .write_session()
        .map_err(|error| map_open_error(&error))?;
    let connection = session.connection();
    interruptible(
        connection,
        cancel,
        || {
            let deleted = delete_empty(connection)?;
            build_missing(connection, cancel)?;
            copy_all(connection, copy)?;
            Ok(deleted)
        },
        || IndexError::Cancelled,
    )
    .map_err(|error| match error {
        IndexError::Cancelled => CleanDatabaseError::Cancelled,
        IndexError::Failed(text) => map_open_error(&map_engine_error(path, &text)),
    })
}

fn copy_all(connection: &Connection, copy: &Path) -> duckdb::Result<()> {
    let name: String = connection.query_row("SELECT current_database();", [], |row| row.get(0))?;
    connection.execute_batch(&format!(
        "ATTACH '{}' AS kingfisher_copy;
         COPY FROM DATABASE \"{}\" TO kingfisher_copy;
         DETACH kingfisher_copy;",
        copy.to_string_lossy().replace('\'', "''"),
        name.replace('"', "\"\""),
    ))
}

fn make_durable(original: &Path, copy: &Path) -> std::io::Result<()> {
    fs::set_permissions(copy, fs::metadata(original)?.permissions())?;
    OpenOptions::new().write(true).open(copy)?.sync_all()
}

fn file_size(path: &Path) -> Result<u64, CleanDatabaseError> {
    let metadata = fs::metadata(path).map_err(|error| map_file(path, &error))?;
    Ok(metadata.len())
}

fn map_file(path: &Path, error: &std::io::Error) -> CleanDatabaseError {
    map_open_error(&map_io(path, error))
}
