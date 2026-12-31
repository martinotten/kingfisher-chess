//! Naming many games at once in a query.

use duckdb::Connection;

/// Keeps `games` in a temporary table and returns the condition that holds for
/// exactly their rows. A query with the numbers themselves would grow without limit.
pub(crate) fn choose_games(
    connection: &Connection,
    games: impl IntoIterator<Item = u64>,
) -> duckdb::Result<&'static str> {
    connection
        .execute_batch("CREATE OR REPLACE TEMP TABLE chosen_games (chosen_id UBIGINT NOT NULL);")?;
    let mut appender = connection.appender("chosen_games")?;
    for game in games {
        appender.append_row([game])?;
    }
    appender.flush()?;
    Ok("id IN (SELECT chosen_id FROM chosen_games)")
}
