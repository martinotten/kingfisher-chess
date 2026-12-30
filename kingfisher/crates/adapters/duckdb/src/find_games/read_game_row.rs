//! Converts stored game rows into list rows.

use kingfisher_app::find_games::{GameId, GameRow};

use crate::store_game::{StoredColumns, StoredRow};

pub(crate) fn game_row(id: u32, stored: StoredRow, matched_ply: Option<u32>) -> GameRow {
    let StoredColumns {
        white,
        white_rating,
        white_title,
        black,
        black_rating,
        black_title,
        event,
        site,
        round,
        date,
        time_control,
        outcome,
        ..
    } = stored.columns;
    GameRow {
        id: GameId(u64::from(id)),
        white,
        white_rating,
        white_title,
        black,
        black_rating,
        black_title,
        event,
        site,
        round,
        date,
        result: outcome,
        time_control,
        ply_count: ply_count(stored.moves.len()),
        matched_ply,
    }
}

fn ply_count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}
