//! Condition search: replay candidates in parallel and stream page hits.

mod replay_matches;
mod scan_id_order;
mod scan_key_order;

use duckdb::types::Value;
use kingfisher_app::filter_games::BoardCondition;
use kingfisher_app::find_games::{
    FindGamesError, FindGamesJob, FindGamesResult, GameCursor, GameRow,
};

use super::search_database::SearchDatabase;
use crate::store_game::ReplayFields;

const SCAN_CHUNK: usize = 4_096;
const ID_CHUNK_SPAN: u32 = 65_536;
const KEY_BATCH: usize = 4_096;
const FETCH_CHUNK: usize = 256;

pub(super) struct SearchQuery {
    pub(super) sql: String,
    pub(super) params: Vec<Value>,
}

pub(super) struct CandidateRow {
    pub(super) id: u32,
    pub(super) sort_key: i64,
    pub(super) replay: ReplayFieldsOwned,
}

pub(super) struct ReplayFieldsOwned {
    pub(super) start_fen: Option<String>,
    pub(super) moves: Vec<u8>,
    pub(super) tag_names: Vec<u8>,
    pub(super) tag_values: Vec<u8>,
}

impl ReplayFieldsOwned {
    pub(super) fn borrow(&self) -> ReplayFields<'_> {
        ReplayFields {
            start_fen: self.start_fen.as_deref(),
            moves: &self.moves,
            tag_names: &self.tag_names,
            tag_values: &self.tag_values,
        }
    }
}

#[derive(Default)]
pub(super) struct ScanState {
    pub(super) scanned: u64,
    pub(super) total: u64,
    pub(super) returned: usize,
    pub(super) next: Option<GameCursor>,
    pub(super) pending: Vec<GameRow>,
    pub(super) stop: bool,
}

pub(super) struct ConditionSearch<'a> {
    pub(super) search: &'a SearchDatabase,
    pub(super) condition: &'a BoardCondition,
}

pub(crate) fn run_condition(
    search: &SearchDatabase,
    job: &mut FindGamesJob<'_>,
    condition: &BoardCondition,
) -> Result<FindGamesResult, FindGamesError> {
    ConditionSearch { search, condition }.run(job)
}
