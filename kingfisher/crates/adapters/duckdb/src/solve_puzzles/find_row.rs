//! Fetches one puzzle row by its dense or legacy id.

use std::path::Path;

use duckdb::{Connection, params};

use kingfisher_app::solve_puzzles::{Puzzle, PuzzleId, Rating, SolvePuzzlesError};

use super::detect_schema::MapDatabase;

/// Fetches a puzzle from the modern layout by its dense row id.
pub(crate) fn modern(
    connection: &Connection,
    path: &Path,
    id: u32,
) -> Result<Puzzle, SolvePuzzlesError> {
    let mut statement = connection
        .prepare(
            "SELECT puzzle_key, fen, moves, rating, rating_deviation, popularity, nb_plays
             FROM puzzles WHERE id = ? LIMIT 1;",
        )
        .or_database_error(path)?;
    let mut rows = statement.query(params![id]).or_database_error(path)?;
    let Some(row) = rows.next().or_database_error(path)? else {
        return Err(missing(path));
    };
    Ok(Puzzle {
        id: PuzzleId::new(row.get::<_, String>(0).or_database_error(path)?),
        fen: row.get(1).or_database_error(path)?,
        moves: row.get(2).or_database_error(path)?,
        rating: Rating::new(row.get(3).or_database_error(path)?),
        rating_deviation: row.get(4).or_database_error(path)?,
        popularity: row.get(5).or_database_error(path)?,
        nb_plays: row.get(6).or_database_error(path)?,
    })
}

/// Fetches a puzzle from the legacy layout by its numeric id.
pub(crate) fn legacy(
    connection: &Connection,
    path: &Path,
    id: i64,
) -> Result<Puzzle, SolvePuzzlesError> {
    let mut statement = connection
        .prepare(
            "SELECT fen, moves, rating, rating_deviation, popularity, nb_plays
             FROM puzzles WHERE id = ? LIMIT 1;",
        )
        .or_database_error(path)?;
    let mut rows = statement.query(params![id]).or_database_error(path)?;
    let Some(row) = rows.next().or_database_error(path)? else {
        return Err(missing(path));
    };
    Ok(Puzzle {
        id: PuzzleId::new(id.to_string()),
        fen: row.get(0).or_database_error(path)?,
        moves: row.get(1).or_database_error(path)?,
        rating: Rating::new(row.get(2).or_database_error(path)?),
        rating_deviation: row.get(3).or_database_error(path)?,
        popularity: row.get(4).or_database_error(path)?,
        nb_plays: row.get(5).or_database_error(path)?,
    })
}

fn missing(path: &Path) -> SolvePuzzlesError {
    SolvePuzzlesError::DatabaseFailed(format!(
        "matched puzzle disappeared from {}",
        path.display()
    ))
}
