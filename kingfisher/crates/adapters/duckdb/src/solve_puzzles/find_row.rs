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
            "SELECT puzzle_key, fen, moves, rating, rating_deviation, popularity, nb_plays,
                    theme0, theme1, theme2, theme3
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
        themes: modern_themes(
            connection,
            path,
            [
                row.get(7).or_database_error(path)?,
                row.get(8).or_database_error(path)?,
                row.get(9).or_database_error(path)?,
                row.get(10).or_database_error(path)?,
            ],
        )?,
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
        themes: legacy_themes(connection, path, id)?,
    })
}

fn missing(path: &Path) -> SolvePuzzlesError {
    SolvePuzzlesError::DatabaseFailed(format!(
        "matched puzzle disappeared from {}",
        path.display()
    ))
}

fn modern_themes(
    connection: &Connection,
    path: &Path,
    masks: [u64; 4],
) -> Result<Vec<String>, SolvePuzzlesError> {
    if !super::detect_schema::table_exists(connection, path, "themes")? {
        return Ok(Vec::new());
    }
    let mut statement = connection
        .prepare("SELECT id, name FROM themes ORDER BY id;")
        .or_database_error(path)?;
    let mut rows = statement.query([]).or_database_error(path)?;
    let mut names = Vec::new();
    while let Some(row) = rows.next().or_database_error(path)? {
        let id: u32 = row.get(0).or_database_error(path)?;
        let name: String = row.get(1).or_database_error(path)?;
        let word = usize::try_from(id / 64).unwrap_or(usize::MAX);
        if masks
            .get(word)
            .is_some_and(|mask| mask & (1_u64 << (id % 64)) != 0)
        {
            names.push(name);
        }
    }
    Ok(names)
}

fn legacy_themes(
    connection: &Connection,
    path: &Path,
    id: i64,
) -> Result<Vec<String>, SolvePuzzlesError> {
    let has_tables = super::detect_schema::table_exists(connection, path, "themes")?
        && super::detect_schema::table_exists(connection, path, "puzzle_themes")?;
    if !has_tables {
        return Ok(Vec::new());
    }
    let mut statement = connection
        .prepare(
            "SELECT t.name FROM puzzle_themes pt
             JOIN themes t ON t.id = pt.theme_id
             WHERE pt.puzzle_id = ? ORDER BY t.name;",
        )
        .or_database_error(path)?;
    let rows = statement
        .query_map(params![id], |row| row.get::<_, String>(0))
        .or_database_error(path)?;
    let mut names = Vec::new();
    for row in rows {
        names.push(row.or_database_error(path)?);
    }
    Ok(names)
}
