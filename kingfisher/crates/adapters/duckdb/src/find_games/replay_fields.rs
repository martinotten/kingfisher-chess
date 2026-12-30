//! Owned replay columns shared by condition and exact searches.

use crate::store_game::ReplayFields;

pub(super) struct ReplayFieldsOwned {
    pub(super) start_fen: Option<String>,
    pub(super) moves: Vec<u8>,
    pub(super) tag_names: Vec<u8>,
    pub(super) tag_values: Vec<u8>,
}

impl ReplayFieldsOwned {
    pub(super) fn read(row: &duckdb::Row<'_>, offset: usize) -> duckdb::Result<Self> {
        Ok(Self {
            start_fen: row.get(offset)?,
            moves: row.get(offset + 1)?,
            tag_names: row.get(offset + 2)?,
            tag_values: row.get(offset + 3)?,
        })
    }

    pub(super) fn borrow(&self) -> ReplayFields<'_> {
        ReplayFields {
            start_fen: self.start_fen.as_deref(),
            moves: &self.moves,
            tag_names: &self.tag_names,
            tag_values: &self.tag_values,
        }
    }
}
