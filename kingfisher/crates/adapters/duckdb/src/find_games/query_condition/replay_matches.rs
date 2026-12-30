//! Fetching, replaying and emitting condition candidates.

use std::collections::HashMap;

use duckdb::params_from_iter;
use duckdb::types::Value;
use kingfisher_app::filter_games::{BoardCondition, ConditionMatcher};
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesProgress, FindGamesResult, GameCursor,
    GameId, SortDirection,
};
use kingfisher_app::run_jobs::Cancel;

use super::super::query_page::{
    HIT_BATCH_SIZE, after_cursor, check_cancel, database_error, emit_pending, fetch_rows,
};
use super::scan_id_order::IdBounds;
use super::{
    CandidateRow, ConditionSearch, ID_CHUNK_SPAN, ReplayFieldsOwned, SCAN_CHUNK, ScanState,
    SearchQuery,
};
use crate::store_game::walk_replay_fields;

impl ConditionSearch<'_> {
    pub(super) fn run(
        &self,
        job: &mut FindGamesJob<'_>,
    ) -> Result<FindGamesResult, FindGamesError> {
        check_cancel(job.cancel)?;
        let count_total = job.request.after.is_none();
        let mut state = ScanState::default();
        let scanned_total = if job.request.order.sort == kingfisher_app::find_games::GameSort::Id {
            self.scan_id_order(job, &mut state)?;
            Some(state.total)
        } else {
            self.scan_key_order(job, &mut state)?
        };
        emit_pending(&mut state.pending, job.on_event);
        let total = self.finish_total(job, scanned_total, count_total)?;
        Ok(FindGamesResult {
            total,
            returned: state.returned,
            next: if state.returned == job.request.limit {
                state.next
            } else {
                None
            },
        })
    }

    fn finish_total(
        &self,
        job: &mut FindGamesJob<'_>,
        scanned_total: Option<u64>,
        count_total: bool,
    ) -> Result<Option<u64>, FindGamesError> {
        if !count_total {
            return Ok(None);
        }
        let count = match scanned_total {
            Some(total) => total,
            None => self.count_all_matches(job)?,
        };
        (job.on_event)(FindGamesEvent::Count(count));
        Ok(Some(count))
    }

    pub(super) fn fetch_candidate_rows(
        &self,
        keys: &[(u32, i64)],
        cancel: &Cancel,
    ) -> Result<Vec<CandidateRow>, FindGamesError> {
        let placeholders = std::iter::repeat_n("?", keys.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT id, start_fen, moves, tag_names, tag_values FROM games WHERE id IN ({placeholders});"
        );
        let params: Vec<Value> = keys.iter().map(|(id, _)| Value::UInt(*id)).collect();
        let mut statement = self
            .search
            .connection
            .prepare(&sql)
            .map_err(database_error)?;
        let mut rows = statement
            .query(params_from_iter(params.iter()))
            .map_err(database_error)?;
        let mut found = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().map_err(database_error)? {
            check_cancel(cancel)?;
            let id: u32 = row.get(0).map_err(database_error)?;
            let owned = ReplayFieldsOwned {
                start_fen: row.get(1).map_err(database_error)?,
                moves: row.get(2).map_err(database_error)?,
                tag_names: row.get(3).map_err(database_error)?,
                tag_values: row.get(4).map_err(database_error)?,
            };
            found.insert(id, owned);
        }
        Ok(order_candidates(keys, found))
    }

    pub(in crate::find_games) fn scan_query(
        &self,
        job: &mut FindGamesJob<'_>,
        query: &SearchQuery,
        state: &mut ScanState,
    ) -> Result<(), FindGamesError> {
        let mut statement = self
            .search
            .connection
            .prepare(&query.sql)
            .map_err(database_error)?;
        let mut rows = statement
            .query(params_from_iter(query.params.iter()))
            .map_err(database_error)?;
        let stop_when_full = job.request.after.is_some();
        loop {
            check_cancel(job.cancel)?;
            let limit = if job.request.after.is_some() {
                job.request.limit.saturating_mul(2).clamp(4, SCAN_CHUNK)
            } else {
                SCAN_CHUNK
            };
            let chunk = read_chunk(&mut rows, job.cancel, limit)?;
            if chunk.is_empty() {
                return Ok(());
            }
            let matched = self.match_chunk(&chunk, job.cancel)?;
            state.scanned = state.scanned.saturating_add(chunk.len() as u64);
            let hits = process_matches(job, state, chunk, matched)?;
            self.emit_page_hits(job, state, hits)?;
            emit_pending(&mut state.pending, job.on_event);
            (job.on_event)(FindGamesEvent::Progress(FindGamesProgress {
                scanned: state.scanned,
                matched: state.total,
            }));
            if stop_when_full && state.returned >= job.request.limit {
                state.stop = true;
                return Ok(());
            }
        }
    }

    pub(super) fn emit_page_hits(
        &self,
        job: &mut FindGamesJob<'_>,
        state: &mut ScanState,
        hits: Vec<PageHit>,
    ) -> Result<(), FindGamesError> {
        if hits.is_empty() {
            return Ok(());
        }
        let keys: Vec<(u32, i64)> = hits.iter().map(|hit| (hit.id, 0)).collect();
        let mut stored = fetch_rows(self.search, &keys, job.cancel)?;
        for hit in hits {
            let mut row = stored.remove(&hit.id).ok_or_else(|| {
                FindGamesError::DatabaseFailed("matched game disappeared".to_owned())
            })?;
            row.matched_ply = Some(hit.ply);
            state.pending.push(row);
            if state.pending.len() >= HIT_BATCH_SIZE {
                emit_pending(&mut state.pending, job.on_event);
            }
        }
        Ok(())
    }

    pub(super) fn count_all_matches(
        &self,
        job: &mut FindGamesJob<'_>,
    ) -> Result<u64, FindGamesError> {
        let cutoff = self.search.cutoff;
        let mut total = 0_u64;
        let mut low = 0_u32;
        while low < cutoff {
            check_cancel(job.cancel)?;
            let high = low.saturating_add(ID_CHUNK_SPAN).min(cutoff);
            let query = self.id_range_sql(
                job.request,
                IdBounds {
                    low_exclusive: low,
                    upper: high,
                },
                SortDirection::Ascending,
            );
            total = total.saturating_add(self.count_query(job, &query)?);
            low = high;
        }
        Ok(total)
    }

    fn count_query(
        &self,
        job: &FindGamesJob<'_>,
        query: &SearchQuery,
    ) -> Result<u64, FindGamesError> {
        let mut statement = self
            .search
            .connection
            .prepare(&query.sql)
            .map_err(database_error)?;
        let mut rows = statement
            .query(params_from_iter(query.params.iter()))
            .map_err(database_error)?;
        let mut total = 0_u64;
        loop {
            check_cancel(job.cancel)?;
            let chunk = read_chunk(&mut rows, job.cancel, SCAN_CHUNK)?;
            if chunk.is_empty() {
                return Ok(total);
            }
            let matched = self.match_chunk(&chunk, job.cancel)?;
            total = total
                .saturating_add(matched.iter().filter(|matched| matched.is_some()).count() as u64);
        }
    }

    pub(in crate::find_games) fn match_chunk(
        &self,
        chunk: &[CandidateRow],
        cancel: &Cancel,
    ) -> Result<Vec<Option<u32>>, FindGamesError> {
        let workers = std::thread::available_parallelism().map_or(1, |value| value.get().min(8));
        if workers <= 1 || chunk.len() < 32 {
            return match_slice(chunk, self.condition, cancel);
        }
        let part = chunk.len().div_ceil(workers);
        let condition = self.condition;
        let results = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for slice in chunk.chunks(part) {
                let child = cancel.child();
                handles.push(scope.spawn(move || match_slice(slice, condition, &child)));
            }
            collect_workers(handles)
        })?;
        Ok(results.into_iter().flatten().collect())
    }
}

fn order_candidates(
    keys: &[(u32, i64)],
    mut found: HashMap<u32, ReplayFieldsOwned>,
) -> Vec<CandidateRow> {
    let mut out = Vec::with_capacity(keys.len());
    for (id, sort_key) in keys {
        if let Some(replay) = found.remove(id) {
            out.push(CandidateRow {
                id: *id,
                sort_key: *sort_key,
                replay,
            });
        }
    }
    out
}

fn read_chunk(
    rows: &mut duckdb::Rows<'_>,
    cancel: &Cancel,
    limit: usize,
) -> Result<Vec<CandidateRow>, FindGamesError> {
    let mut chunk = Vec::with_capacity(limit);
    while chunk.len() < limit {
        check_cancel(cancel)?;
        let Some(row) = rows.next().map_err(database_error)? else {
            break;
        };
        let replay = ReplayFieldsOwned {
            start_fen: row.get(0).map_err(database_error)?,
            moves: row.get(1).map_err(database_error)?,
            tag_names: row.get(2).map_err(database_error)?,
            tag_values: row.get(3).map_err(database_error)?,
        };
        let id: u32 = row.get(4).map_err(database_error)?;
        let sort_key: i64 = row.get(5).map_err(database_error)?;
        chunk.push(CandidateRow {
            id,
            sort_key,
            replay,
        });
    }
    Ok(chunk)
}

fn collect_workers<T>(
    handles: Vec<std::thread::ScopedJoinHandle<'_, Result<T, FindGamesError>>>,
) -> Result<Vec<T>, FindGamesError> {
    let mut output = Vec::with_capacity(handles.len());
    for handle in handles {
        match handle.join() {
            Ok(result) => output.push(result?),
            Err(_) => {
                return Err(FindGamesError::DatabaseFailed(
                    "condition worker panicked".to_owned(),
                ));
            }
        }
    }
    Ok(output)
}

fn match_slice(
    slice: &[CandidateRow],
    condition: &BoardCondition,
    cancel: &Cancel,
) -> Result<Vec<Option<u32>>, FindGamesError> {
    let mut output = Vec::with_capacity(slice.len());
    for candidate in slice {
        if cancel.is_cancelled() {
            return Err(FindGamesError::Cancelled);
        }
        output.push(match_candidate(candidate, condition)?);
    }
    Ok(output)
}

fn match_candidate(
    candidate: &CandidateRow,
    condition: &BoardCondition,
) -> Result<Option<u32>, FindGamesError> {
    let mut matcher = ConditionMatcher::new(condition);
    let mut matched = None;
    walk_replay_fields(candidate.replay.borrow(), |position, next, ply| {
        if let Some(ply) = matcher.advance(position, next, ply) {
            matched = Some(ply);
            return true;
        }
        matcher.should_prune(position)
    })
    .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    Ok(matched)
}

pub(super) struct PageHit {
    id: u32,
    ply: u32,
}

pub(super) fn process_matches(
    job: &FindGamesJob<'_>,
    state: &mut ScanState,
    chunk: Vec<CandidateRow>,
    matched: Vec<Option<u32>>,
) -> Result<Vec<PageHit>, FindGamesError> {
    let mut hits = Vec::new();
    for (candidate, matched_ply) in chunk.into_iter().zip(matched) {
        let Some(ply) = matched_ply else {
            continue;
        };
        state.total = state.total.saturating_add(1);
        if state.returned >= job.request.limit
            || !after_cursor(
                job.request.after,
                candidate.sort_key,
                candidate.id,
                job.request.order,
            )
        {
            continue;
        }
        state.returned += 1;
        state.next = Some(GameCursor {
            sort_key: candidate.sort_key,
            id: GameId(u64::from(candidate.id)),
        });
        hits.push(PageHit {
            id: candidate.id,
            ply,
        });
    }
    Ok(hits)
}
