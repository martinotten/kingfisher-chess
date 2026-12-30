//! Player list query over the games table.

use duckdb::params_from_iter;
use duckdb::types::Value;
use kingfisher_app::filter_games::FoldMode;
use kingfisher_app::find_games::{
    FindGamesError, ListPlayersRequest, PlayerCursor, PlayerPage, PlayerRow, PlayerSort,
};
use kingfisher_app::run_jobs::Cancel;

use super::query_page::{check_cancel, comparison_sql, database_error, direction_sql};
use super::search_database::open_search;
use crate::filter_games::{TextTerms, append_text_terms};

const NAMES_CTE: &str = "WITH names AS (\
 SELECT white AS name, white_rating AS rating FROM games \
 WHERE id <= ? AND white IS NOT NULL AND white <> '' AND white <> 'Unknown' \
 UNION ALL \
 SELECT black, black_rating FROM games \
 WHERE id <= ? AND black IS NOT NULL AND black <> '' AND black <> 'Unknown'\
), players AS (\
 SELECT name, MAX(rating) AS rating, COUNT(*) AS games FROM names GROUP BY name\
)";

pub(crate) fn run_players(
    request: &ListPlayersRequest,
    cancel: &Cancel,
) -> Result<PlayerPage, FindGamesError> {
    check_cancel(cancel)?;
    let search = open_search(&request.database)?;
    run_players_with_search(&search, request, cancel)
}

pub(crate) fn run_players_with_search(
    search: &super::search_database::SearchDatabase,
    request: &ListPlayersRequest,
    cancel: &Cancel,
) -> Result<PlayerPage, FindGamesError> {
    check_cancel(cancel)?;
    crate::filter_games::interruptible(
        &search.connection,
        cancel,
        || {
            let total = count_players(search, request, cancel)?;
            let rows = query_players(search, request, cancel)?;
            let next = rows
                .last()
                .filter(|_| rows.len() == request.limit)
                .map(|row| PlayerCursor {
                    sort_key: row_sort_key(request.sort, row),
                    name: row.name.clone(),
                });
            Ok(PlayerPage { rows, total, next })
        },
        || FindGamesError::Cancelled,
    )
}

fn count_players(
    search: &super::search_database::SearchDatabase,
    request: &ListPlayersRequest,
    cancel: &Cancel,
) -> Result<u64, FindGamesError> {
    let mut params = vec![
        Value::BigInt(i64::from(search.cutoff)),
        Value::BigInt(i64::from(search.cutoff)),
    ];
    let mut clauses = Vec::new();
    if let Some(text) = request.text.as_deref() {
        append_text_terms(
            TextTerms {
                text,
                expression: "name",
                fold: search.fold,
            },
            &mut clauses,
            &mut params,
        );
    }
    let sql = format!(
        "{NAMES_CTE} SELECT COUNT(*) FROM players{};",
        where_sql(&clauses)
    );
    check_cancel(cancel)?;
    let count: i64 = search
        .connection
        .query_row(&sql, params_from_iter(params.iter()), |row| row.get(0))
        .map_err(database_error)?;
    Ok(u64::try_from(count).unwrap_or(0))
}

pub(super) fn query_players(
    search: &super::search_database::SearchDatabase,
    request: &ListPlayersRequest,
    cancel: &Cancel,
) -> Result<Vec<PlayerRow>, FindGamesError> {
    let (sql, params) = player_rows_sql(search.cutoff, request, search.fold);
    check_cancel(cancel)?;
    let mut statement = search.connection.prepare(&sql).map_err(database_error)?;
    let mut rows = statement
        .query(params_from_iter(params.iter()))
        .map_err(database_error)?;
    let mut output = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        check_cancel(cancel)?;
        let name: String = row.get(0).map_err(database_error)?;
        let rating: Option<i32> = row.get(1).map_err(database_error)?;
        let games: i64 = row.get(2).map_err(database_error)?;
        output.push(PlayerRow {
            name,
            highest_rating: rating,
            games: u64::try_from(games).unwrap_or(0),
        });
    }
    Ok(output)
}

fn player_rows_sql(
    cutoff: u32,
    request: &ListPlayersRequest,
    fold: FoldMode,
) -> (String, Vec<Value>) {
    let mut params = vec![
        Value::BigInt(i64::from(cutoff)),
        Value::BigInt(i64::from(cutoff)),
    ];
    let mut clauses = Vec::new();
    if let Some(text) = request.text.as_deref() {
        append_text_terms(
            TextTerms {
                text,
                expression: "name",
                fold,
            },
            &mut clauses,
            &mut params,
        );
    }
    append_player_cursor(&mut clauses, &mut params, request);
    let order = player_order(request);
    params.push(Value::BigInt(request.limit as i64));
    let sql = format!(
        "{NAMES_CTE} SELECT name, rating, CAST(games AS BIGINT) FROM players{} \
         ORDER BY {order} LIMIT ?;",
        where_sql(&clauses)
    );
    (sql, params)
}

fn player_order(request: &ListPlayersRequest) -> String {
    let direction = direction_sql(request.direction);
    match request.sort {
        PlayerSort::Name => format!("name {direction}"),
        PlayerSort::Rating => format!("COALESCE(rating, 0) {direction}, name ASC"),
        PlayerSort::Games => format!("games {direction}, name ASC"),
    }
}

fn append_player_cursor(
    clauses: &mut Vec<String>,
    params: &mut Vec<Value>,
    request: &ListPlayersRequest,
) {
    let Some(cursor) = &request.after else {
        return;
    };
    let comparison = comparison_sql(request.direction);
    match request.sort {
        PlayerSort::Name => {
            clauses.push(format!("name {comparison} ?"));
            params.push(Value::Text(cursor.name.clone()));
        }
        PlayerSort::Rating => {
            clauses.push(format!(
                "(COALESCE(rating, 0) {comparison} ? OR \
                 (COALESCE(rating, 0) = ? AND name > ?))"
            ));
            push_key_cursor(params, cursor);
        }
        PlayerSort::Games => {
            clauses.push(format!(
                "(games {comparison} ? OR (games = ? AND name > ?))"
            ));
            push_key_cursor(params, cursor);
        }
    }
}

fn push_key_cursor(params: &mut Vec<Value>, cursor: &PlayerCursor) {
    params.push(Value::BigInt(cursor.sort_key));
    params.push(Value::BigInt(cursor.sort_key));
    params.push(Value::Text(cursor.name.clone()));
}

pub(crate) fn row_sort_key(sort: PlayerSort, row: &PlayerRow) -> i64 {
    match sort {
        PlayerSort::Name => 0,
        PlayerSort::Rating => i64::from(row.highest_rating.unwrap_or(0)),
        PlayerSort::Games => i64::try_from(row.games).unwrap_or(i64::MAX),
    }
}

pub(crate) fn where_sql(clauses: &[String]) -> String {
    if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    }
}
