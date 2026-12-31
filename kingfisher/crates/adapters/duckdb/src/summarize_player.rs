//! Reading the games of one player from a DuckDB file.

use std::path::Path;

use duckdb::{Connection, Row, params};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::summarize_player::{
    PlayerGame, Speed, SummarizePlayerError, SummarizePlayerPort,
};
use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::name_opening::find_opening;

use crate::filter_games::interruptible;
use crate::open_database::open_read_only_for_search;
use crate::store_game::{ReplayFields, walk_replay_fields};

/// No named opening is longer than this many half-moves.
const OPENING_PLIES: u32 = 36;

const GAMES_SQL: &str = "SELECT white IS NOT DISTINCT FROM ?1, result, \
CASE WHEN white IS NOT DISTINCT FROM ?1 THEN white_rating ELSE black_rating END, \
date_key, time_control, start_fen, moves, tag_names, tag_values \
FROM games WHERE white = ?1 OR black = ?1 ORDER BY id;";

/// Reads players from databases stored in DuckDB files.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbPlayers;

impl SummarizePlayerPort for DuckDbPlayers {
    fn list_games(
        &self,
        database: &Path,
        player: &str,
        cancel: &Cancel,
    ) -> Result<Vec<PlayerGame>, SummarizePlayerError> {
        let (connection, _lease) = open_read_only_for_search(database)
            .map_err(|error| SummarizePlayerError::Failed(error.to_string()))?;
        interruptible(
            &connection,
            cancel,
            || read_games(&connection, player, cancel),
            || SummarizePlayerError::Cancelled,
        )
    }
}

fn read_games(
    connection: &Connection,
    player: &str,
    cancel: &Cancel,
) -> Result<Vec<PlayerGame>, SummarizePlayerError> {
    let failed = |error: duckdb::Error| SummarizePlayerError::Failed(error.to_string());
    let mut statement = connection.prepare(GAMES_SQL).map_err(failed)?;
    let mut rows = statement.query(params![player]).map_err(failed)?;
    let mut games = Vec::new();
    while let Some(row) = rows.next().map_err(failed)? {
        if cancel.is_cancelled() {
            return Err(SummarizePlayerError::Cancelled);
        }
        games.push(read_game(row).map_err(failed)?);
    }
    Ok(games)
}

fn read_game(row: &Row<'_>) -> duckdb::Result<PlayerGame> {
    let result: Option<String> = row.get(1)?;
    let outcome = result.and_then(|token| Outcome::from_token(token.trim()));
    let rating: Option<i32> = row.get(2)?;
    let time_control: Option<String> = row.get(4)?;
    let start_fen: Option<String> = row.get(5)?;
    let (moves, tag_names, tag_values): (Vec<u8>, Vec<u8>, Vec<u8>) =
        (row.get(6)?, row.get(7)?, row.get(8)?);
    let opening = opening_of(ReplayFields {
        start_fen: start_fen.as_deref(),
        moves: &moves,
        tag_names: &tag_names,
        tag_values: &tag_values,
    });
    Ok(PlayerGame {
        white: row.get(0)?,
        outcome: outcome.unwrap_or(Outcome::Unknown),
        rating: rating.and_then(|rating| u16::try_from(rating).ok()),
        date: row.get::<_, Option<i32>>(3)?.unwrap_or(0),
        speed: time_control.as_deref().and_then(Speed::from_tag),
        opening,
    })
}

/// The last named position decides; its variation is left out.
fn opening_of(game: ReplayFields<'_>) -> Option<&'static str> {
    let mut opening = None;
    // A damaged game keeps the name its readable part has.
    let _damaged = walk_replay_fields(game, |position, _, ply| {
        opening = find_opening(position).or(opening);
        ply >= OPENING_PLIES
    });
    let name = opening?.name;
    Some(name.split(':').next().unwrap_or(name))
}
