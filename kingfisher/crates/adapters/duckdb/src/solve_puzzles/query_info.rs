//! Reads puzzle counts, rating ranges and theme counts.

use std::path::Path;

use duckdb::Connection;

use kingfisher_app::solve_puzzles::{
    PuzzleDatabaseInfo, Rating, RatingRange, SolvePuzzlesError, ThemeCount,
};

use super::detect_schema::{Schema, database_error, read_info, table_exists};
use super::open_database;

/// Reads the summary of a puzzle database without modifying it.
pub(crate) fn query_info(path: &Path) -> Result<PuzzleDatabaseInfo, SolvePuzzlesError> {
    let opened = open_database::open(path)?;
    match opened.schema {
        Schema::Modern => info_modern(&opened.connection, path),
        Schema::Legacy => info_legacy(&opened.connection, path),
    }
}

fn info_modern(
    connection: &Connection,
    path: &Path,
) -> Result<PuzzleDatabaseInfo, SolvePuzzlesError> {
    let puzzle_count = parse_u64(
        path,
        read_info(connection, path, "puzzle_count")?.as_deref(),
        "puzzle count",
    )?;
    let min = parse_u16(path, read_info(connection, path, "min_rating")?.as_deref())?;
    let max = parse_u16(path, read_info(connection, path, "max_rating")?.as_deref())?;
    let rating_range = (puzzle_count > 0).then(|| RatingRange {
        min: Rating::new(min),
        max: Rating::new(max.max(min)),
    });
    let themes = if table_exists(connection, path, "themes")? {
        theme_rows(
            connection,
            path,
            "SELECT name, puzzle_count FROM themes ORDER BY name;",
        )?
    } else {
        Vec::new()
    };
    Ok(PuzzleDatabaseInfo {
        puzzle_count,
        rating_range,
        themes,
    })
}

fn info_legacy(
    connection: &Connection,
    path: &Path,
) -> Result<PuzzleDatabaseInfo, SolvePuzzlesError> {
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM puzzles;", [], |row| row.get(0))
        .map_err(|error| database_error(path, &error))?;
    let puzzle_count = u64::try_from(count.max(0))
        .map_err(|_| SolvePuzzlesError::DatabaseFailed("invalid puzzle count".to_owned()))?;
    let (min, max) = connection
        .query_row("SELECT MIN(rating), MAX(rating) FROM puzzles;", [], |row| {
            Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, Option<i64>>(1)?))
        })
        .map_err(|error| database_error(path, &error))?;
    let rating_range = match (puzzle_count > 0, min, max) {
        (true, Some(min), Some(max)) => {
            let min = to_rating(path, min)?;
            let max = to_rating(path, max)?;
            Some(RatingRange {
                min: Rating::new(min.min(max)),
                max: Rating::new(max.max(min)),
            })
        }
        _ => None,
    };
    let themes = if table_exists(connection, path, "themes")?
        && table_exists(connection, path, "puzzle_themes")?
    {
        theme_rows(
            connection,
            path,
            "SELECT t.name, COUNT(*) FROM themes t
             JOIN puzzle_themes pt ON pt.theme_id = t.id
             GROUP BY t.name ORDER BY t.name;",
        )?
    } else {
        Vec::new()
    };
    Ok(PuzzleDatabaseInfo {
        puzzle_count,
        rating_range,
        themes,
    })
}

fn theme_rows(
    connection: &Connection,
    path: &Path,
    sql: &str,
) -> Result<Vec<ThemeCount>, SolvePuzzlesError> {
    let mut statement = connection
        .prepare(sql)
        .map_err(|error| database_error(path, &error))?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| database_error(path, &error))?;
    let mut themes = Vec::new();
    for row in rows {
        let (name, count) = row.map_err(|error| database_error(path, &error))?;
        let count = u64::try_from(count.max(0)).unwrap_or_default();
        themes.push(ThemeCount { name, count });
    }
    Ok(themes)
}

fn parse_u64(path: &Path, value: Option<&str>, what: &str) -> Result<u64, SolvePuzzlesError> {
    value
        .and_then(|text| text.trim().parse::<u64>().ok())
        .ok_or_else(|| SolvePuzzlesError::DatabaseFailed(format!("missing {what} in {path:?}")))
}

fn parse_u16(path: &Path, value: Option<&str>) -> Result<u16, SolvePuzzlesError> {
    value
        .and_then(|text| text.trim().parse::<u16>().ok())
        .ok_or_else(|| SolvePuzzlesError::DatabaseFailed(format!("invalid rating in {path:?}")))
}

fn to_rating(path: &Path, value: i64) -> Result<u16, SolvePuzzlesError> {
    u16::try_from(value)
        .map_err(|_| SolvePuzzlesError::DatabaseFailed(format!("invalid rating in {path:?}")))
}
