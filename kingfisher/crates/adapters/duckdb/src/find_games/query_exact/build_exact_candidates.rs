//! Builds the index-plus-tail candidate query for exact positions.

use duckdb::types::Value;
use kingfisher_app::find_games::{FindGamesRequest, GameCursor};

use super::super::query_page::{comparison_sql, direction_sql, sort_expression};
use super::super::read_game_row::GAME_ROW_COLUMNS;
use super::{CandidateQuery, ExactContext};
use crate::filter_games::build_game_filter;

impl ExactContext<'_> {
    pub(super) fn candidate_sql(
        &self,
        request: &FindGamesRequest,
        nonstandard_only: bool,
        cursor: Option<GameCursor>,
    ) -> CandidateQuery {
        let filter = build_game_filter(&request.filter, "games.", self.search.fold);
        let prefixed = prefixed_columns();
        let sort = sort_expression(request.order.sort, "games.");
        let extra = if nonstandard_only {
            " AND games.start_fen IS NOT NULL"
        } else {
            ""
        };
        let filter_sql = prefix_clauses(&filter.clauses);
        let parts = BranchParts {
            prefixed: &prefixed,
            sort: &sort,
            filter_sql: &filter_sql,
            extra,
        };
        let boundary = self.search.indexed_through();
        let mut params = vec![
            Value::UInt(crate::store_game::position_hash(self.target)),
            Value::BigInt(i64::from(boundary)),
        ];
        params.extend(filter.params.clone());
        let mut sql = index_branch(&parts);
        if boundary < self.search.cutoff {
            append_tail(&mut sql, &parts);
            params.push(Value::BigInt(i64::from(boundary)));
            params.push(Value::BigInt(i64::from(self.search.cutoff)));
            params.extend(filter.params);
        }
        append_cursor(sql, request, cursor, &mut params)
    }
}

fn prefixed_columns() -> String {
    GAME_ROW_COLUMNS
        .split(", ")
        .map(|column| format!("games.{column}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn prefix_clauses(clauses: &[String]) -> String {
    if clauses.is_empty() {
        String::new()
    } else {
        format!(" AND {}", clauses.join(" AND "))
    }
}

struct BranchParts<'a> {
    prefixed: &'a str,
    sort: &'a str,
    filter_sql: &'a str,
    extra: &'a str,
}

fn index_branch(parts: &BranchParts<'_>) -> String {
    let BranchParts {
        prefixed,
        sort,
        filter_sql,
        extra,
    } = parts;
    format!(
        "SELECT positions.game_id AS id, {sort} AS sort_key, {prefixed}, \
         games.start_fen, games.moves, games.tag_names, games.tag_values \
         FROM positions JOIN games ON games.id = positions.game_id \
         WHERE positions.hash = ? AND positions.game_id <= ?{filter_sql}{extra}"
    )
}

fn append_tail(sql: &mut String, parts: &BranchParts<'_>) {
    let BranchParts {
        prefixed,
        sort,
        filter_sql,
        extra,
    } = parts;
    sql.push_str(&format!(
        " UNION ALL SELECT games.id AS id, {sort} AS sort_key, {prefixed}, \
         games.start_fen, games.moves, games.tag_names, games.tag_values \
         FROM games WHERE games.id > ? AND games.id <= ?{filter_sql}{extra}"
    ));
}

fn append_cursor(
    mut sql: String,
    request: &FindGamesRequest,
    cursor: Option<GameCursor>,
    params: &mut Vec<Value>,
) -> CandidateQuery {
    let mut outer = format!("SELECT * FROM ({sql}) candidates");
    if let Some(cursor) = cursor {
        let comparison = comparison_sql(request.order.direction);
        outer.push_str(&format!(
            " WHERE (sort_key {comparison} ? OR (sort_key = ? AND id < ?))"
        ));
        params.push(Value::BigInt(cursor.sort_key));
        params.push(Value::BigInt(cursor.sort_key));
        params.push(Value::BigInt(
            i64::try_from(cursor.id.0).unwrap_or(i64::MAX),
        ));
    }
    outer.push_str(&format!(
        " ORDER BY sort_key {}, id DESC;",
        direction_sql(request.order.direction)
    ));
    sql = outer;
    (sql, std::mem::take(params))
}
