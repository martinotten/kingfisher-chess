//! Reads one display row of the games table.

use duckdb::Row;
use kingfisher_app::find_games::{GameId, GameRow};
use kingfisher_domain::game_tree::Outcome;

/// Columns making up a [`GameRow`], without moves or tag blobs.
pub(crate) const GAME_ROW_COLUMNS: &str = "white, white_rating, white_title, black, \
black_rating, black_title, event, site, round, date, time_control, result, ply_count";

/// Reads one display row starting at `offset` in a query result row.
pub(crate) fn read_game_row(
    row: &Row<'_>,
    offset: usize,
    id: u32,
    matched_ply: Option<u32>,
) -> duckdb::Result<GameRow> {
    let result: String = row.get(offset + 11)?;
    Ok(GameRow {
        id: GameId(u64::from(id)),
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
        time_control: row.get(offset + 10)?,
        result: Outcome::from_token(result.trim()).unwrap_or(Outcome::Unknown),
        ply_count: row.get(offset + 12)?,
        matched_ply,
    })
}
