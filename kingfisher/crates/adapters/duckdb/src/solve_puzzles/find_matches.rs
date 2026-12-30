//! Collects the puzzle ids matching one filter in stable id order.

use std::collections::BTreeSet;
use std::path::Path;

use duckdb::arrow::array::UInt32Array;
use duckdb::{Connection, params};

use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{PuzzleFilter, SolvePuzzlesError};

use super::detect_schema::{MapDatabase, table_exists};

const FILTER_SQL: &str = "rating BETWEEN ? AND ? AND (theme0 & ?) = ? AND (theme1 & ?) = ? AND (theme2 & ?) = ? AND (theme3 & ?) = ?";

/// Matching dense row ids of the modern layout.
pub(crate) fn modern(
    connection: &Connection,
    path: &Path,
    filter: &PuzzleFilter,
    cancel: &Cancel,
) -> Result<Vec<u32>, SolvePuzzlesError> {
    let required = required_masks(connection, path, &filter.themes)?;
    let Some(required) = required else {
        return Ok(Vec::new());
    };
    let [r0, r1, r2, r3] = required;
    let sql = format!("SELECT id FROM puzzles WHERE {FILTER_SQL};");
    let mut statement = connection.prepare(&sql).or_database_error(path)?;
    let mut arrow = statement
        .query_arrow(params![
            filter.range.min.value(),
            filter.range.max.value(),
            r0,
            r0,
            r1,
            r1,
            r2,
            r2,
            r3,
            r3,
        ])
        .or_database_error(path)?;
    let mut ids = Vec::new();
    for batch in &mut arrow {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let Some(column) = batch.columns().first() else {
            continue;
        };
        let Some(array) = column.as_any().downcast_ref::<UInt32Array>() else {
            return Err(SolvePuzzlesError::DatabaseFailed(
                "puzzle id column is not UINTEGER".to_owned(),
            ));
        };
        ids.extend_from_slice(array.values().as_ref());
    }
    ids.sort_unstable();
    Ok(ids)
}

fn required_masks(
    connection: &Connection,
    path: &Path,
    themes: &[String],
) -> Result<Option<[u64; 4]>, SolvePuzzlesError> {
    let mut masks = [0_u64; 4];
    for theme in themes {
        let Some(id) = theme_id(connection, path, theme)? else {
            return Ok(None);
        };
        let word = usize::try_from(id / 64).unwrap_or(usize::MAX);
        let Some(slot) = masks.get_mut(word) else {
            return Err(SolvePuzzlesError::DatabaseFailed(
                "theme id is outside the theme mask".to_owned(),
            ));
        };
        *slot |= 1_u64 << (id % 64);
    }
    Ok(Some(masks))
}

fn theme_id(
    connection: &Connection,
    path: &Path,
    name: &str,
) -> Result<Option<u32>, SolvePuzzlesError> {
    let mut statement = connection
        .prepare("SELECT id FROM themes WHERE name = ? LIMIT 1;")
        .or_database_error(path)?;
    let mut rows = statement.query(params![name]).or_database_error(path)?;
    let Some(row) = rows.next().or_database_error(path)? else {
        return Ok(None);
    };
    let id: u32 = row.get(0).or_database_error(path)?;
    Ok(Some(id))
}

/// Matching numeric ids of the legacy layout, in id order.
pub(crate) fn legacy(
    connection: &Connection,
    path: &Path,
    filter: &PuzzleFilter,
    cancel: &Cancel,
) -> Result<Vec<i64>, SolvePuzzlesError> {
    let mut ids = legacy_rating_ids(connection, path, filter, cancel)?;
    if filter.themes.is_empty() {
        return Ok(ids);
    }
    let has_themes = table_exists(connection, path, "themes")?
        && table_exists(connection, path, "puzzle_themes")?;
    if !has_themes {
        return Ok(Vec::new());
    }
    for theme in &filter.themes {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        let allowed = legacy_theme_ids(connection, path, theme)?;
        ids.retain(|id| allowed.contains(id));
        if ids.is_empty() {
            break;
        }
    }
    Ok(ids)
}

fn legacy_rating_ids(
    connection: &Connection,
    path: &Path,
    filter: &PuzzleFilter,
    cancel: &Cancel,
) -> Result<Vec<i64>, SolvePuzzlesError> {
    let mut statement = connection
        .prepare("SELECT id FROM puzzles WHERE rating BETWEEN ? AND ? ORDER BY id;")
        .or_database_error(path)?;
    let rows = statement
        .query_map(
            params![
                i64::from(filter.range.min.value()),
                i64::from(filter.range.max.value())
            ],
            |row| row.get::<_, i64>(0),
        )
        .or_database_error(path)?;
    let mut ids = Vec::new();
    for row in rows {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        ids.push(row.or_database_error(path)?);
    }
    Ok(ids)
}

fn legacy_theme_ids(
    connection: &Connection,
    path: &Path,
    name: &str,
) -> Result<BTreeSet<i64>, SolvePuzzlesError> {
    let mut statement = connection
        .prepare(
            "SELECT pt.puzzle_id FROM puzzle_themes pt
             JOIN themes t ON t.id = pt.theme_id WHERE t.name = ?;",
        )
        .or_database_error(path)?;
    let rows = statement
        .query_map(params![name], |row| row.get::<_, i64>(0))
        .or_database_error(path)?;
    let mut ids = BTreeSet::new();
    for row in rows {
        ids.insert(row.or_database_error(path)?);
    }
    Ok(ids)
}
