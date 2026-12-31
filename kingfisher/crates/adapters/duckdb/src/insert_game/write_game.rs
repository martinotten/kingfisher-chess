//! One game, its positions and the counters, written together or not at all.

use duckdb::{Connection, OptionalExt, ToSql, params};

use crate::filter_games::{fold_mode_name, fold_mode_of, read_fold_mode};
use crate::open_database::store_schema::{
    self, GAME_COLUMNS, HIGHEST_GAME_ID_KEY, POSITIONS_THROUGH_KEY, SEARCH_FOLD_KEY,
};
use crate::store_game::{IndexReplay, NO_MOVE_BYTE, ReplayScratch, StoredGame};

/// Writes `game` and returns its number, or `None` when the game it
/// `replaces` is gone.
pub(super) fn write_game(
    connection: &Connection,
    game: &StoredGame,
    replaces: Option<u64>,
) -> duckdb::Result<Option<u64>> {
    if replaces.is_none()
        && let Some(id) = find_same_game(connection, game)?
    {
        return Ok(Some(u64::from(id)));
    }
    let transaction = connection.unchecked_transaction()?;
    let written = match replaces {
        Some(id) => replace_row(&transaction, game, id)?,
        None => Some(append_row(&transaction, game)?),
    };
    let Some(id) = written else {
        return Ok(None);
    };
    write_positions(&transaction, game, id)?;
    widen_search_fold(&transaction, game)?;
    transaction.commit()?;
    connection.execute_batch("CHECKPOINT;")?;
    Ok(Some(u64::from(id)))
}

fn find_same_game(connection: &Connection, game: &StoredGame) -> duckdb::Result<Option<u32>> {
    let sql = "SELECT id FROM games WHERE fingerprint = ? ORDER BY id LIMIT 1;";
    let mut statement = connection.prepare(sql)?;
    statement
        .query_row(params![game.fingerprint], |row| row.get(0))
        .optional()
}

fn append_row(connection: &Connection, game: &StoredGame) -> duckdb::Result<u32> {
    let id = store_schema::next_game_id(connection)?;
    let mut appender = store_schema::game_appender(connection)?;
    game.write_row(id, |row| appender.append_row(row))?;
    appender.flush()?;
    store_schema::write_info(connection, HIGHEST_GAME_ID_KEY, &id.to_string())?;
    Ok(id)
}

/// Changes the row in place, because searches read the games in the order of their numbers.
fn replace_row(connection: &Connection, game: &StoredGame, id: u64) -> duckdb::Result<Option<u32>> {
    let Ok(id) = u32::try_from(id) else {
        return Ok(None);
    };
    let sql = format!(
        "UPDATE games SET {} = ? WHERE id = ?;",
        GAME_COLUMNS.join(" = ?, ")
    );
    let changed = game.write_row(id, |row| {
        let mut values: Vec<&dyn ToSql> = row.to_vec();
        values.push(&id);
        connection.execute(&sql, values.as_slice())
    })?;
    Ok((changed > 0).then_some(id))
}

/// Brings the index up to date. An index that lacks earlier games stays as it
/// is, because completing it takes in this game too.
fn write_positions(connection: &Connection, game: &StoredGame, id: u32) -> duckdb::Result<()> {
    let through = store_schema::read_counter(connection, POSITIONS_THROUGH_KEY)?;
    if id > through.saturating_add(1) {
        return Ok(());
    }
    connection.execute("DELETE FROM positions WHERE game_id = ?;", params![id])?;
    let mut scratch = ReplayScratch::default();
    let positions = scratch
        .replay_index_game(IndexReplay {
            moves: &game.moves,
            start_fen: game.start_fen.as_deref(),
            tag_names: &game.tag_names,
            tag_values: &game.tag_values,
        })
        .map_err(|error| duckdb::Error::ToSqlConversionFailure(Box::new(error)))?;
    let mut appender = store_schema::position_appender(connection)?;
    for position in positions {
        let next_move = Some(position.next_move).filter(|code| *code != NO_MOVE_BYTE);
        appender.append_row(params![position.hash, next_move, id])?;
    }
    appender.flush()?;
    if id > through {
        store_schema::write_info(connection, POSITIONS_THROUGH_KEY, &id.to_string())?;
    }
    Ok(())
}

/// Texts with accents need a wider comparison than the stored games did.
fn widen_search_fold(connection: &Connection, game: &StoredGame) -> duckdb::Result<()> {
    let known = read_fold_mode(connection)?;
    let needed = known.max(fold_mode_of(game.searched_texts()));
    store_schema::write_info(connection, SEARCH_FOLD_KEY, fold_mode_name(needed))
}
