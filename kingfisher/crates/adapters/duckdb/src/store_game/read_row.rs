//! Column list and decoder shared by database searches.

use duckdb::Row;

use super::describe_game::{StoredColumns, StoredRow};
use kingfisher_domain::game_tree::Outcome;

pub(crate) const STORED_ROW_COLUMNS: &str = "white, white_rating, white_title, black, \
black_rating, black_title, event, site, round, date, date_key, time_control, start_fen, \
moves, tag_names, tag_values, movetext, result";

/// Columns needed to replay an explore candidate and classify its outcome.
pub(crate) const CANDIDATE_ROW_COLUMNS: &str = "result, white_rating, black_rating, \
date_key, start_fen, moves, tag_names, tag_values";

/// Reads the standard stored game columns starting at `offset`.
pub(crate) fn read_stored_row(row: &Row<'_>, offset: usize) -> duckdb::Result<StoredRow> {
    let result: String = row.get(offset + 17)?;
    let outcome = Outcome::from_token(result.trim()).unwrap_or(Outcome::Unknown);
    let columns = StoredColumns {
        white: row.get(offset)?,
        white_rating: row.get(offset + 1)?,
        white_title: row.get(offset + 2)?,
        black: row.get(offset + 3)?,
        black_rating: row.get(offset + 4)?,
        black_title: row.get(offset + 5)?,
        event: row.get(offset + 6)?,
        site: row.get(offset + 7)?,
        round: row.get(offset + 8)?,
        date: row.get(offset + 9)?,
        date_key: row.get(offset + 10)?,
        time_control: row.get(offset + 11)?,
        start_fen: row.get(offset + 12)?,
        outcome,
    };
    Ok(StoredRow {
        columns,
        moves: row.get(offset + 13)?,
        tag_names: row.get(offset + 14)?,
        tag_values: row.get(offset + 15)?,
        movetext: row.get(offset + 16)?,
    })
}

/// Reads only the columns needed by position exploration, starting at `offset`.
pub(crate) fn read_candidate_row(row: &Row<'_>, offset: usize) -> duckdb::Result<StoredRow> {
    let result: String = row.get(offset)?;
    let outcome = Outcome::from_token(result.trim()).unwrap_or(Outcome::Unknown);
    let columns = StoredColumns {
        white: None,
        white_rating: row.get(offset + 1)?,
        white_title: None,
        black: None,
        black_rating: row.get(offset + 2)?,
        black_title: None,
        event: None,
        site: None,
        round: None,
        date: None,
        date_key: row.get(offset + 3)?,
        time_control: None,
        start_fen: row.get(offset + 4)?,
        outcome,
    };
    Ok(StoredRow {
        columns,
        moves: row.get(offset + 5)?,
        tag_names: row.get(offset + 6)?,
        tag_values: row.get(offset + 7)?,
        movetext: None,
    })
}
