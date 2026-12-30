//! Condition search: replay candidates in parallel and stream page hits.

use std::collections::HashMap;

use duckdb::params_from_iter;
use duckdb::types::Value;
use kingfisher_app::filter_games::{BoardCondition, ConditionMatcher};
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesProgress, FindGamesRequest,
    FindGamesResult, GameCursor, GameId, GameRow, GameSort, SortDirection,
};
use kingfisher_app::run_jobs::Cancel;

use super::query_page::{
    HIT_BATCH_SIZE, after_cursor, check_cancel, database_error, direction_sql, emit_pending,
    order_clause, sort_expression,
};
use super::read_game_row::game_row;
use super::search_database::SearchDatabase;
use crate::filter_games::build_game_filter;
use crate::store_game::{
    ReplayFields, STORED_ROW_COLUMNS, StoredRow, read_stored_row, walk_replay_fields,
};

const SCAN_CHUNK: usize = 4_096;
const ID_CHUNK_SPAN: u32 = 65_536;
const SCAN_COLUMNS: &str = "start_fen, moves, tag_names, tag_values";

pub(super) struct SearchQuery {
    pub(super) sql: String,
    pub(super) params: Vec<Value>,
}

pub(super) struct CandidateRow {
    pub(super) id: u32,
    pub(super) sort_key: i64,
    pub(super) start_fen: Option<String>,
    pub(super) moves: Vec<u8>,
    pub(super) tag_names: Vec<u8>,
    pub(super) tag_values: Vec<u8>,
}

pub(super) struct ScanState {
    pub(super) scanned: u64,
    pub(super) total: u64,
    pub(super) returned: usize,
    pub(super) next: Option<GameCursor>,
    pub(super) pending: Vec<GameRow>,
}

pub(crate) fn run_condition(
    search: &SearchDatabase,
    job: &mut FindGamesJob<'_>,
) -> Result<FindGamesResult, FindGamesError> {
    check_cancel(job.cancel)?;
    let mut state = ScanState {
        scanned: 0,
        total: 0,
        returned: 0,
        next: None,
        pending: Vec::new(),
    };
    if job.request.order.sort == GameSort::Id {
        run_id_chunks(search, job, &mut state)?;
    } else {
        let query = candidate_sql(search, job.request);
        scan_query(search, job, &query, &mut state)?;
    }
    (job.on_event)(FindGamesEvent::Count(state.total));
    Ok(FindGamesResult {
        total: state.total,
        returned: state.returned,
        next: if state.returned == job.request.limit {
            state.next
        } else {
            None
        },
    })
}

fn run_id_chunks(
    search: &SearchDatabase,
    job: &mut FindGamesJob<'_>,
    state: &mut ScanState,
) -> Result<(), FindGamesError> {
    let cutoff = search.cutoff;
    if cutoff == 0 {
        return Ok(());
    }
    match job.request.order.direction {
        SortDirection::Ascending => {
            let mut low: u32 = 0;
            loop {
                let high = low.saturating_add(ID_CHUNK_SPAN).min(cutoff);
                let query = id_range_sql(job.request, low, high, SortDirection::Ascending);
                scan_query(search, job, &query, state)?;
                if high >= cutoff {
                    break;
                }
                low = high;
            }
        }
        SortDirection::Descending => {
            let mut upper = cutoff;
            loop {
                let low = upper.saturating_sub(ID_CHUNK_SPAN);
                let query = id_range_sql(job.request, low, upper, SortDirection::Descending);
                scan_query(search, job, &query, state)?;
                if low == 0 {
                    break;
                }
                upper = low;
            }
        }
    }
    Ok(())
}

fn id_range_sql(
    request: &FindGamesRequest,
    low_exclusive: u32,
    upper: u32,
    direction: SortDirection,
) -> SearchQuery {
    let mut filter = build_game_filter(&request.filter, "");
    let mut params = Vec::new();
    let mut clauses = filter.clauses;
    params.append(&mut filter.params);
    clauses.push("id > ?".to_owned());
    params.push(Value::BigInt(i64::from(low_exclusive)));
    clauses.push("id <= ?".to_owned());
    params.push(Value::BigInt(i64::from(upper)));
    let sql = format!(
        "SELECT {SCAN_COLUMNS}, CAST(id AS BIGINT), CAST(id AS BIGINT) AS sort_key \
         FROM games WHERE {} ORDER BY id {};",
        clauses.join(" AND "),
        direction_sql(direction)
    );
    SearchQuery { sql, params }
}

pub(super) fn scan_query(
    search: &SearchDatabase,
    job: &mut FindGamesJob<'_>,
    query: &SearchQuery,
    state: &mut ScanState,
) -> Result<(), FindGamesError> {
    let mut statement = search
        .connection
        .prepare(&query.sql)
        .map_err(database_error)?;
    let mut rows = statement
        .query(params_from_iter(query.params.iter()))
        .map_err(database_error)?;
    loop {
        check_cancel(job.cancel)?;
        let chunk = read_chunk(&mut rows, job.cancel)?;
        if chunk.is_empty() {
            break;
        }
        let matched = match_chunk(
            &chunk,
            job.request
                .condition
                .as_ref()
                .ok_or_else(|| FindGamesError::DatabaseFailed("missing condition".to_owned()))?,
            job.cancel,
        )?;
        state.scanned = state.scanned.saturating_add(chunk.len() as u64);
        let page_hits = process_matches(state, chunk, matched, job)?;
        emit_page_hits(search, job, state, page_hits)?;
        emit_pending(&mut state.pending, job.on_event);
        (job.on_event)(FindGamesEvent::Progress(FindGamesProgress {
            scanned: state.scanned,
            matched: state.total,
        }));
    }
    Ok(())
}

struct PageHit {
    id: u32,
    ply: u32,
}

fn process_matches(
    state: &mut ScanState,
    chunk: Vec<CandidateRow>,
    matched: Vec<Option<u32>>,
    job: &mut FindGamesJob<'_>,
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

fn emit_page_hits(
    search: &SearchDatabase,
    job: &mut FindGamesJob<'_>,
    state: &mut ScanState,
    hits: Vec<PageHit>,
) -> Result<(), FindGamesError> {
    if hits.is_empty() {
        return Ok(());
    }
    let mut stored = fetch_hit_rows(search, &hits, job.cancel)?;
    for hit in hits {
        let row = stored
            .remove(&hit.id)
            .ok_or_else(|| FindGamesError::DatabaseFailed("matched game disappeared".to_owned()))?;
        state.pending.push(game_row(hit.id, row, Some(hit.ply)));
        if state.pending.len() >= HIT_BATCH_SIZE {
            emit_pending(&mut state.pending, job.on_event);
        }
    }
    Ok(())
}

fn fetch_hit_rows(
    search: &SearchDatabase,
    hits: &[PageHit],
    cancel: &Cancel,
) -> Result<HashMap<u32, StoredRow>, FindGamesError> {
    let placeholders = std::iter::repeat_n("?", hits.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!("SELECT id, {STORED_ROW_COLUMNS} FROM games WHERE id IN ({placeholders});");
    let params: Vec<Value> = hits.iter().map(|hit| Value::UInt(hit.id)).collect();
    let mut statement = search.connection.prepare(&sql).map_err(database_error)?;
    let mut rows = statement
        .query(params_from_iter(params.iter()))
        .map_err(database_error)?;
    let mut stored = HashMap::with_capacity(hits.len());
    while let Some(row) = rows.next().map_err(database_error)? {
        check_cancel(cancel)?;
        let id: u32 = row.get(0).map_err(database_error)?;
        stored.insert(id, read_stored_row(row, 1).map_err(database_error)?);
    }
    Ok(stored)
}

fn candidate_sql(search: &SearchDatabase, request: &FindGamesRequest) -> SearchQuery {
    let mut filter = build_game_filter(&request.filter, "");
    let mut params = Vec::new();
    let mut clauses = filter.clauses;
    params.append(&mut filter.params);
    clauses.push("id <= ?".to_owned());
    params.push(Value::BigInt(i64::from(search.cutoff)));
    let sql = format!(
        "SELECT {SCAN_COLUMNS}, CAST(id AS BIGINT), {} AS sort_key \
         FROM games WHERE {} {};",
        sort_expression(request.order.sort, ""),
        clauses.join(" AND "),
        order_clause(request.order, "")
    );
    SearchQuery { sql, params }
}

fn read_chunk(
    rows: &mut duckdb::Rows<'_>,
    cancel: &Cancel,
) -> Result<Vec<CandidateRow>, FindGamesError> {
    let mut chunk = Vec::with_capacity(SCAN_CHUNK);
    while chunk.len() < SCAN_CHUNK {
        check_cancel(cancel)?;
        let Some(row) = rows.next().map_err(database_error)? else {
            break;
        };
        let start_fen: Option<String> = row.get(0).map_err(database_error)?;
        let moves: Vec<u8> = row.get(1).map_err(database_error)?;
        let tag_names: Vec<u8> = row.get(2).map_err(database_error)?;
        let tag_values: Vec<u8> = row.get(3).map_err(database_error)?;
        let id: u32 = row.get(4).map_err(database_error)?;
        let sort_key: i64 = row.get(5).map_err(database_error)?;
        chunk.push(CandidateRow {
            id,
            sort_key,
            start_fen,
            moves,
            tag_names,
            tag_values,
        });
    }
    Ok(chunk)
}

pub(super) fn match_chunk(
    chunk: &[CandidateRow],
    condition: &BoardCondition,
    cancel: &Cancel,
) -> Result<Vec<Option<u32>>, FindGamesError> {
    let workers = std::thread::available_parallelism().map_or(1, |value| value.get().min(8));
    if workers <= 1 || chunk.len() < 32 {
        return match_slice(chunk, condition, cancel);
    }
    let part = chunk.len().div_ceil(workers);
    let results = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for slice in chunk.chunks(part) {
            handles.push(scope.spawn(|| {
                let child = cancel.child();
                match_slice(slice, condition, &child)
            }));
        }
        let mut output = Vec::new();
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
    })?;
    let mut combined = Vec::new();
    for part in results {
        combined.extend(part);
    }
    Ok(combined)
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
    walk_replay_fields(
        ReplayFields {
            start_fen: candidate.start_fen.as_deref(),
            moves: &candidate.moves,
            tag_names: &candidate.tag_names,
            tag_values: &candidate.tag_values,
        },
        |position, next, ply| {
            if let Some(ply) = matcher.advance(position, next, ply) {
                matched = Some(ply);
                return true;
            }
            matcher.should_prune(position)
        },
    )
    .map_err(|error| FindGamesError::DatabaseFailed(error.to_string()))?;
    Ok(matched)
}
