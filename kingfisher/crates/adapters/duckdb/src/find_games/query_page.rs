//! Filter-only game pages and counts.

use std::collections::HashMap;

use duckdb::params_from_iter;
use duckdb::types::Value;
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesRequest, FindGamesResult, GameCursor, GameId,
    GameOrder, GameRow, GameSort, SortDirection,
};
use kingfisher_app::run_jobs::Cancel;

use super::fetch_game_ids::sql_values;
use super::read_game_row::{GAME_ROW_COLUMNS, read_game_row};
use super::search_database::SearchDatabase;
use crate::filter_games::build_game_filter;

pub(crate) const HIT_BATCH_SIZE: usize = 256;

pub(crate) fn run_filter_page(
    search: &SearchDatabase,
    request: &FindGamesRequest,
    cancel: &Cancel,
    on_event: &mut dyn FnMut(FindGamesEvent),
) -> Result<FindGamesResult, FindGamesError> {
    check_cancel(cancel)?;
    let keys = query_keys(search, request, cancel, None)?;
    check_cancel(cancel)?;
    let returned = keys.len();
    let next = keys.last().map(|(id, sort_key)| GameCursor {
        sort_key: *sort_key,
        id: GameId(u64::from(*id)),
    });
    let mut rows = fetch_rows(search, &keys, cancel)?;
    let mut hits = Vec::with_capacity(keys.len());
    for (id, _) in &keys {
        let row = rows
            .remove(id)
            .ok_or_else(|| FindGamesError::DatabaseFailed("page game disappeared".to_owned()))?;
        hits.push(row);
    }
    emit_hits(&hits, on_event);
    let total = if request.after.is_none() {
        let count = query_count(search, request, cancel, None)?;
        on_event(FindGamesEvent::Count(count));
        Some(count)
    } else {
        None
    };
    Ok(FindGamesResult {
        total,
        returned,
        next: if returned == request.limit {
            next
        } else {
            None
        },
    })
}

pub(super) fn query_keys(
    search: &SearchDatabase,
    request: &FindGamesRequest,
    cancel: &Cancel,
    extra: Option<&str>,
) -> Result<Vec<(u32, i64)>, FindGamesError> {
    let mut filter = build_game_filter(&request.filter, "", search.fold);
    let mut params = Vec::new();
    let mut clauses = filter.clauses;
    params.append(&mut filter.params);
    clauses.push("id <= ?".to_owned());
    params.push(Value::BigInt(i64::from(search.cutoff)));
    if let Some(extra) = extra {
        clauses.push(extra.to_owned());
    }
    if let Some(cursor) = request.after {
        append_cursor(&mut clauses, &mut params, request.order, cursor);
    }
    let sql = format!(
        "SELECT CAST(id AS BIGINT), {} AS sort_key \
         FROM games WHERE {} {} LIMIT ?;",
        sort_expression(request.order.sort, ""),
        clauses.join(" AND "),
        order_clause(request.order, "")
    );
    params.push(Value::BigInt(request.limit as i64));
    let mut statement = search.connection.prepare(&sql).map_err(database_error)?;
    let mut rows = statement
        .query(params_from_iter(params.iter()))
        .map_err(database_error)?;
    let mut keys = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        check_cancel(cancel)?;
        let id: u32 = row.get(0).map_err(database_error)?;
        let sort_key: i64 = row.get(1).map_err(database_error)?;
        keys.push((id, sort_key));
    }
    Ok(keys)
}

pub(super) fn fetch_rows(
    search: &SearchDatabase,
    keys: &[(u32, i64)],
    cancel: &Cancel,
) -> Result<HashMap<u32, GameRow>, FindGamesError> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let values = sql_values(keys.iter().map(|(id, _)| *id));
    let sql = format!(
        "WITH top(id) AS (VALUES {values}) \
         SELECT games.id, {GAME_ROW_COLUMNS} FROM games \
         WHERE games.id IN (SELECT id FROM top) \
         ORDER BY games.rowid LIMIT {};",
        keys.len()
    );
    let mut statement = search.connection.prepare(&sql).map_err(database_error)?;
    let mut rows = statement.query([]).map_err(database_error)?;
    let mut stored = HashMap::with_capacity(keys.len());
    while let Some(row) = rows.next().map_err(database_error)? {
        check_cancel(cancel)?;
        let id: u32 = row.get(0).map_err(database_error)?;
        let value = read_game_row(row, 1, id, None).map_err(database_error)?;
        stored.insert(id, value);
    }
    Ok(stored)
}

pub(super) fn query_count(
    search: &SearchDatabase,
    request: &FindGamesRequest,
    cancel: &Cancel,
    extra: Option<&str>,
) -> Result<u64, FindGamesError> {
    let mut filter = build_game_filter(&request.filter, "", search.fold);
    let mut params = filter.params;
    filter.clauses.push("id <= ?".to_owned());
    params.push(Value::BigInt(i64::from(search.cutoff)));
    if let Some(extra) = extra {
        filter.clauses.push(extra.to_owned());
    }
    let sql = format!(
        "SELECT COUNT(*) FROM games WHERE {};",
        filter.clauses.join(" AND ")
    );
    check_cancel(cancel)?;
    let count: i64 = search
        .connection
        .query_row(&sql, params_from_iter(params.iter()), |row| row.get(0))
        .map_err(database_error)?;
    Ok(u64::try_from(count).unwrap_or(0))
}

pub(crate) fn emit_hits(rows: &[GameRow], on_event: &mut dyn FnMut(FindGamesEvent)) {
    for chunk in rows.chunks(HIT_BATCH_SIZE) {
        on_event(FindGamesEvent::Hits(chunk.to_vec()));
    }
}

pub(crate) fn emit_pending(pending: &mut Vec<GameRow>, on_event: &mut dyn FnMut(FindGamesEvent)) {
    if !pending.is_empty() {
        on_event(FindGamesEvent::Hits(std::mem::take(pending)));
    }
}

pub(crate) fn sort_expression(sort: GameSort, prefix: &str) -> String {
    match sort {
        GameSort::Id => format!("CAST({prefix}id AS BIGINT)"),
        GameSort::Date => format!("CAST({prefix}date_key AS BIGINT)"),
        GameSort::WhiteElo => format!("CAST(COALESCE({prefix}white_rating, 0) AS BIGINT)"),
        GameSort::BlackElo => format!("CAST(COALESCE({prefix}black_rating, 0) AS BIGINT)"),
        GameSort::AverageElo => format!(
            "CAST(COALESCE({prefix}white_rating, 0) + COALESCE({prefix}black_rating, 0) AS BIGINT)"
        ),
        GameSort::PlyCount => format!("CAST({prefix}ply_count AS BIGINT)"),
    }
}

pub(crate) fn order_clause(order: GameOrder, prefix: &str) -> String {
    format!(
        "ORDER BY {} {}, {prefix}id DESC",
        sort_expression(order.sort, prefix),
        direction_sql(order.direction)
    )
}

pub(crate) fn append_cursor(
    clauses: &mut Vec<String>,
    params: &mut Vec<Value>,
    order: GameOrder,
    cursor: GameCursor,
) {
    let key = sort_expression(order.sort, "");
    let comparison = comparison_sql(order.direction);
    clauses.push(format!("({key} {comparison} ? OR ({key} = ? AND id < ?))"));
    params.push(Value::BigInt(cursor.sort_key));
    params.push(Value::BigInt(cursor.sort_key));
    params.push(Value::BigInt(
        i64::try_from(cursor.id.0).unwrap_or(i64::MAX),
    ));
}

pub(crate) fn after_cursor(
    cursor: Option<GameCursor>,
    sort_key: i64,
    id: u32,
    order: GameOrder,
) -> bool {
    let Some(cursor) = cursor else {
        return true;
    };
    let id = i64::from(id);
    let cursor_id = i64::try_from(cursor.id.0).unwrap_or(i64::MAX);
    match order.direction {
        SortDirection::Ascending => {
            sort_key > cursor.sort_key || (sort_key == cursor.sort_key && id < cursor_id)
        }
        SortDirection::Descending => {
            sort_key < cursor.sort_key || (sort_key == cursor.sort_key && id < cursor_id)
        }
    }
}

pub(crate) fn direction_sql(direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Ascending => "ASC",
        SortDirection::Descending => "DESC",
    }
}

pub(crate) fn comparison_sql(direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Ascending => ">",
        SortDirection::Descending => "<",
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "used directly as a map_err conversion for owned engine errors"
)]
pub(crate) fn database_error(error: duckdb::Error) -> FindGamesError {
    FindGamesError::DatabaseFailed(error.to_string())
}

pub(crate) fn check_cancel(cancel: &Cancel) -> Result<(), FindGamesError> {
    if cancel.is_cancelled() {
        Err(FindGamesError::Cancelled)
    } else {
        Ok(())
    }
}
