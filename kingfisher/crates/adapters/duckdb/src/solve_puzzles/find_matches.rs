//! Collects the puzzle ids matching one filter in stable id order.

use std::collections::BTreeSet;
use std::path::Path;

use duckdb::arrow::array::{Array, ArrayRef, StringArray, UInt32Array};
use duckdb::{Connection, params};

use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{PuzzleFilter, SolvePuzzlesError};

use super::detect_schema::{MapDatabase, table_exists};

const FILTER_SQL: &str = "rating BETWEEN ? AND ? AND (theme0 & ?) = ? AND (theme1 & ?) = ? AND (theme2 & ?) = ? AND (theme3 & ?) = ?";

/// Matching row ids together with their external puzzle keys.
#[derive(Debug)]
pub(crate) struct Matches {
    pub(crate) ids: Vec<i64>,
    pub(crate) keys: KeyStore,
}

/// Compact storage of one puzzle key per matching row.
#[derive(Debug)]
pub(crate) struct KeyStore {
    pub(crate) bytes: Vec<u8>,
    pub(crate) ends: Vec<usize>,
}

impl KeyStore {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            ends: Vec::new(),
        }
    }

    fn push(&mut self, key: &str) {
        self.bytes.extend_from_slice(key.as_bytes());
        self.ends.push(self.bytes.len());
    }

    pub(crate) fn get(&self, index: usize) -> Option<&str> {
        let end = *self.ends.get(index)?;
        let start = if index == 0 {
            0
        } else {
            *self.ends.get(index - 1)?
        };
        self.bytes
            .get(start..end)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
    }
}

/// Matching dense row ids of the modern layout.
pub(crate) fn modern(
    connection: &Connection,
    path: &Path,
    filter: &PuzzleFilter,
    cancel: &Cancel,
) -> Result<Matches, SolvePuzzlesError> {
    let required = required_masks(connection, path, &filter.themes)?;
    let Some(required) = required else {
        return Ok(Matches {
            ids: Vec::new(),
            keys: KeyStore::new(),
        });
    };
    let [r0, r1, r2, r3] = required;
    let sql = format!("SELECT id, puzzle_key FROM puzzles WHERE {FILTER_SQL} ORDER BY id;");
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
    let mut keys = KeyStore::new();
    for batch in &mut arrow {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        append_columns(batch.columns(), &mut ids, &mut keys)?;
    }
    Ok(Matches { ids, keys })
}

fn append_columns(
    columns: &[ArrayRef],
    ids: &mut Vec<i64>,
    keys: &mut KeyStore,
) -> Result<(), SolvePuzzlesError> {
    let Some(column) = columns.first() else {
        return Ok(());
    };
    let Some(array) = column.as_any().downcast_ref::<UInt32Array>() else {
        return Err(SolvePuzzlesError::DatabaseFailed(
            "puzzle id column is not UINTEGER".to_owned(),
        ));
    };
    let Some(key_column) = columns.get(1) else {
        return Err(SolvePuzzlesError::DatabaseFailed(
            "puzzle key column is missing".to_owned(),
        ));
    };
    let Some(key_array) = key_column.as_any().downcast_ref::<StringArray>() else {
        return Err(SolvePuzzlesError::DatabaseFailed(
            "puzzle key column is not VARCHAR".to_owned(),
        ));
    };
    if key_array.len() != array.len() {
        return Err(SolvePuzzlesError::DatabaseFailed(
            "puzzle id and key columns differ in length".to_owned(),
        ));
    }
    for index in 0..array.len() {
        ids.push(i64::from(array.value(index)));
        keys.push(key_array.value(index));
    }
    Ok(())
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
) -> Result<Matches, SolvePuzzlesError> {
    let mut ids = legacy_rating_ids(connection, path, filter, cancel)?;
    if filter.themes.is_empty() {
        return finish_legacy(ids);
    }
    let has_themes = table_exists(connection, path, "themes")?
        && table_exists(connection, path, "puzzle_themes")?;
    if !has_themes {
        ids.clear();
        return finish_legacy(ids);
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
    finish_legacy(ids)
}

fn finish_legacy(ids: Vec<i64>) -> Result<Matches, SolvePuzzlesError> {
    let mut keys = KeyStore::new();
    for id in &ids {
        keys.push(&id.to_string());
    }
    Ok(Matches { ids, keys })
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

#[cfg(test)]
mod tests {
    #![allow(
        clippy::cognitive_complexity,
        clippy::too_many_lines,
        reason = "unit tests build small fixtures and assert directly"
    )]
    use super::*;
    use duckdb::arrow::array::{Int32Array, StringArray, UInt32Array};
    use std::sync::Arc;

    fn run(columns: &[ArrayRef]) -> Result<(Vec<i64>, KeyStore), SolvePuzzlesError> {
        let mut ids = Vec::new();
        let mut keys = KeyStore::new();
        append_columns(columns, &mut ids, &mut keys)?;
        Ok((ids, keys))
    }

    #[test]
    fn append_columns_reports_missing_wrong_and_mismatched_columns() {
        let empty: Vec<ArrayRef> = Vec::new();
        assert_eq!(run(&empty).unwrap().0, Vec::<i64>::new());
        let id = Arc::new(UInt32Array::from(vec![4_u32])) as ArrayRef;
        let bad_id = Arc::new(StringArray::from(vec!["4"])) as ArrayRef;
        assert!(matches!(
            run(&[bad_id]),
            Err(SolvePuzzlesError::DatabaseFailed(_))
        ));
        assert!(matches!(
            run(std::slice::from_ref(&id)),
            Err(SolvePuzzlesError::DatabaseFailed(_))
        ));
        let bad_key = Arc::new(UInt32Array::from(vec![7_u32])) as ArrayRef;
        assert!(matches!(
            run(&[Arc::clone(&id), bad_key]),
            Err(SolvePuzzlesError::DatabaseFailed(_))
        ));
        let too_many_keys = Arc::new(StringArray::from(vec!["a", "b"])) as ArrayRef;
        assert!(matches!(
            run(&[Arc::clone(&id), too_many_keys]),
            Err(SolvePuzzlesError::DatabaseFailed(_))
        ));
        let key = Arc::new(StringArray::from(vec!["key"])) as ArrayRef;
        let (ids, keys) = run(&[id, key]).unwrap();
        assert_eq!(ids, vec![4]);
        assert_eq!(keys.get(0), Some("key"));
        assert_eq!(keys.get(1), None);
        let negative = Arc::new(Int32Array::from(vec![-1_i32])) as ArrayRef;
        assert!(matches!(
            run(&[negative]),
            Err(SolvePuzzlesError::DatabaseFailed(_))
        ));
    }
}
