//! Confirms an indexed exact candidate by replaying its moves.

use kingfisher_app::find_games::FindGamesError;
use shakmaty::Chess;

use super::super::query_page::database_error;
use super::ExactContext;
use crate::store_game::{ReplayFields, walk_replay_fields};

impl ExactContext<'_> {
    pub(super) fn confirm_row(&self, row: &duckdb::Row<'_>) -> Result<Option<u32>, FindGamesError> {
        let start_fen: Option<String> = row.get(15).map_err(database_error)?;
        let moves: Vec<u8> = row.get(16).map_err(database_error)?;
        let tag_names: Vec<u8> = row.get(17).map_err(database_error)?;
        let tag_values: Vec<u8> = row.get(18).map_err(database_error)?;
        confirm_replay(
            ReplayFields {
                start_fen: start_fen.as_deref(),
                moves: &moves,
                tag_names: &tag_names,
                tag_values: &tag_values,
            },
            self.target,
        )
    }
}

fn confirm_replay(fields: ReplayFields<'_>, target: &Chess) -> Result<Option<u32>, FindGamesError> {
    let mut matched = None;
    walk_replay_fields(fields, |position, _, ply| {
        if position == target {
            matched = Some(ply);
            true
        } else {
            false
        }
    })
    .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    Ok(matched)
}
