//! Finds the next puzzle in the modern schema by probing a shuffled order.

use std::path::Path;

use duckdb::{Connection, params};

use kingfisher_app::solve_puzzles::{
    NextPuzzle, NextPuzzleQuery, Puzzle, PuzzleFilter, PuzzleId, Rating, SolvePuzzlesError,
};

use super::detect_schema::{database_error, read_info};
use super::open_database::OpenedDatabase;
use super::shuffle_cursor::shuffle_index;

struct StoredRow {
    puzzle: Puzzle,
    masks: [u64; 4],
}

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
    let mut cursor = query.cursor;
    while cursor < total {
        let index = shuffle_index(cursor, total, query.seed);
        cursor = cursor.saturating_add(1);
        let Some(row) = fetch_row(connection, path, index)? else {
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
    let text = read_info(connection, path, "puzzle_count")?;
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

fn fetch_row(
    connection: &Connection,
    path: &Path,
    index: u64,
) -> Result<Option<StoredRow>, SolvePuzzlesError> {
    let index = u32::try_from(index)
        .map_err(|_| SolvePuzzlesError::DatabaseFailed("puzzle id is too large".to_owned()))?;
    let mut statement = connection
        .prepare(
            "SELECT puzzle_key, fen, moves, rating, rating_deviation, popularity, nb_plays,
                    theme0, theme1, theme2, theme3
             FROM puzzles WHERE id = ? LIMIT 1;",
        )
        .map_err(|error| database_error(path, &error))?;
    let mut rows = statement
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
