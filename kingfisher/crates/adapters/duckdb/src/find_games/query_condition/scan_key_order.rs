//! Key-ordered condition scanning over minimal `(id, key)` batches.

use duckdb::types::Value;
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesProgress, FindGamesRequest, GameCursor,
};

use super::super::query_page::{append_cursor, check_cancel, order_clause, sort_expression};
use super::super::read_candidate_keys::{grow_key_batch, initial_key_batch, key_cursor, read_keys};
use super::{ConditionSearch, FETCH_CHUNK, ScanState};
use crate::filter_games::build_game_filter;

impl ConditionSearch<'_> {
    pub(super) fn scan_key_order(
        &self,
        job: &mut FindGamesJob<'_>,
        state: &mut ScanState,
    ) -> Result<Option<u64>, FindGamesError> {
        let mut cursor = job.request.after;
        let mut batch = initial_key_batch(job.request.limit);
        loop {
            check_cancel(job.cancel)?;
            let keys = self.sorted_keys(KeyBatch {
                request: job.request,
                cancel: job.cancel,
                cursor,
                limit: batch,
            })?;
            if keys.is_empty() {
                return Ok(Some(state.total));
            }
            let exhausted = keys.len() < batch;
            self.scan_key_batch(job, state, &keys)?;
            if state.returned >= job.request.limit {
                return Ok(None);
            }
            if exhausted {
                return Ok(Some(state.total));
            }
            cursor = keys.last().map(|(id, sort_key)| key_cursor(*id, *sort_key));
            batch = grow_key_batch(batch);
        }
    }

    fn sorted_keys(&self, batch: KeyBatch<'_>) -> Result<Vec<(u32, i64)>, FindGamesError> {
        let (sql, params) = key_query(self.search, batch);
        read_keys(&self.search.connection, &sql, &params, batch.cancel)
    }

    fn scan_key_batch(
        &self,
        job: &mut FindGamesJob<'_>,
        state: &mut ScanState,
        keys: &[(u32, i64)],
    ) -> Result<(), FindGamesError> {
        let fetch_chunk = if job.request.after.is_some() {
            job.request.limit.saturating_mul(2).clamp(4, FETCH_CHUNK)
        } else {
            FETCH_CHUNK
        };
        for chunk_keys in keys.chunks(fetch_chunk) {
            let chunk = self.fetch_candidate_rows(chunk_keys, job.cancel)?;
            let matched = self.match_chunk(&chunk, job.cancel)?;
            state.scanned = state.scanned.saturating_add(chunk.len() as u64);
            let page_hits = super::replay_matches::process_matches(job, state, chunk, matched)?;
            self.emit_page_hits(job, state, page_hits)?;
            super::super::query_page::emit_pending(&mut state.pending, job.on_event);
            (job.on_event)(FindGamesEvent::Progress(FindGamesProgress {
                scanned: state.scanned,
                matched: state.total,
            }));
            if state.returned >= job.request.limit {
                return Ok(());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct KeyBatch<'a> {
    request: &'a FindGamesRequest,
    cancel: &'a kingfisher_app::run_jobs::Cancel,
    cursor: Option<GameCursor>,
    limit: usize,
}

fn key_query(
    search: &super::super::search_database::SearchDatabase,
    batch: KeyBatch<'_>,
) -> (String, Vec<Value>) {
    let request = batch.request;
    let mut filter = build_game_filter(&request.filter, "", search.fold);
    let mut params = Vec::new();
    let mut clauses = filter.clauses;
    params.append(&mut filter.params);
    clauses.push("id <= ?".to_owned());
    params.push(Value::BigInt(i64::from(search.cutoff)));
    if let Some(cursor) = batch.cursor {
        append_cursor(&mut clauses, &mut params, request.order, cursor);
    }
    let mut sql = format!(
        "SELECT CAST(id AS BIGINT), {} AS sort_key FROM games WHERE {} {}",
        sort_expression(request.order.sort, ""),
        clauses.join(" AND "),
        order_clause(request.order, "")
    );
    append_limit(&mut sql, batch.limit);
    (sql, params)
}

fn append_limit(sql: &mut String, limit: usize) {
    let value = i64::try_from(limit).unwrap_or(-1);
    sql.push_str(&format!(" LIMIT {value};"));
}
