//! Exact search for positions other than the standard start.

use duckdb::params_from_iter;
use kingfisher_app::find_games::{
    FindGamesError, FindGamesEvent, FindGamesJob, FindGamesProgress, FindGamesRequest,
    FindGamesResult, GameCursor, GameId,
};

use super::super::query_page::{check_cancel, database_error, emit_hits};
use super::super::read_game_row::read_game_row;
use super::{ExactContext, GeneralState};

pub(super) fn run(
    context: &ExactContext<'_>,
    job: &mut FindGamesJob<'_>,
) -> Result<FindGamesResult, FindGamesError> {
    check_cancel(job.cancel)?;
    let (sql, params) = context.candidate_sql(job.request, false, job.request.after);
    let mut statement = context
        .search
        .connection
        .prepare(&sql)
        .map_err(database_error)?;
    let mut rows = statement
        .query(params_from_iter(params.iter()))
        .map_err(database_error)?;
    let count_total = job.request.after.is_none();
    let mut state = GeneralState {
        hits: Vec::new(),
        next: None,
        total: 0,
        limit: job.request.limit,
    };
    let mut scanned = 0_u64;
    while let Some(row) = rows.next().map_err(database_error)? {
        check_cancel(job.cancel)?;
        scanned = scanned.saturating_add(1);
        context.process_row(row, &mut state, job.request)?;
        if job.request.after.is_some() && state.hits.len() >= state.limit {
            break;
        }
        if scanned.is_multiple_of(128) {
            (job.on_event)(FindGamesEvent::Progress(FindGamesProgress {
                scanned,
                matched: state.total,
            }));
        }
    }
    finish(&state, count_total, job.on_event)
}

impl ExactContext<'_> {
    fn process_row(
        &self,
        row: &duckdb::Row<'_>,
        state: &mut GeneralState,
        request: &FindGamesRequest,
    ) -> Result<(), FindGamesError> {
        let id: u32 = row.get(0).map_err(database_error)?;
        let sort_key: i64 = row.get(1).map_err(database_error)?;
        let Some(ply) = self.confirm_row(row)? else {
            return Ok(());
        };
        state.total = state.total.saturating_add(1);
        if state.hits.len() >= request.limit {
            return Ok(());
        }
        let game = read_game_row(row, 2, id, Some(ply)).map_err(database_error)?;
        state.hits.push(game);
        state.next = Some(GameCursor {
            sort_key,
            id: GameId(u64::from(id)),
        });
        Ok(())
    }
}

fn finish(
    state: &GeneralState,
    count_total: bool,
    on_event: &mut dyn FnMut(FindGamesEvent),
) -> Result<FindGamesResult, FindGamesError> {
    let returned = state.hits.len();
    emit_hits(&state.hits, on_event);
    let total = if count_total {
        on_event(FindGamesEvent::Count(state.total));
        Some(state.total)
    } else {
        None
    };
    Ok(FindGamesResult {
        total,
        returned,
        next: if returned == state.limit {
            state.next
        } else {
            None
        },
    })
}
