//! Reads puzzles from the old Lichess schema without converting the file.

use std::path::Path;

use duckdb::{Connection, params};

use kingfisher_app::solve_puzzles::{
    NextPuzzle, NextPuzzleQuery, Puzzle, PuzzleFilter, PuzzleId, Rating, SolvePuzzlesError,
};

use super::detect_schema::{database_error, table_exists};
use super::open_database::OpenedDatabase;
use super::shuffle_cursor::shuffle_index;

struct LegacyRow {
    numeric_id: i64,
    puzzle: Puzzle,
}

pub(crate) fn next_puzzle(
    opened: &OpenedDatabase,
    query: &NextPuzzleQuery<'_>,
) -> Result<Option<NextPuzzle>, SolvePuzzlesError> {
    let reader = LegacyReader {
        connection: &opened.connection,
        path: query.database,
        has_themes: table_exists(&opened.connection, query.database, "themes")?
            && table_exists(&opened.connection, query.database, "puzzle_themes")?,
    };
    let total = legacy_count(reader.connection, reader.path)?;
    if total == 0 {
        return Ok(None);
    }
    let mut cursor = query.cursor;
    while cursor < total {
        let index = shuffle_index(cursor, total, query.seed);
        cursor = cursor.saturating_add(1);
        let Some(row) = fetch_row(reader.connection, reader.path, index)? else {
            continue;
        };
        if rating_matches(&row.puzzle, query.filter) && reader.themes_match(&row, query.filter)? {
            return Ok(Some(NextPuzzle {
                puzzle: row.puzzle,
                next_cursor: cursor,
            }));
        }
    }
    Ok(None)
}

struct LegacyReader<'a> {
    connection: &'a Connection,
    path: &'a Path,
    has_themes: bool,
}

fn legacy_count(connection: &Connection, path: &Path) -> Result<u64, SolvePuzzlesError> {
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM puzzles;", [], |row| row.get(0))
        .map_err(|error| database_error(path, &error))?;
    Ok(u64::try_from(count.max(0)).unwrap_or_default())
}

fn fetch_row(
    connection: &Connection,
    path: &Path,
    index: u64,
) -> Result<Option<LegacyRow>, SolvePuzzlesError> {
    let offset = i64::try_from(index)
        .map_err(|_| SolvePuzzlesError::DatabaseFailed("puzzle offset is too large".to_owned()))?;
    let mut statement = connection
        .prepare(
            "SELECT id, fen, moves, rating, rating_deviation, popularity, nb_plays
             FROM puzzles ORDER BY id LIMIT 1 OFFSET ?;",
        )
        .map_err(|error| database_error(path, &error))?;
    let mut rows = statement
        .query(params![offset])
        .map_err(|error| database_error(path, &error))?;
    let Some(row) = rows.next().map_err(|error| database_error(path, &error))? else {
        return Ok(None);
    };
    let numeric_id: i64 = row.get(0).map_err(|error| database_error(path, &error))?;
    let fen: String = row.get(1).map_err(|error| database_error(path, &error))?;
    let moves: String = row.get(2).map_err(|error| database_error(path, &error))?;
    let rating: i64 = row.get(3).map_err(|error| database_error(path, &error))?;
    let rating_deviation: i64 = row.get(4).map_err(|error| database_error(path, &error))?;
    let popularity: i64 = row.get(5).map_err(|error| database_error(path, &error))?;
    let nb_plays: i64 = row.get(6).map_err(|error| database_error(path, &error))?;
    let rating = to_u16(path, rating)?;
    let rating_deviation = to_u16(path, rating_deviation)?;
    let popularity = i32::try_from(popularity)
        .map_err(|_| SolvePuzzlesError::DatabaseFailed("popularity is out of range".to_owned()))?;
    let nb_plays = u32::try_from(nb_plays.max(0)).unwrap_or(u32::MAX);
    Ok(Some(LegacyRow {
        numeric_id,
        puzzle: Puzzle {
            id: PuzzleId::new(numeric_id.to_string()),
            fen,
            moves,
            rating: Rating::new(rating),
            rating_deviation,
            popularity,
            nb_plays,
        },
    }))
}

fn to_u16(path: &Path, value: i64) -> Result<u16, SolvePuzzlesError> {
    u16::try_from(value).map_err(|_| {
        SolvePuzzlesError::DatabaseFailed(format!("rating is out of range in {}", path.display()))
    })
}

fn rating_matches(puzzle: &Puzzle, filter: &PuzzleFilter) -> bool {
    let rating = puzzle.rating.value();
    rating >= filter.range.min.value() && rating <= filter.range.max.value()
}

impl LegacyReader<'_> {
    fn themes_match(
        &self,
        row: &LegacyRow,
        filter: &PuzzleFilter,
    ) -> Result<bool, SolvePuzzlesError> {
        if filter.themes.is_empty() {
            return Ok(true);
        }
        if !self.has_themes {
            return Ok(false);
        }
        let names = puzzle_themes(self.connection, self.path, row.numeric_id)?;
        Ok(filter
            .themes
            .iter()
            .all(|wanted| names.iter().any(|name| name == wanted)))
    }
}

fn puzzle_themes(
    connection: &Connection,
    path: &Path,
    puzzle_id: i64,
) -> Result<Vec<String>, SolvePuzzlesError> {
    let mut statement = connection
        .prepare(
            "SELECT t.name FROM themes t
             JOIN puzzle_themes pt ON pt.theme_id = t.id
             WHERE pt.puzzle_id = ? ORDER BY t.name;",
        )
        .map_err(|error| database_error(path, &error))?;
    let rows = statement
        .query_map(params![puzzle_id], |row| row.get::<_, String>(0))
        .map_err(|error| database_error(path, &error))?;
    let mut names = Vec::new();
    for row in rows {
        names.push(row.map_err(|error| database_error(path, &error))?);
    }
    Ok(names)
}
