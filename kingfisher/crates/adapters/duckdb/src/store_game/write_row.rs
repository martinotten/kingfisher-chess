//! The values of one `games` row in the order of its columns.

use duckdb::ToSql;

use super::describe_game::StoredGame;

impl StoredGame {
    /// Hands the values of the row numbered `id`, in the order of
    /// `GAME_COLUMNS`, to `write`.
    pub(crate) fn write_row<T>(&self, id: u32, write: impl FnOnce(&[&dyn ToSql]) -> T) -> T {
        write(&[
            &id,
            &self.fingerprint,
            &self.white,
            &self.white_rating,
            &self.white_title,
            &self.black,
            &self.black_rating,
            &self.black_title,
            &self.event,
            &self.site,
            &self.round,
            &self.date,
            &self.date_key,
            &self.result(),
            &self.time_control,
            &self.ply_count,
            &self.start_fen,
            &self.moves,
            &self.tag_names,
            &self.tag_values,
            &self.movetext,
        ])
    }

    /// The texts a search looks into.
    pub(crate) fn searched_texts(&self) -> impl Iterator<Item = &str> {
        [
            &self.white,
            &self.black,
            &self.event,
            &self.site,
            &self.round,
            &self.date,
            &self.time_control,
            &self.movetext,
        ]
        .into_iter()
        .filter_map(Option::as_deref)
    }
}
