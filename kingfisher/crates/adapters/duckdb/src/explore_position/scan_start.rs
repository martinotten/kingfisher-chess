//! Standard-start position exploration and its replay scan.

use duckdb::params_from_iter;
use duckdb::types::Value;
use kingfisher_app::explore_position::{ExplorePositionError, ExplorePositionRequest};
use kingfisher_app::filter_games::FoldMode;
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::Outcome;
use shakmaty::{Chess, Move};

use super::collect_stats::{Accumulator, GameOutcome};
use super::run_explore::{and_prefix, map_error};
use super::search_database::{SearchDatabase, open_error};
use crate::filter_games::build_game_filter;
use crate::store_game::{NO_MOVE_BYTE, ordered_legal_moves};

#[derive(Clone, Copy)]
pub(super) struct IdRange {
    pub(super) low_exclusive: Option<u32>,
    pub(super) upper: u32,
}

pub(super) struct StartScan<'a> {
    pub(super) request: &'a ExplorePositionRequest,
    pub(super) cancel: &'a Cancel,
    pub(super) fold: FoldMode,
}

impl StartScan<'_> {
    pub(super) fn scan_range(
        &self,
        connection: &duckdb::Connection,
        range: IdRange,
        accumulator: &mut Accumulator,
    ) -> Result<(), ExplorePositionError> {
        let legal = ordered_legal_moves(&Chess::new());
        let filter = build_game_filter(&self.request.filter, "", self.fold);
        let mut params = filter.params;
        let mut clauses = filter.clauses;
        clauses.push("id <= ?".to_owned());
        params.push(Value::BigInt(i64::from(range.upper)));
        if let Some(low) = range.low_exclusive {
            clauses.push("id > ?".to_owned());
            params.push(Value::BigInt(i64::from(low)));
        }
        clauses.push("start_fen IS NULL".to_owned());
        let sql = format!(
            "SELECT moves, result, white_rating, black_rating, date_key FROM games \
             WHERE {};",
            clauses.join(" AND ")
        );
        let mut statement = connection.prepare(&sql).map_err(map_error)?;
        let mut rows = statement
            .query(params_from_iter(params.iter()))
            .map_err(map_error)?;
        while let Some(row) = rows.next().map_err(map_error)? {
            if self.cancel.is_cancelled() {
                return Err(ExplorePositionError::Cancelled);
            }
            let outcome = read_start_outcome(row, &legal)?;
            accumulator.record(&outcome);
        }
        Ok(())
    }
}

pub(super) fn run_start_standard(
    search: &SearchDatabase,
    request: &ExplorePositionRequest,
    cancel: &Cancel,
    accumulator: &mut Accumulator,
) -> Result<(), ExplorePositionError> {
    let cutoff = search.cutoff;
    let workers = std::thread::available_parallelism().map_or(1, |value| value.get().min(8));
    if search.indexed_through() == cutoff {
        scan_start_indexed(search, request, cancel, accumulator)?;
    } else if use_parallel_start(workers, cutoff) {
        let merged = scan_start_parallel(search, request, cancel, workers)?;
        accumulator.merge(merged);
    } else {
        StartScan {
            request,
            cancel,
            fold: search.fold,
        }
        .scan_range(
            &search.connection,
            IdRange {
                low_exclusive: None,
                upper: cutoff,
            },
            accumulator,
        )?;
    }
    Ok(())
}

/// Whether an unindexed start-position scan should split across worker connections.
pub(super) fn use_parallel_start(workers: usize, cutoff: u32) -> bool {
    workers > 1 && cutoff >= 256
}

fn scan_start_indexed(
    search: &SearchDatabase,
    request: &ExplorePositionRequest,
    cancel: &Cancel,
    accumulator: &mut Accumulator,
) -> Result<(), ExplorePositionError> {
    let legal = ordered_legal_moves(&Chess::new());
    let filter = build_game_filter(&request.filter, "games.", search.fold);
    let mut params = vec![
        Value::UInt(crate::store_game::position_hash(&Chess::new())),
        Value::BigInt(i64::from(search.cutoff)),
    ];
    params.extend(filter.params);
    let sql = format!(
        "SELECT positions.next_move, games.result, games.white_rating, \
         games.black_rating, games.date_key FROM positions \
         JOIN games ON games.id = positions.game_id \
         WHERE positions.hash = ? AND positions.game_id <= ? \
         AND games.start_fen IS NULL {}{};",
        and_prefix(&filter.clauses),
        filter.clauses.join(" AND ")
    );
    let mut statement = search.connection.prepare(&sql).map_err(map_error)?;
    let mut rows = statement
        .query(params_from_iter(params.iter()))
        .map_err(map_error)?;
    while let Some(row) = rows.next().map_err(map_error)? {
        if cancel.is_cancelled() {
            return Err(ExplorePositionError::Cancelled);
        }
        let outcome = read_index_start_outcome(row, &legal)?;
        accumulator.record(&outcome);
    }
    Ok(())
}

fn scan_start_parallel(
    search: &SearchDatabase,
    request: &ExplorePositionRequest,
    cancel: &Cancel,
    workers: usize,
) -> Result<Accumulator, ExplorePositionError> {
    let cutoff = search.cutoff;
    let fold = search.fold;
    let workers = u32::try_from(workers).unwrap_or(1);
    let step = cutoff.div_ceil(workers);
    let database = search.database();
    let path = database.path().to_path_buf();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for part in 0..workers {
            let database = database.clone();
            let path = path.clone();
            let cancel = cancel.clone();
            handles.push(scope.spawn(move || {
                let connection = database.connection().map_err(open_error(&path))?;
                let low = part.saturating_mul(step);
                let high = low.saturating_add(step).min(cutoff);
                let mut local = Accumulator::default();
                StartScan {
                    request,
                    cancel: &cancel,
                    fold,
                }
                .scan_range(
                    &connection,
                    IdRange {
                        low_exclusive: Some(low),
                        upper: high,
                    },
                    &mut local,
                )?;
                Ok(local)
            }));
        }
        let mut total = Accumulator::default();
        for handle in handles {
            let result = handle.join().map_err(|_| {
                ExplorePositionError::DatabaseFailed("start position worker panicked".to_owned())
            })??;
            total.merge(result);
        }
        Ok(total)
    })
}

fn read_start_outcome(
    row: &duckdb::Row<'_>,
    legal: &[Move],
) -> Result<GameOutcome, ExplorePositionError> {
    let moves: Vec<u8> = row.get(0).map_err(map_error)?;
    let next_move = moves
        .first()
        .filter(|byte| **byte != NO_MOVE_BYTE)
        .and_then(|byte| legal.get(*byte as usize).copied());
    read_start_result(row, next_move)
}

fn read_index_start_outcome(
    row: &duckdb::Row<'_>,
    legal: &[Move],
) -> Result<GameOutcome, ExplorePositionError> {
    let next_move: Option<u8> = row.get(0).map_err(map_error)?;
    let next_move = next_move.and_then(|byte| legal.get(byte as usize).copied());
    read_start_result(row, next_move)
}

fn read_start_result(
    row: &duckdb::Row<'_>,
    next_move: Option<Move>,
) -> Result<GameOutcome, ExplorePositionError> {
    let result_token: String = row.get(1).map_err(map_error)?;
    let white_rating: Option<i32> = row.get(2).map_err(map_error)?;
    let black_rating: Option<i32> = row.get(3).map_err(map_error)?;
    let date_key: i32 = row.get(4).map_err(map_error)?;
    Ok(GameOutcome {
        result: Outcome::from_token(result_token.trim()).unwrap_or(Outcome::Unknown),
        white_rating,
        black_rating,
        date_key,
        next_move,
    })
}
