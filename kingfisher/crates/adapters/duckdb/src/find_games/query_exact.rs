//! Exact-position search using the position index and replay confirmation.

mod build_exact_candidates;
mod count_exact_matches;
mod replay_exact_row;
mod run_general_exact;
mod run_start_exact;

use duckdb::types::Value;
use kingfisher_app::find_games::{
    FindGamesError, FindGamesJob, FindGamesResult, GameCursor, GameOrder, GameRow,
};
use shakmaty::Chess;

use super::search_database::SearchDatabase;

pub(super) struct ExactContext<'a> {
    pub(super) search: &'a SearchDatabase,
    pub(super) target: &'a Chess,
}

pub(super) struct Matched {
    pub(super) id: u32,
    pub(super) sort_key: i64,
    pub(super) ply: u32,
    pub(super) row: Option<GameRow>,
}

pub(super) struct GeneralState {
    pub(super) returned: usize,
    pub(super) next: Option<GameCursor>,
    pub(super) limit: usize,
    pub(super) scanned: u64,
    pub(super) matched: u64,
    pub(super) pending: Vec<GameRow>,
}

pub(crate) fn run_exact(
    search: &SearchDatabase,
    job: &mut FindGamesJob<'_>,
    target: &Chess,
) -> Result<FindGamesResult, FindGamesError> {
    let context = ExactContext { search, target };
    if target == &Chess::new() {
        run_start_exact::run(&context, job)
    } else {
        run_general_exact::run(&context, job)
    }
}

pub(super) fn compare_matches(
    left: &Matched,
    right: &Matched,
    order: GameOrder,
) -> std::cmp::Ordering {
    let main = match order.direction {
        kingfisher_app::find_games::SortDirection::Ascending => left.sort_key.cmp(&right.sort_key),
        kingfisher_app::find_games::SortDirection::Descending => right.sort_key.cmp(&left.sort_key),
    };
    main.then_with(|| right.id.cmp(&left.id))
}

pub(super) type CandidateQuery = (String, Vec<Value>);
