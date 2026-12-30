//! Exact search for positions other than the standard start.

use std::collections::HashMap;

use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesProgress, FindGamesRequest,
    FindGamesResult, GameCursor, GameRow,
};

use super::super::fetch_game_ids::sql_values;
use super::super::query_page::{check_cancel, database_error, emit_pending};
use super::super::read_candidate_keys::{grow_key_batch, initial_key_batch, key_cursor, read_keys};
use super::super::read_game_row::{GAME_ROW_COLUMNS, read_game_row};
use super::super::replay_fields::ReplayFieldsOwned;
use super::{ExactContext, GeneralState};

const FETCH_CHUNK: usize = 256;

pub(super) fn run(
    context: &ExactContext<'_>,
    job: &mut FindGamesJob<'_>,
) -> Result<FindGamesResult, FindGamesError> {
    check_cancel(job.cancel)?;
    let count_total = job.request.after.is_none();
    let mut state = GeneralState {
        returned: 0,
        next: None,
        limit: job.request.limit,
        scanned: 0,
        matched: 0,
        pending: Vec::new(),
    };
    collect_page(context, job, &mut state)?;
    emit_pending(&mut state.pending, job.on_event);
    let returned = state.returned;
    if returned >= state.limit {
        if !count_total {
            return Ok(result(None, returned, state.next));
        }
        let total = context.count_all_matches(job)?;
        (job.on_event)(FindGamesEvent::Count(total));
        return Ok(result(Some(total), returned, state.next));
    }
    let total = if count_total {
        (job.on_event)(FindGamesEvent::Count(state.matched));
        Some(state.matched)
    } else {
        None
    };
    Ok(result(total, returned, None))
}

fn collect_page(
    context: &ExactContext<'_>,
    job: &mut FindGamesJob<'_>,
    state: &mut GeneralState,
) -> Result<(), FindGamesError> {
    let mut cursor = job.request.after;
    let mut batch = initial_key_batch(job.request.limit);
    loop {
        check_cancel(job.cancel)?;
        let keys = context.fetch_key_page(
            job.request,
            KeyPage {
                cursor,
                limit: batch,
            },
            job.cancel,
        )?;
        if keys.is_empty() {
            return Ok(());
        }
        let exhausted = keys.len() < batch;
        context.scan_key_batch(job, &keys, state)?;
        if state.returned >= state.limit || exhausted {
            return Ok(());
        }
        if let Some((id, sort_key)) = keys.last() {
            cursor = Some(key_cursor(*id, *sort_key));
        }
        batch = grow_key_batch(batch);
    }
}

fn result(total: Option<u64>, returned: usize, next: Option<GameCursor>) -> FindGamesResult {
    FindGamesResult {
        total,
        returned,
        next,
    }
}

#[derive(Clone, Copy)]
struct KeyPage {
    cursor: Option<GameCursor>,
    limit: usize,
}

struct ExactCandidate {
    id: u32,
    sort_key: i64,
    replay: ReplayFieldsOwned,
    row: GameRow,
}

impl ExactContext<'_> {
    fn fetch_key_page(
        &self,
        request: &FindGamesRequest,
        page: KeyPage,
        cancel: &kingfisher_app::run_jobs::Cancel,
    ) -> Result<Vec<(u32, i64)>, FindGamesError> {
        let (sql, params) = self.candidate_key_sql(request, page.cursor, page.limit);
        read_keys(&self.search.connection, &sql, &params, cancel)
    }

    fn scan_key_batch(
        &self,
        job: &mut FindGamesJob<'_>,
        keys: &[(u32, i64)],
        state: &mut GeneralState,
    ) -> Result<(), FindGamesError> {
        let mut offset = 0;
        let mut first = true;
        while offset < keys.len() && state.returned < state.limit {
            let chunk_size = if first {
                const INITIAL_FETCH_CHUNK: usize = 1;
                INITIAL_FETCH_CHUNK.min(keys.len())
            } else {
                FETCH_CHUNK
            };
            first = false;
            let chunk: Vec<(u32, i64)> =
                keys.iter().copied().skip(offset).take(chunk_size).collect();
            offset = offset.saturating_add(chunk.len());
            let candidates = self.fetch_candidates(&chunk, job.cancel)?;
            let full = self.scan_candidates(job, candidates, state)?;
            emit_pending(&mut state.pending, job.on_event);
            if full {
                return Ok(());
            }
            (job.on_event)(FindGamesEvent::Progress(FindGamesProgress {
                scanned: state.scanned,
                matched: state.matched,
            }));
        }
        Ok(())
    }

    fn fetch_candidates(
        &self,
        keys: &[(u32, i64)],
        cancel: &kingfisher_app::run_jobs::Cancel,
    ) -> Result<Vec<ExactCandidate>, FindGamesError> {
        let values = sql_values(keys.iter().map(|(id, _)| *id));
        let sql = format!(
            "WITH top(id) AS (VALUES {values}) \
             SELECT games.id, games.start_fen, games.moves, games.tag_names, games.tag_values, \
             {GAME_ROW_COLUMNS} FROM games WHERE games.id IN (SELECT id FROM top) \
             ORDER BY games.rowid LIMIT {};",
            keys.len()
        );
        let mut statement = self
            .search
            .connection
            .prepare(&sql)
            .map_err(database_error)?;
        let mut rows = statement.query([]).map_err(database_error)?;
        let mut found = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().map_err(database_error)? {
            check_cancel(cancel)?;
            let id: u32 = row.get(0).map_err(database_error)?;
            let replay = ReplayFieldsOwned::read(row, 1).map_err(database_error)?;
            let display = read_game_row(row, 5, id, None).map_err(database_error)?;
            found.insert(id, (replay, display));
        }
        let mut ordered = Vec::with_capacity(keys.len());
        for (id, sort_key) in keys {
            if let Some((replay, row)) = found.remove(id) {
                ordered.push(ExactCandidate {
                    id: *id,
                    sort_key: *sort_key,
                    replay,
                    row,
                });
            }
        }
        Ok(ordered)
    }

    fn scan_candidates(
        &self,
        job: &FindGamesJob<'_>,
        candidates: Vec<ExactCandidate>,
        state: &mut GeneralState,
    ) -> Result<bool, FindGamesError> {
        for candidate in candidates {
            check_cancel(job.cancel)?;
            state.scanned = state.scanned.saturating_add(1);
            let Some(ply) = self.confirm_replay(&candidate.replay)? else {
                continue;
            };
            state.matched = state.matched.saturating_add(1);
            let mut row = candidate.row;
            row.matched_ply = Some(ply);
            state.pending.push(row);
            state.returned = state.returned.saturating_add(1);
            state.next = Some(key_cursor(candidate.id, candidate.sort_key));
            if state.returned >= state.limit {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
