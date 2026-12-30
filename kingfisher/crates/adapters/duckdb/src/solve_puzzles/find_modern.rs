//! Finds the next puzzle in the modern schema by probing a shuffled order.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use duckdb::{Connection, params};

use kingfisher_app::solve_puzzles::{
    NextPuzzle, NextPuzzleQuery, Puzzle, PuzzleFilter, PuzzleId, Rating, SolvePuzzlesError,
};

use super::detect_schema::database_error;
use super::open_database::{FileIdentity, OpenedDatabase};
use super::shuffle_cursor::shuffle_index;

/// Filters with at most this many matches use a cached matching-id list.
const MATCH_LIST_LIMIT: u64 = 100_000;
/// Marks cursors that walk the matching-id list instead of all puzzle ids.
const MATCH_FLAG: u64 = 1 << 63;
const MAX_CACHED_LISTS: usize = 8;

struct StoredRow {
    puzzle: Puzzle,
    masks: [u64; 4],
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MatchKey {
    database: std::path::PathBuf,
    identity: FileIdentity,
    filter: PuzzleFilter,
}

type MatchCache = Mutex<HashMap<MatchKey, Arc<Vec<u32>>>>;

pub(crate) fn next_puzzle(
    opened: &OpenedDatabase,
    query: &NextPuzzleQuery<'_>,
) -> Result<Option<NextPuzzle>, SolvePuzzlesError> {
    let connection = &opened.connection;
    let path = query.database;
    let total = total_puzzles(connection, path)?;
    if total == 0 {
        return Ok(None);
    }
    let Some(required) = required_masks(connection, path, &query.filter.themes)? else {
        return Ok(None);
    };
    if query.cursor & MATCH_FLAG != 0 {
        return next_from_matches(opened, query, required);
    }
    if query.cursor == 0 {
        let count = count_matches(connection, path, query.filter, required)?;
        if count == 0 {
            return Ok(None);
        }
        if count <= MATCH_LIST_LIMIT {
            return first_from_matches(opened, query, required);
        }
    }
    let mut select = SelectPuzzle::new(connection, path)?;
    let mut cursor = query.cursor;
    while cursor < total {
        let index = shuffle_index(cursor, total, query.seed);
        cursor = cursor.saturating_add(1);
        let Some(row) = select.fetch_by_id(path, index)? else {
            continue;
        };
        if matches_filter(&row.puzzle, row.masks, query.filter, required) {
            return Ok(Some(NextPuzzle {
                puzzle: row.puzzle,
                next_cursor: cursor,
            }));
        }
    }
    Ok(None)
}

fn total_puzzles(connection: &Connection, path: &Path) -> Result<u64, SolvePuzzlesError> {
    let text = super::detect_schema::read_info(connection, path, "puzzle_count")?;
    let count = text
        .and_then(|value| value.trim().parse::<u64>().ok())
        .ok_or_else(|| SolvePuzzlesError::DatabaseFailed("missing puzzle count".to_owned()))?;
    Ok(count)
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
        let Some(slot) = masks.get_mut(id / 64) else {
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
) -> Result<Option<usize>, SolvePuzzlesError> {
    let mut statement = connection
        .prepare("SELECT id FROM themes WHERE name = ? LIMIT 1;")
        .map_err(|error| database_error(path, &error))?;
    let mut rows = statement
        .query(params![name])
        .map_err(|error| database_error(path, &error))?;
    let Some(row) = rows.next().map_err(|error| database_error(path, &error))? else {
        return Ok(None);
    };
    let id: u32 = row.get(0).map_err(|error| database_error(path, &error))?;
    usize::try_from(id)
        .map(Some)
        .map_err(|_| SolvePuzzlesError::DatabaseFailed("theme id is too large".to_owned()))
}

const FILTER_SQL: &str = "rating BETWEEN ? AND ? AND (theme0 & ?) = ? AND (theme1 & ?) = ? AND (theme2 & ?) = ? AND (theme3 & ?) = ?";

fn count_matches(
    connection: &Connection,
    path: &Path,
    filter: &PuzzleFilter,
    required: [u64; 4],
) -> Result<u64, SolvePuzzlesError> {
    let [r0, r1, r2, r3] = required;
    let sql = format!("SELECT COUNT(*) FROM puzzles WHERE {FILTER_SQL};");
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| database_error(path, &error))?;
    let mut rows = statement
        .query(params![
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
        .map_err(|error| database_error(path, &error))?;
    let Some(row) = rows.next().map_err(|error| database_error(path, &error))? else {
        return Ok(0);
    };
    let count: i64 = row.get(0).map_err(|error| database_error(path, &error))?;
    Ok(u64::try_from(count.max(0)).unwrap_or_default())
}

fn matching_ids(
    connection: &Connection,
    path: &Path,
    filter: &PuzzleFilter,
    required: [u64; 4],
) -> Result<Vec<u32>, SolvePuzzlesError> {
    let [r0, r1, r2, r3] = required;
    let sql = format!("SELECT id FROM puzzles WHERE {FILTER_SQL} ORDER BY id;");
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| database_error(path, &error))?;
    let rows = statement
        .query_map(
            params![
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
            ],
            |row| row.get::<_, u32>(0),
        )
        .map_err(|error| database_error(path, &error))?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row.map_err(|error| database_error(path, &error))?);
    }
    Ok(ids)
}

fn match_list(
    opened: &OpenedDatabase,
    query: &NextPuzzleQuery<'_>,
    required: [u64; 4],
) -> Result<Arc<Vec<u32>>, SolvePuzzlesError> {
    let key = MatchKey {
        database: opened.canonical.clone(),
        identity: opened.identity,
        filter: query.filter.clone(),
    };
    {
        let guard = lock_cache();
        if let Some(ids) = guard.get(&key) {
            return Ok(Arc::clone(ids));
        }
    }
    let ids = Arc::new(matching_ids(
        &opened.connection,
        query.database,
        query.filter,
        required,
    )?);
    let mut guard = lock_cache();
    if guard.len() >= MAX_CACHED_LISTS {
        guard.clear();
    }
    guard.insert(key, Arc::clone(&ids));
    Ok(ids)
}

fn first_from_matches(
    opened: &OpenedDatabase,
    query: &NextPuzzleQuery<'_>,
    required: [u64; 4],
) -> Result<Option<NextPuzzle>, SolvePuzzlesError> {
    let ids = match_list(opened, query, required)?;
    let count = ids.len() as u64;
    if count == 0 {
        return Ok(None);
    }
    let index = shuffle_index(0, count, query.seed) as usize;
    let id = ids.get(index).copied().unwrap_or_default();
    let row = fetch_row_by_index(opened, query.database, id)?;
    Ok(row.map(|row| NextPuzzle {
        puzzle: row.puzzle,
        next_cursor: MATCH_FLAG | 1,
    }))
}

fn next_from_matches(
    opened: &OpenedDatabase,
    query: &NextPuzzleQuery<'_>,
    required: [u64; 4],
) -> Result<Option<NextPuzzle>, SolvePuzzlesError> {
    let ids = match_list(opened, query, required)?;
    let count = ids.len() as u64;
    let consumed = query.cursor & !MATCH_FLAG;
    if consumed >= count {
        return Ok(None);
    }
    let index = shuffle_index(consumed, count, query.seed) as usize;
    let id = ids.get(index).copied().unwrap_or_default();
    let row = fetch_row_by_index(opened, query.database, id)?;
    Ok(row.map(|row| NextPuzzle {
        puzzle: row.puzzle,
        next_cursor: MATCH_FLAG | consumed.saturating_add(1),
    }))
}

fn fetch_row_by_index(
    opened: &OpenedDatabase,
    path: &Path,
    index: u32,
) -> Result<Option<StoredRow>, SolvePuzzlesError> {
    let mut select = SelectPuzzle::new(&opened.connection, path)?;
    select.fetch_by_id(path, u64::from(index))
}

fn lock_cache() -> std::sync::MutexGuard<'static, HashMap<MatchKey, Arc<Vec<u32>>>> {
    cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn cache() -> &'static MatchCache {
    static CACHE: OnceLock<MatchCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

struct SelectPuzzle<'a> {
    statement: duckdb::Statement<'a>,
}

impl<'a> SelectPuzzle<'a> {
    fn new(connection: &'a Connection, path: &Path) -> Result<Self, SolvePuzzlesError> {
        let statement = connection
            .prepare(
                "SELECT puzzle_key, fen, moves, rating, rating_deviation, popularity, nb_plays,
                        theme0, theme1, theme2, theme3
                 FROM puzzles WHERE id = ? LIMIT 1;",
            )
            .map_err(|error| database_error(path, &error))?;
        Ok(Self { statement })
    }

    fn fetch_by_id(
        &mut self,
        path: &Path,
        index: u64,
    ) -> Result<Option<StoredRow>, SolvePuzzlesError> {
        let index = u32::try_from(index)
            .map_err(|_| SolvePuzzlesError::DatabaseFailed("puzzle id is too large".to_owned()))?;
        let mut rows = self
            .statement
            .query(params![index])
            .map_err(|error| database_error(path, &error))?;
        let Some(row) = rows.next().map_err(|error| database_error(path, &error))? else {
            return Ok(None);
        };
        let key: String = row.get(0).map_err(|error| database_error(path, &error))?;
        let fen: String = row.get(1).map_err(|error| database_error(path, &error))?;
        let moves: String = row.get(2).map_err(|error| database_error(path, &error))?;
        let rating: u16 = row.get(3).map_err(|error| database_error(path, &error))?;
        let rating_deviation: u16 = row.get(4).map_err(|error| database_error(path, &error))?;
        let popularity: i32 = row.get(5).map_err(|error| database_error(path, &error))?;
        let nb_plays: u32 = row.get(6).map_err(|error| database_error(path, &error))?;
        let mut masks = [0_u64; 4];
        for (slot, column) in masks.iter_mut().zip(0_usize..) {
            *slot = row
                .get(7 + column)
                .map_err(|error| database_error(path, &error))?;
        }
        Ok(Some(StoredRow {
            puzzle: Puzzle {
                id: PuzzleId::new(key),
                fen,
                moves,
                rating: Rating::new(rating),
                rating_deviation,
                popularity,
                nb_plays,
            },
            masks,
        }))
    }
}

fn matches_filter(
    puzzle: &Puzzle,
    masks: [u64; 4],
    filter: &PuzzleFilter,
    required: [u64; 4],
) -> bool {
    let rating = puzzle.rating.value();
    if rating < filter.range.min.value() || rating > filter.range.max.value() {
        return false;
    }
    masks
        .iter()
        .zip(required.iter())
        .all(|(mask, required)| mask & required == *required)
}
