//! Builds the index-plus-tail candidate query for exact positions.

use duckdb::types::Value;
use kingfisher_app::find_games::{FindGamesRequest, GameCursor, GameSort};

use super::super::query_page::{comparison_sql, direction_sql, sort_expression};
use super::super::read_game_row::GAME_ROW_COLUMNS;
use super::{CandidateQuery, ExactContext};
use crate::filter_games::build_game_filter;

impl ExactContext<'_> {
    pub(super) fn candidate_sql(
        &self,
        request: &FindGamesRequest,
        cursor: Option<GameCursor>,
    ) -> CandidateQuery {
        let filter = build_game_filter(&request.filter, "games.", self.search.fold);
        let prefixed = prefixed_columns();
        let sort = sort_expression(request.order.sort, "games.");
        let extra = " AND games.start_fen IS NOT NULL";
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

impl ExactContext<'_> {
    pub(super) fn candidate_key_sql(
        &self,
        request: &FindGamesRequest,
        cursor: Option<GameCursor>,
        limit: usize,
    ) -> CandidateQuery {
        let filter = build_game_filter(&request.filter, "games.", self.search.fold);
        let context = KeyContext {
            request,
            cursor,
            filter: &filter,
            filter_sql: prefix_clauses(&filter.clauses),
            sort: sort_expression(request.order.sort, "games."),
            boundary: self.search.indexed_through(),
            cutoff: self.search.cutoff,
            hash: crate::store_game::position_hash(self.target),
        };
        context.build(limit)
    }

    pub(super) fn candidate_count_sql(
        &self,
        request: &FindGamesRequest,
        low: u32,
        high: u32,
    ) -> CandidateQuery {
        let filter = build_game_filter(&request.filter, "games.", self.search.fold);
        let filter_sql = prefix_clauses(&filter.clauses);
        let boundary = self.search.indexed_through();
        let mut sql = String::new();
        let mut params = Vec::new();
        if low < boundary {
            let upper = high.min(boundary);
            sql.push_str(
                "SELECT games.start_fen, games.moves, games.tag_names, games.tag_values \
                 FROM positions JOIN games ON games.id = positions.game_id \
                 WHERE positions.hash = ? AND positions.game_id > ? \
                 AND positions.game_id <= ?",
            );
            sql.push_str(&filter_sql);
            params.push(Value::UInt(crate::store_game::position_hash(self.target)));
            params.push(Value::BigInt(i64::from(low)));
            params.push(Value::BigInt(i64::from(upper)));
            params.extend(filter.params.clone());
            if high > boundary {
                sql.push_str(" UNION ALL ");
                append_tail_count(&mut sql, &filter_sql);
                params.push(Value::BigInt(i64::from(boundary)));
                params.push(Value::BigInt(i64::from(high)));
                params.extend(filter.params);
            }
        } else {
            append_tail_count(&mut sql, &filter_sql);
            params.push(Value::BigInt(i64::from(low)));
            params.push(Value::BigInt(i64::from(high)));
            params.extend(filter.params);
        }
        (sql, params)
    }
}

struct KeyContext<'a> {
    request: &'a FindGamesRequest,
    cursor: Option<GameCursor>,
    filter: &'a crate::filter_games::FilterSql,
    filter_sql: String,
    sort: String,
    boundary: u32,
    cutoff: u32,
    hash: u32,
}

impl KeyContext<'_> {
    fn plain_id(&self) -> bool {
        self.boundary == self.cutoff
            && self.request.order.sort == GameSort::Id
            && self.filter.clauses.is_empty()
    }

    fn build(&self, limit: usize) -> CandidateQuery {
        let mut params = vec![
            Value::UInt(self.hash),
            Value::BigInt(i64::from(self.boundary)),
        ];
        let plain_id = self.plain_id();
        let mut source = if plain_id {
            plain_id_source()
        } else {
            params.extend(self.filter.params.clone());
            self.index_source()
        };
        let branch = CursorBranch {
            request: self.request,
            cursor: self.cursor,
            sort_expression: if plain_id {
                "CAST(positions.game_id AS BIGINT)"
            } else {
                &self.sort
            },
            id_expression: "positions.game_id",
        };
        append_branch_cursor(&mut source, &mut params, branch);
        if !plain_id && self.boundary < self.cutoff {
            self.append_tail(&mut source, &mut params);
        }
        let mut outer = format!(
            "SELECT id, sort_key FROM ({source}) candidates ORDER BY sort_key {}, id DESC ",
            direction_sql(self.request.order.direction)
        );
        append_limit(&mut outer, limit);
        (outer, params)
    }

    fn index_source(&self) -> String {
        format!(
            "SELECT positions.game_id AS id, {} AS sort_key \
             FROM positions JOIN games ON games.id = positions.game_id \
             WHERE positions.hash = ? AND positions.game_id <= ?{}",
            self.sort, self.filter_sql
        )
    }

    fn append_tail(&self, source: &mut String, params: &mut Vec<Value>) {
        let mut tail = format!(
            "SELECT games.id AS id, {} AS sort_key \
             FROM games WHERE games.id > ? AND games.id <= ?{}",
            self.sort, self.filter_sql
        );
        params.push(Value::BigInt(i64::from(self.boundary)));
        params.push(Value::BigInt(i64::from(self.cutoff)));
        params.extend(self.filter.params.clone());
        let branch = CursorBranch {
            request: self.request,
            cursor: self.cursor,
            sort_expression: &self.sort,
            id_expression: "games.id",
        };
        append_branch_cursor(&mut tail, params, branch);
        source.push_str(" UNION ALL ");
        source.push_str(&tail);
    }
}

fn plain_id_source() -> String {
    "SELECT positions.game_id AS id, CAST(positions.game_id AS BIGINT) AS sort_key \
     FROM positions WHERE positions.hash = ? AND positions.game_id <= ?"
        .to_owned()
}

fn append_limit(sql: &mut String, limit: usize) {
    let value = i64::try_from(limit).unwrap_or(-1);
    sql.push_str(&format!("LIMIT {value};"));
}

#[derive(Clone, Copy)]
struct CursorBranch<'a> {
    request: &'a FindGamesRequest,
    cursor: Option<GameCursor>,
    sort_expression: &'a str,
    id_expression: &'a str,
}

fn append_branch_cursor(sql: &mut String, params: &mut Vec<Value>, branch: CursorBranch<'_>) {
    let Some(cursor) = branch.cursor else {
        return;
    };
    let comparison = comparison_sql(branch.request.order.direction);
    sql.push_str(&format!(
        " AND ({} {comparison} ? OR ({} = ? AND {} < ?))",
        branch.sort_expression, branch.sort_expression, branch.id_expression
    ));
    params.push(Value::BigInt(cursor.sort_key));
    params.push(Value::BigInt(cursor.sort_key));
    params.push(Value::BigInt(
        i64::try_from(cursor.id.0).unwrap_or(i64::MAX),
    ));
}

fn append_tail_count(sql: &mut String, filter_sql: &str) {
    sql.push_str(&format!(
        "SELECT games.start_fen, games.moves, games.tag_names, games.tag_values \
         FROM games WHERE games.id > ? AND games.id <= ?{filter_sql}"
    ));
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
