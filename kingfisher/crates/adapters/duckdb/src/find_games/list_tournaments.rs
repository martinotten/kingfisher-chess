//! Tournament list query over the games table.

use duckdb::params_from_iter;
use duckdb::types::Value;
use kingfisher_app::filter_games::FoldMode;
use kingfisher_app::find_games::{
    FindGamesError, ListTournamentsRequest, TournamentCursor, TournamentPage, TournamentRow,
    TournamentSort,
};
use kingfisher_app::run_jobs::Cancel;

use super::list_players::where_sql;
use super::query_page::{check_cancel, comparison_sql, database_error, direction_sql};
use super::search_database::{SearchDatabase, open_search};
use crate::filter_games::{TextTerms, append_text_terms};

const EVENTS_CTE: &str = "WITH events AS (\
 SELECT event AS name, COUNT(*) AS games FROM games \
 WHERE id <= ? AND event IS NOT NULL AND event <> '' AND event <> 'Unknown' \
 GROUP BY event\
)";

pub(crate) fn run_tournaments(
    request: &ListTournamentsRequest,
    cancel: &Cancel,
) -> Result<TournamentPage, FindGamesError> {
    check_cancel(cancel)?;
    let search = open_search(&request.database)?;
    run_tournaments_with_search(&search, request, cancel)
}

pub(crate) fn run_tournaments_with_search(
    search: &SearchDatabase,
    request: &ListTournamentsRequest,
    cancel: &Cancel,
) -> Result<TournamentPage, FindGamesError> {
    check_cancel(cancel)?;
    crate::filter_games::interruptible(
        &search.connection,
        cancel,
        || {
            let total = count_tournaments(search, request, cancel)?;
            let rows = query_tournaments(search, request, cancel)?;
            let next = rows
                .last()
                .filter(|_| rows.len() == request.limit)
                .map(|row| TournamentCursor {
                    sort_key: row_sort_key(request.sort, row),
                    name: row.name.clone(),
                });
            Ok(TournamentPage { rows, total, next })
        },
        || FindGamesError::Cancelled,
    )
}

fn count_tournaments(
    search: &SearchDatabase,
    request: &ListTournamentsRequest,
    cancel: &Cancel,
) -> Result<u64, FindGamesError> {
    let mut params = vec![Value::BigInt(i64::from(search.cutoff))];
    let mut clauses = Vec::new();
    append_tournament_text(
        request.text.as_deref(),
        search.fold,
        &mut clauses,
        &mut params,
    );
    let sql = format!(
        "{EVENTS_CTE} SELECT COUNT(*) FROM events{};",
        where_sql(&clauses)
    );
    check_cancel(cancel)?;
    let count: i64 = search
        .connection
        .query_row(&sql, params_from_iter(params.iter()), |row| row.get(0))
        .map_err(database_error)?;
    Ok(u64::try_from(count).unwrap_or(0))
}

pub(super) fn query_tournaments(
    search: &SearchDatabase,
    request: &ListTournamentsRequest,
    cancel: &Cancel,
) -> Result<Vec<TournamentRow>, FindGamesError> {
    let (sql, params) = tournament_rows_sql(search.cutoff, request, search.fold);
    check_cancel(cancel)?;
    let mut statement = search.connection.prepare(&sql).map_err(database_error)?;
    let mut rows = statement
        .query(params_from_iter(params.iter()))
        .map_err(database_error)?;
    let mut output = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        check_cancel(cancel)?;
        let name: String = row.get(0).map_err(database_error)?;
        let games: i64 = row.get(1).map_err(database_error)?;
        output.push(TournamentRow {
            name,
            games: u64::try_from(games).unwrap_or(0),
        });
    }
    Ok(output)
}

fn tournament_rows_sql(
    cutoff: u32,
    request: &ListTournamentsRequest,
    fold: FoldMode,
) -> (String, Vec<Value>) {
    let mut params = vec![Value::BigInt(i64::from(cutoff))];
    let mut clauses = Vec::new();
    append_tournament_text(request.text.as_deref(), fold, &mut clauses, &mut params);
    append_cursor(&mut clauses, &mut params, request);
    let direction = direction_sql(request.direction);
    let order = match request.sort {
        TournamentSort::Name => format!("name {direction}"),
        TournamentSort::Games => format!("games {direction}, name ASC"),
    };
    params.push(Value::BigInt(request.limit as i64));
    let sql = format!(
        "{EVENTS_CTE} SELECT name, CAST(games AS BIGINT) FROM events{} \
         ORDER BY {order} LIMIT ?;",
        where_sql(&clauses)
    );
    (sql, params)
}

fn append_cursor(
    clauses: &mut Vec<String>,
    params: &mut Vec<Value>,
    request: &ListTournamentsRequest,
) {
    let Some(cursor) = &request.after else {
        return;
    };
    let comparison = comparison_sql(request.direction);
    match request.sort {
        TournamentSort::Name => {
            clauses.push(format!("name {comparison} ?"));
            params.push(Value::Text(cursor.name.clone()));
        }
        TournamentSort::Games => {
            clauses.push(format!(
                "(games {comparison} ? OR (games = ? AND name > ?))"
            ));
            params.push(Value::BigInt(cursor.sort_key));
            params.push(Value::BigInt(cursor.sort_key));
            params.push(Value::Text(cursor.name.clone()));
        }
    }
}

fn row_sort_key(sort: TournamentSort, row: &TournamentRow) -> i64 {
    match sort {
        TournamentSort::Name => 0,
        TournamentSort::Games => i64::try_from(row.games).unwrap_or(i64::MAX),
    }
}

fn append_tournament_text(
    text: Option<&str>,
    fold: FoldMode,
    clauses: &mut Vec<String>,
    params: &mut Vec<Value>,
) {
    if let Some(text) = text {
        append_text_terms(
            TextTerms {
                text,
                expression: "name",
                fold,
            },
            clauses,
            params,
        );
    }
}
