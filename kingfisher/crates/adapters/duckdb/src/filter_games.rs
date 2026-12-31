//! Bound SQL predicates shared by database searches.

mod cancel_running_sql;
mod search_fold_sql;

use duckdb::types::Value;
use kingfisher_app::filter_games::{
    FoldMode, GameFilter, PlayerColour, PlayerFilter, search_terms,
};

pub(crate) use cancel_running_sql::interruptible;
pub(crate) use search_fold_sql::{
    fold_mode_name, fold_mode_of, normalized_sql, parse_fold_mode, read_fold_mode,
};

#[cfg(test)]
mod tests;

/// SQL clauses and their bound parameters in placeholder order.
#[derive(Clone, Debug, Default)]
pub(crate) struct FilterSql {
    pub(crate) clauses: Vec<String>,
    pub(crate) params: Vec<Value>,
}

impl FilterSql {
    pub(crate) fn push(&mut self, clause: String, params: impl IntoIterator<Item = Value>) {
        self.clauses.push(clause);
        self.params.extend(params);
    }

    pub(crate) fn append(&mut self, other: Self) {
        self.clauses.extend(other.clauses);
        self.params.extend(other.params);
    }
}

/// Builds every predicate of `filter` against columns with `prefix`.
pub(crate) fn build_game_filter(filter: &GameFilter, prefix: &str, fold: FoldMode) -> FilterSql {
    let mut sql = FilterSql::default();
    for player in &filter.players {
        sql.append(player_clause(player, prefix, fold));
    }
    if let Some(result) = filter.result {
        sql.push(
            format!("{prefix}result = ?"),
            [Value::Text(result.as_str().to_owned())],
        );
    }
    append_dates(&mut sql, filter, prefix);
    for (column, value) in [
        ("event", &filter.event),
        ("site", &filter.site),
        ("time_control", &filter.time_control),
    ] {
        if let Some(value) = value {
            sql.push(
                format!("{prefix}{column} = ?"),
                [Value::Text(value.clone())],
            );
        }
    }
    if let Some(min_plies) = filter.min_plies {
        sql.push(
            format!("{prefix}ply_count >= ?"),
            [Value::BigInt(i64::from(min_plies))],
        );
    }
    if let Some(max_plies) = filter.max_plies {
        sql.push(
            format!("{prefix}ply_count <= ?"),
            [Value::BigInt(i64::from(max_plies))],
        );
    }
    if let Some(text) = &filter.text {
        sql.append(text_clause(text, prefix, fold));
    }
    sql
}

fn player_clause(player: &PlayerFilter, prefix: &str, fold: FoldMode) -> FilterSql {
    let terms = player.name.as_deref().map(search_terms).unwrap_or_default();
    match player.colour {
        PlayerColour::White => side_player_clause(
            (&format!("{prefix}white"), &format!("{prefix}white_rating")),
            &terms,
            player.rating,
            fold,
        ),
        PlayerColour::Black => side_player_clause(
            (&format!("{prefix}black"), &format!("{prefix}black_rating")),
            &terms,
            player.rating,
            fold,
        ),
        PlayerColour::Either => {
            let white = side_player_clause(
                (&format!("{prefix}white"), &format!("{prefix}white_rating")),
                &terms,
                player.rating,
                fold,
            );
            let black = side_player_clause(
                (&format!("{prefix}black"), &format!("{prefix}black_rating")),
                &terms,
                player.rating,
                fold,
            );
            or_clauses(white, black)
        }
    }
}

fn side_player_clause(
    (name_column, rating_column): (&str, &str),
    terms: &[String],
    rating: Option<kingfisher_app::filter_games::RatingRange>,
    fold: FoldMode,
) -> FilterSql {
    let mut sql = FilterSql::default();
    let normalized = normalized_sql(name_column, fold);
    for term in terms {
        sql.push(
            format!("contains({normalized}, ?)"),
            [Value::Text(term.clone())],
        );
    }
    if let Some(range) = rating {
        sql.push(
            format!("{rating_column} BETWEEN ? AND ?"),
            [
                Value::Int(i32::from(range.min)),
                Value::Int(i32::from(range.max)),
            ],
        );
    }
    if sql.clauses.is_empty() {
        sql.push("TRUE".to_owned(), []);
    }
    if sql.clauses.len() > 1 {
        let combined = sql.clauses.join(" AND ");
        let params = sql.params;
        FilterSql {
            clauses: vec![format!("({combined})")],
            params,
        }
    } else {
        sql
    }
}

fn or_clauses(left: FilterSql, right: FilterSql) -> FilterSql {
    let left_clause = left.clauses.join(" AND ");
    let right_clause = right.clauses.join(" AND ");
    let mut params = left.params;
    params.extend(right.params);
    FilterSql {
        clauses: vec![format!("(({left_clause}) OR ({right_clause}))")],
        params,
    }
}

fn append_dates(sql: &mut FilterSql, filter: &GameFilter, prefix: &str) {
    let column = format!("{prefix}date_key");
    if let Some(from) = filter.date_from {
        sql.push(
            format!("{} >= ?", date_max_expr(&column)),
            [Value::Int(from.bounds().0)],
        );
    }
    if let Some(to) = filter.date_to {
        sql.push(
            format!("{} <= ?", date_min_expr(&column)),
            [Value::Int(to.bounds().1)],
        );
    }
}

pub(crate) fn date_min_expr(column: &str) -> String {
    let year = format!("CAST(floor({column} / 10000) AS INTEGER)");
    let month = format!("CAST(floor({column} / 100) AS INTEGER) % 100");
    let day = format!("{column} % 100");
    format!(
        "CASE WHEN {column} < 10000 THEN 0 ELSE \
         ({year}) * 10000 + (CASE WHEN ({month}) = 0 THEN 1 ELSE ({month}) END) * 100 + \
         (CASE WHEN ({day}) = 0 THEN 1 ELSE ({day}) END) END"
    )
}

fn date_max_expr(column: &str) -> String {
    let year = format!("CAST(floor({column} / 10000) AS INTEGER)");
    let month = format!("CAST(floor({column} / 100) AS INTEGER) % 100");
    let day = format!("{column} % 100");
    format!(
        "CASE WHEN {column} < 10000 THEN 99991231 ELSE \
         ({year}) * 10000 + (CASE WHEN ({month}) = 0 THEN 12 ELSE ({month}) END) * 100 + \
         (CASE WHEN ({day}) = 0 THEN 31 ELSE ({day}) END) END"
    )
}

fn text_clause(text: &str, prefix: &str, fold: FoldMode) -> FilterSql {
    const COLUMNS: [&str; 8] = [
        "white",
        "black",
        "event",
        "site",
        "round",
        "date",
        "time_control",
        "movetext",
    ];
    let mut sql = FilterSql::default();
    for term in search_terms(text) {
        let mut clauses = Vec::with_capacity(COLUMNS.len());
        let mut params = Vec::with_capacity(COLUMNS.len());
        for column in COLUMNS {
            let normalized = normalized_sql(&format!("{prefix}{column}"), fold);
            clauses.push(format!("contains({normalized}, ?)"));
            params.push(Value::Text(term.clone()));
        }
        sql.push(format!("({})", clauses.join(" OR ")), params);
    }
    sql
}

#[derive(Clone, Copy)]
pub(crate) struct TextTerms<'a> {
    pub(crate) text: &'a str,
    pub(crate) expression: &'a str,
    pub(crate) fold: FoldMode,
}

pub(crate) fn append_text_terms(
    terms: TextTerms<'_>,
    clauses: &mut Vec<String>,
    params: &mut Vec<Value>,
) {
    let normalized = normalized_sql(terms.expression, terms.fold);
    for term in search_terms(terms.text) {
        clauses.push(format!("contains({normalized}, ?)"));
        params.push(Value::Text(term));
    }
}
