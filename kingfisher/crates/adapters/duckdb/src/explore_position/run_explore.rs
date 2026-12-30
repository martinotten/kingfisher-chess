//! Runs the position explorer against the index and games table.

use std::collections::HashSet;

use duckdb::params_from_iter;
use duckdb::types::Value;
use kingfisher_app::explore_position::{
    ExplorePositionError, ExplorePositionJob, ExplorePositionRequest, PositionStats,
};
use kingfisher_app::filter_games::FoldMode;
use kingfisher_app::run_jobs::Cancel;
use shakmaty::Chess;

use super::check_games::{CandidateGame, confirm_chunk};
use super::collect_stats::Accumulator;
use super::search_database::{SearchDatabase, open_search};
use crate::filter_games::build_game_filter;
use crate::store_game::{CANDIDATE_ROW_COLUMNS, read_candidate_row};

const CONFIRM_CHUNK: usize = 512;

pub(crate) fn run_explore(
    job: &ExplorePositionJob<'_>,
) -> Result<PositionStats, ExplorePositionError> {
    if job.cancel.is_cancelled() {
        return Err(ExplorePositionError::Cancelled);
    }
    let search = open_search(&job.request.database)?;
    crate::filter_games::interruptible(
        &search.connection,
        job.cancel,
        || {
            let mut accumulator = Accumulator::default();
            if job.request.position == Chess::new() {
                run_start(&search, job.request, job.cancel, &mut accumulator)?;
            } else {
                run_indexed(&search, job.request, job.cancel, &mut accumulator)?;
            }
            Ok(accumulator.finish(&job.request.position))
        },
        || ExplorePositionError::Cancelled,
    )
}

fn run_indexed(
    search: &SearchDatabase,
    request: &ExplorePositionRequest,
    cancel: &Cancel,
    accumulator: &mut Accumulator,
) -> Result<(), ExplorePositionError> {
    let mut confirm = ConfirmState {
        target: &request.position,
        cancel,
        seen: HashSet::new(),
        accumulator,
    };
    let boundary = search.indexed_through();
    let (sql, params) = index_sql(request, boundary, search.fold);
    confirm.run_query(search, &sql, &params)?;
    if boundary < search.cutoff {
        let (sql, params) = behind_sql(search, request, boundary);
        confirm.run_query(search, &sql, &params)?;
    }
    Ok(())
}

fn index_sql(
    request: &ExplorePositionRequest,
    boundary: u32,
    fold: FoldMode,
) -> (String, Vec<Value>) {
    let filter = build_game_filter(&request.filter, "", fold);
    let mut params = vec![
        Value::UInt(crate::store_game::position_hash(&request.position)),
        Value::BigInt(i64::from(boundary)),
    ];
    params.extend(filter.params);
    let sql = format!(
        "SELECT positions.game_id, {CANDIDATE_ROW_COLUMNS} \
         FROM positions JOIN games ON games.id = positions.game_id \
         WHERE positions.hash = ? AND positions.game_id <= ? {}{} \
         ORDER BY positions.game_id;",
        and_prefix(&filter.clauses),
        filter.clauses.join(" AND ")
    );
    (sql, params)
}

fn behind_sql(
    search: &SearchDatabase,
    request: &ExplorePositionRequest,
    boundary: u32,
) -> (String, Vec<Value>) {
    let filter = build_game_filter(&request.filter, "", search.fold);
    let mut params = vec![
        Value::BigInt(i64::from(boundary)),
        Value::BigInt(i64::from(search.cutoff)),
    ];
    params.extend(filter.params);
    let sql = format!(
        "SELECT id, {CANDIDATE_ROW_COLUMNS} FROM games \
         WHERE id > ? AND id <= ? {}{} ORDER BY id;",
        and_prefix(&filter.clauses),
        filter.clauses.join(" AND ")
    );
    (sql, params)
}

pub(crate) fn and_prefix(clauses: &[String]) -> &'static str {
    if clauses.is_empty() { "" } else { "AND " }
}

pub(super) struct ConfirmState<'a> {
    pub(super) target: &'a Chess,
    pub(super) cancel: &'a Cancel,
    pub(super) seen: HashSet<u32>,
    pub(super) accumulator: &'a mut Accumulator,
}

impl ConfirmState<'_> {
    pub(super) fn run_query(
        &mut self,
        search: &SearchDatabase,
        sql: &str,
        params: &[Value],
    ) -> Result<(), ExplorePositionError> {
        let mut statement = search.connection.prepare(sql).map_err(map_error)?;
        let mut rows = statement
            .query(params_from_iter(params.iter()))
            .map_err(map_error)?;
        let mut chunk = Vec::with_capacity(CONFIRM_CHUNK);
        while let Some(row) = rows.next().map_err(map_error)? {
            if self.cancel.is_cancelled() {
                return Err(ExplorePositionError::Cancelled);
            }
            let id: u32 = row.get(0).map_err(map_error)?;
            let stored = read_candidate_row(row, 1).map_err(map_error)?;
            chunk.push(CandidateGame { id, stored });
            if chunk.len() == CONFIRM_CHUNK {
                self.flush(&mut chunk)?;
            }
        }
        self.flush(&mut chunk)
    }

    fn flush(&mut self, chunk: &mut Vec<CandidateGame>) -> Result<(), ExplorePositionError> {
        if chunk.is_empty() {
            return Ok(());
        }
        let results = confirm_chunk(chunk, self.target, self.cancel)?;
        for (candidate, outcome) in chunk.iter().zip(results) {
            if self.seen.insert(candidate.id)
                && let Some(outcome) = outcome
            {
                self.accumulator.record(&outcome);
            }
        }
        chunk.clear();
        Ok(())
    }
}

fn run_start(
    search: &SearchDatabase,
    request: &ExplorePositionRequest,
    cancel: &Cancel,
    accumulator: &mut Accumulator,
) -> Result<(), ExplorePositionError> {
    super::scan_start::run_start_standard(search, request, cancel, accumulator)?;
    run_start_nonstandard(search, request, cancel, accumulator)
}

fn run_start_nonstandard(
    search: &SearchDatabase,
    request: &ExplorePositionRequest,
    cancel: &Cancel,
    accumulator: &mut Accumulator,
) -> Result<(), ExplorePositionError> {
    let mut confirm = ConfirmState {
        target: &Chess::new(),
        cancel,
        seen: HashSet::new(),
        accumulator,
    };
    let filter = build_game_filter(&request.filter, "", search.fold);
    let mut params = vec![
        Value::UInt(crate::store_game::position_hash(&Chess::new())),
        Value::BigInt(i64::from(search.indexed_through())),
    ];
    params.extend(filter.params);
    let sql = format!(
        "SELECT positions.game_id, {CANDIDATE_ROW_COLUMNS} \
         FROM positions JOIN games ON games.id = positions.game_id \
         WHERE positions.hash = ? AND positions.game_id <= ? AND games.start_fen IS NOT NULL \
         {}{} ORDER BY positions.game_id;",
        and_prefix(&filter.clauses),
        filter.clauses.join(" AND ")
    );
    confirm.run_query(search, &sql, &params)?;
    if search.indexed_through() < search.cutoff {
        let filter = build_game_filter(&request.filter, "", search.fold);
        let mut params = vec![
            Value::BigInt(i64::from(search.indexed_through())),
            Value::BigInt(i64::from(search.cutoff)),
        ];
        params.extend(filter.params);
        let sql = format!(
            "SELECT id, {CANDIDATE_ROW_COLUMNS} FROM games \
             WHERE id > ? AND id <= ? AND start_fen IS NOT NULL {}{} ORDER BY id;",
            and_prefix(&filter.clauses),
            filter.clauses.join(" AND ")
        );
        confirm.run_query(search, &sql, &params)?;
    }
    Ok(())
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "used directly as a map_err conversion for owned engine errors"
)]
pub(super) fn map_error(error: duckdb::Error) -> ExplorePositionError {
    ExplorePositionError::DatabaseFailed(error.to_string())
}
