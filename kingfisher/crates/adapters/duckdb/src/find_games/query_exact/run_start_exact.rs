//! Exact search for the standard start position, merging standard and replay tails.

use duckdb::params_from_iter;
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesRequest, FindGamesResult, GameCursor,
    GameId, GameOrder, GameRow,
};
use kingfisher_app::run_jobs::Cancel;

use super::super::query_page::{
    check_cancel, database_error, emit_hits, fetch_rows, query_count, query_keys,
};
use super::{ExactContext, Matched, compare_matches};

pub(super) fn run(
    context: &ExactContext<'_>,
    job: &mut FindGamesJob<'_>,
) -> Result<FindGamesResult, FindGamesError> {
    check_cancel(job.cancel)?;
    let standard = context.load_standard(job.request, job.cancel)?;
    let nonstandard = context.load_nonstandard(job.request, job.cancel)?;
    let total = context.start_total(job.request, job.cancel, nonstandard.len())?;
    let merged = merge(standard, nonstandard, job.request);
    let (hits, next) = context.materialize(merged, job.cancel)?;
    let returned = hits.len();
    emit_hits(&hits, job.on_event);
    if let Some(total) = total {
        (job.on_event)(FindGamesEvent::Count(total));
    }
    Ok(FindGamesResult {
        total,
        returned,
        next: if returned == job.request.limit {
            next
        } else {
            None
        },
    })
}

impl ExactContext<'_> {
    fn load_standard(
        &self,
        request: &FindGamesRequest,
        cancel: &Cancel,
    ) -> Result<Vec<Matched>, FindGamesError> {
        let keys = query_keys(self.search, request, cancel, Some("start_fen IS NULL"))?;
        let mut rows = fetch_rows(self.search, &keys, cancel)?;
        let mut matched = Vec::with_capacity(keys.len());
        for (id, sort_key) in keys {
            let row = rows.remove(&id).ok_or_else(|| {
                FindGamesError::DatabaseFailed("page game disappeared".to_owned())
            })?;
            matched.push(Matched {
                id,
                sort_key,
                ply: 0,
                row: Some(row),
            });
        }
        Ok(matched)
    }

    fn load_nonstandard(
        &self,
        request: &FindGamesRequest,
        cancel: &Cancel,
    ) -> Result<Vec<Matched>, FindGamesError> {
        let (sql, params) = self.candidate_sql(request, true, request.after);
        let mut statement = self
            .search
            .connection
            .prepare(&sql)
            .map_err(database_error)?;
        let mut rows = statement
            .query(params_from_iter(params.iter()))
            .map_err(database_error)?;
        let mut matched = Vec::new();
        while let Some(row) = rows.next().map_err(database_error)? {
            check_cancel(cancel)?;
            let id: u32 = row.get(0).map_err(database_error)?;
            let sort_key: i64 = row.get(1).map_err(database_error)?;
            if let Some(ply) = self.confirm_row(row)? {
                matched.push(Matched {
                    id,
                    sort_key,
                    ply,
                    row: None,
                });
            }
        }
        Ok(matched)
    }

    fn start_total(
        &self,
        request: &FindGamesRequest,
        cancel: &Cancel,
        nonstandard_count: usize,
    ) -> Result<Option<u64>, FindGamesError> {
        if request.after.is_some() {
            return Ok(None);
        }
        let standard = query_count(self.search, request, cancel, Some("start_fen IS NULL"))?;
        Ok(Some(standard.saturating_add(nonstandard_count as u64)))
    }

    fn materialize(
        &self,
        merged: Vec<Matched>,
        cancel: &Cancel,
    ) -> Result<(Vec<GameRow>, Option<GameCursor>), FindGamesError> {
        let missing_keys: Vec<(u32, i64)> = merged
            .iter()
            .filter(|entry| entry.row.is_none())
            .map(|entry| (entry.id, entry.sort_key))
            .collect();
        let mut missing = fetch_rows(self.search, &missing_keys, cancel)?;
        let mut hits = Vec::with_capacity(merged.len());
        let mut next = None;
        for mut entry in merged {
            let mut row = match entry.row.take() {
                Some(row) => row,
                None => missing.remove(&entry.id).ok_or_else(|| {
                    FindGamesError::DatabaseFailed("matched game disappeared".to_owned())
                })?,
            };
            row.matched_ply = Some(entry.ply);
            next = Some(GameCursor {
                sort_key: entry.sort_key,
                id: GameId(u64::from(entry.id)),
            });
            hits.push(row);
        }
        Ok((hits, next))
    }
}

fn merge(mut left: Vec<Matched>, right: Vec<Matched>, request: &FindGamesRequest) -> Vec<Matched> {
    let order = request.order;
    let mut right = right.into_iter().peekable();
    let mut left = left.drain(..).peekable();
    let mut merged = Vec::with_capacity(request.limit.min(left.len() + right.len()));
    while merged.len() < request.limit && (left.peek().is_some() || right.peek().is_some()) {
        let take_left = should_take_left(left.peek(), right.peek(), order);
        if take_left {
            if let Some(entry) = left.next() {
                merged.push(entry);
            }
        } else if let Some(entry) = right.next() {
            merged.push(entry);
        }
    }
    merged
}

fn should_take_left(left: Option<&Matched>, right: Option<&Matched>, order: GameOrder) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => compare_matches(a, b, order) != std::cmp::Ordering::Greater,
        (Some(_), None) => true,
        _ => false,
    }
}
